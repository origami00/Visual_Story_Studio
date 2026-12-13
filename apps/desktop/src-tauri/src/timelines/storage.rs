use super::*;
use rusqlite::{OptionalExtension, Params};
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, VecDeque};

const MAX_ROWS: usize = 10_000;

pub(super) fn rows<T: DeserializeOwned>(
    db: &Connection,
    project: &str,
    sql: &str,
) -> Result<Vec<T>, String> {
    let mut statement = db.prepare_cached(sql).map_err(save::sql_error)?;
    let mut records = statement.query([project]).map_err(save::sql_error)?;
    let mut items = Vec::new();
    while let Some(record) = records.next().map_err(save::sql_error)? {
        if items.len() >= MAX_ROWS {
            return Err("时空图记录过多，无法完整读取。".into());
        }
        let raw: String = record.get(0).map_err(save::sql_error)?;
        items.push(serde_json::from_str(&raw).map_err(|_| "时空资料格式有误，已停止读取。")?);
    }
    Ok(items)
}

fn event_times(db: &Connection, project: &str) -> Result<Vec<EventTime>, String> {
    // Other calendar encodings remain valid project data. Their values may not
    // be round-tripped through the v1 integer-coordinate form.
    let supported = |column: &str| {
        format!("({column} IS NULL OR coalesce(json_extract({column},'$.schemaVersion')=1
        AND json_type({column},'$.tick')='integer' AND json_extract({column},'$.tick') BETWEEN -9007199254740991 AND 9007199254740991
        AND (SELECT count(*) FROM json_each({column}))=2,0))")
    };
    let start = supported("start_value_json");
    let end = supported("end_value_json");
    let sql=format!("WITH positions AS MATERIALIZED (
        SELECT t.*,({start} AND {end} AND (end_value_json IS NULL OR
          json_extract(end_value_json,'$.tick')>=json_extract(start_value_json,'$.tick'))
          AND (t.calendar_id IS NULL OR (c.schema_version=1 AND (c.world_id IS NULL OR c.world_id=l.world_id)))) AS supported
        FROM event_times t JOIN timelines l ON l.id=t.timeline_id AND l.project_id=t.project_id
        LEFT JOIN calendars c ON c.id=t.calendar_id AND c.project_id=t.project_id
        WHERE t.project_id=?1 AND t.deleted_at IS NULL)
        SELECT json_object('id',id,'eventId',event_id,'timelineId',timeline_id,'calendarId',calendar_id,
          'localTimeLabel',local_time_label,'precision',time_precision,
          'coordinateReadOnly',json(CASE WHEN supported THEN 'false' ELSE 'true' END),
          'start',CASE WHEN supported THEN json_extract(start_value_json,'$.tick') END,
          'end',CASE WHEN supported THEN json_extract(end_value_json,'$.tick') END)
        FROM positions ORDER BY created_at,id");
    rows(db, project, &sql)
}

pub(super) fn graph(db: &Connection, project: &str) -> Result<Graph, String> {
    let revision = db
        .query_row(
            "SELECT timeline_graph_revision FROM projects WHERE id=?1 AND deleted_at IS NULL",
            [project],
            |r| r.get(0),
        )
        .optional()
        .map_err(save::sql_error)?
        .ok_or(MISSING)?;
    Ok(Graph {
        revision,
        worlds: rows(db, project, "SELECT json_object('id',id,'name',name) FROM worlds
            WHERE project_id=?1 AND deleted_at IS NULL ORDER BY name,id")?,
        events: rows(db, project, "SELECT json_object('id',id,'title',title,'archived',json(CASE WHEN status='archived' THEN 'true' ELSE 'false' END)) FROM story_events
            WHERE project_id=?1 AND deleted_at IS NULL ORDER BY title,id")?,
        calendars: rows(db, project, "SELECT json_object('id',id,'name',name,'worldId',world_id,'status',status,'schemaVersion',schema_version,
            'epoch',epoch_definition_json,'units',unit_definition_json,'conversion',conversion_rules_json)
            FROM calendars WHERE project_id=?1 ORDER BY name,id")?,
        timelines: rows(db, project, "SELECT json_object('id',id,'worldId',world_id,'name',name,
            'description',description,'parentTimelineId',parent_timeline_id,'branchEventId',branch_event_id,
            'timeModel',time_model) FROM timelines WHERE project_id=?1 AND deleted_at IS NULL ORDER BY name,id")?,
        // This order is only display order. The graph may contain incomparable
        // clocks, and its coordinates do not order events across timelines.
        event_times: event_times(db,project)?,
        time_relations: rows(db, project, "SELECT json_object('id',id,'sourceEventId',source_event_id,
            'targetEventId',target_event_id,'timelineId',timeline_id,'relationType',relation_type,'description',description)
            FROM time_relations WHERE project_id=?1 AND deleted_at IS NULL ORDER BY created_at,id")?,
        transfers: rows(db, project, "SELECT json_object('id',id,'sourceWorldId',source_world_id,
            'sourceTimelineId',source_timeline_id,'targetWorldId',target_world_id,
            'targetTimelineId',target_timeline_id,'triggerEventId',trigger_event_id,'transferType',transfer_type,
            'sourceEventTimeId',source_event_time_id,'targetEventTimeId',target_event_time_id,'description',description)
            FROM timeline_transfers WHERE project_id=?1 AND deleted_at IS NULL ORDER BY created_at,id")?,
        rules: rows(db,project,"SELECT json_object('id',id,'name',name,'scope',rule_scope,'worldId',world_id,'lineId',timeline_id,
           'description',description,'status',status,'priority',priority,'schemaVersion',schema_version,
           'conditions',conditions_json,'consequences',consequences_json)
           FROM temporal_rules WHERE project_id=?1 AND deleted_at IS NULL ORDER BY priority DESC,name,id")?,
        loops: rows(db, project, "SELECT json_object('id',l.id,'name',l.name,'loopType',l.loop_type,
            'description',l.description,'consistencyStatus',l.consistency_status,'originStatus',l.origin_status,'events',json((
                SELECT json_group_array(json_object('eventId',member.event_id,'role',member.loop_role))
                FROM (SELECT event_id,loop_role FROM causal_loop_events WHERE loop_id=l.id
                      AND project_id=l.project_id AND deleted_at IS NULL ORDER BY sequence_order) member
            ))) FROM causal_loops l WHERE l.project_id=?1 AND l.deleted_at IS NULL ORDER BY l.name,l.id")?,
    })
}

fn write(db: &Connection, sql: &str, parameters: impl Params) -> Result<(), String> {
    match db.execute(sql, parameters).map_err(save::sql_error)? {
        1 => Ok(()),
        _ => Err(SCOPE.into()),
    }
}

fn exists(db: &Connection, sql: &str, parameters: impl Params) -> Result<bool, String> {
    db.query_row(sql, parameters, |r| r.get(0))
        .map_err(save::sql_error)
}

fn require(test: bool, error: &str) -> Result<(), String> {
    if test { Ok(()) } else { Err(error.to_owned()) }
}

fn event(graph: &Graph, id: &str) -> bool {
    graph.events.iter().any(|row| row.id == id)
}

fn timeline<'a>(graph: &'a Graph, id: &str) -> Option<&'a Timeline> {
    graph.timelines.iter().find(|row| row.id == id)
}

fn location(graph: &Graph, event_id: &str, timeline_id: &str) -> bool {
    graph
        .event_times
        .iter()
        .any(|row| row.event_id == event_id && row.timeline_id == timeline_id)
}

fn put_timeline(
    db: &Connection,
    project: &str,
    graph: &Graph,
    row: &Timeline,
    now: i64,
) -> Result<(), String> {
    require(
        name(&row.name, 150)
            && text_len(&row.description, 20000)
            && matches!(
                row.time_model.as_str(),
                "linear" | "branching" | "self_consistent_loop" | "paradoxical" | "custom"
            ),
        INVALID,
    )?;
    require(
        graph.worlds.iter().any(|world| world.id == row.world_id)
            && row
                .branch_event_id
                .as_ref()
                .is_none_or(|id| event(graph, id))
            && timeline(graph, &row.id).is_none_or(|old| old.world_id == row.world_id),
        SCOPE,
    )?;
    let by_id: BTreeMap<_, _> = graph
        .timelines
        .iter()
        .map(|item| (item.id.as_str(), item))
        .collect();
    let mut ancestor = row.parent_timeline_id.as_deref();
    for _ in 0..=by_id.len() {
        let Some(id) = ancestor else { break };
        let Some(parent) = by_id.get(id) else {
            return Err(SCOPE.into());
        };
        require(id != row.id && parent.world_id == row.world_id, SCOPE)?;
        ancestor = parent.parent_timeline_id.as_deref();
    }
    require(ancestor.is_none(), SCOPE)?;
    write(db, "INSERT INTO timelines(id,project_id,world_id,name,description,parent_timeline_id,branch_event_id,time_model,created_at,updated_at)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?9) ON CONFLICT(id) DO UPDATE SET
        name=excluded.name,description=excluded.description,parent_timeline_id=excluded.parent_timeline_id,
        branch_event_id=excluded.branch_event_id,time_model=excluded.time_model,updated_at=max(updated_at,excluded.updated_at),revision=revision+1
        WHERE timelines.project_id=excluded.project_id AND timelines.world_id=excluded.world_id AND timelines.deleted_at IS NULL",
        params![row.id,project,row.world_id,row.name.trim(),row.description,row.parent_timeline_id,row.branch_event_id,row.time_model,now])
}

fn put_event_time(
    db: &Connection,
    project: &str,
    graph: &Graph,
    row: &EventTime,
    now: i64,
) -> Result<(), String> {
    require(
        matches!(
            row.precision.as_str(),
            "exact" | "approximate" | "relative" | "unknown"
        ) && text_len(&row.local_time_label, 2000)
            && [row.start, row.end]
                .into_iter()
                .flatten()
                .all(|tick| (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&tick))
            && row
                .end
                .is_none_or(|end| row.start.is_some_and(|start| start <= end))
            && (row.precision != "unknown" || row.start.is_none()),
        INVALID,
    )?;
    let target = timeline(graph, &row.timeline_id).ok_or(SCOPE)?;
    require(
        event(graph, &row.event_id)
            && row.calendar_id.as_ref().is_none_or(|id| {
                graph.calendars.iter().any(|calendar| {
                    calendar.id == *id
                        && calendar.schema_version == 1
                        && (calendar.status == "active"
                            || graph
                                .event_times
                                .iter()
                                .any(|t| t.id == row.id && t.calendar_id.as_deref() == Some(id)))
                        && calendar
                            .world_id
                            .as_ref()
                            .is_none_or(|world| world == &target.world_id)
                })
            })
            && graph
                .event_times
                .iter()
                .find(|old| old.id == row.id)
                .is_none_or(|old| {
                    old.event_id == row.event_id && old.timeline_id == row.timeline_id
                }),
        SCOPE,
    )?;
    require(
        !row.coordinate_read_only
            && !graph
                .event_times
                .iter()
                .any(|old| old.id == row.id && old.coordinate_read_only),
        "该时位采用扩展历法编码，当前坐标表单无法保真修改。",
    )?;
    let encode = |tick| json!({"schemaVersion":1,"tick":tick}).to_string();
    let sort_key = if row.precision == "exact" {
        row.start
    } else {
        None
    };
    write(db, "INSERT INTO event_times(id,project_id,event_id,timeline_id,local_time_label,time_precision,calendar_id,
        start_value_json,end_value_json,sort_key,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11)
        ON CONFLICT(id) DO UPDATE SET local_time_label=excluded.local_time_label,time_precision=excluded.time_precision,
        calendar_id=excluded.calendar_id,start_value_json=excluded.start_value_json,end_value_json=excluded.end_value_json,
        sort_key=excluded.sort_key,updated_at=max(updated_at,excluded.updated_at)
        WHERE event_times.project_id=excluded.project_id AND event_times.event_id=excluded.event_id
        AND event_times.timeline_id=excluded.timeline_id AND event_times.deleted_at IS NULL",
        params![row.id,project,row.event_id,row.timeline_id,row.local_time_label,row.precision,row.calendar_id,
            row.start.map(encode),row.end.map(encode),sort_key,now])
}

fn put_relation(
    db: &Connection,
    project: &str,
    graph: &Graph,
    row: &TimeRelation,
    now: i64,
) -> Result<(), String> {
    require(
        matches!(
            row.relation_type.as_str(),
            "before"
                | "after"
                | "simultaneous"
                | "overlaps"
                | "loops_to"
                | "travels_to"
                | "branches_to"
                | "merges_into"
        ) && (row.source_event_id != row.target_event_id
            || matches!(row.relation_type.as_str(), "loops_to" | "travels_to"))
            && text_len(&row.description, 20000),
        INVALID,
    )?;
    require(
        event(graph, &row.source_event_id)
            && event(graph, &row.target_event_id)
            && row.timeline_id.as_ref().is_none_or(|id| {
                timeline(graph, id).is_some()
                    && location(graph, &row.source_event_id, id)
                    && location(graph, &row.target_event_id, id)
            }),
        SCOPE,
    )?;
    write(db, "INSERT INTO time_relations(id,project_id,source_event_id,target_event_id,timeline_id,relation_type,description,created_at,updated_at)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?8) ON CONFLICT(id) DO UPDATE SET
        source_event_id=excluded.source_event_id,target_event_id=excluded.target_event_id,timeline_id=excluded.timeline_id,
        relation_type=excluded.relation_type,description=excluded.description,updated_at=max(updated_at,excluded.updated_at)
        WHERE time_relations.project_id=excluded.project_id AND time_relations.deleted_at IS NULL",
        params![row.id,project,row.source_event_id,row.target_event_id,row.timeline_id,row.relation_type,row.description,now])
}

fn put_transfer(
    db: &Connection,
    project: &str,
    graph: &Graph,
    row: &Transfer,
    now: i64,
) -> Result<(), String> {
    require(
        name(&row.transfer_type, 64) && text_len(&row.description, 20000),
        INVALID,
    )?;
    let valid_endpoint = |time: Option<&str>, line: &str, world: &str| {
        timeline(graph, line).is_some_and(|target| target.world_id == world)
            && time.is_none_or(|id| {
                graph.event_times.iter().any(|item| {
                    item.id == id
                        && item.timeline_id == line
                        && item.event_id == row.trigger_event_id
                })
            })
    };
    require(
        event(graph, &row.trigger_event_id)
            && valid_endpoint(
                row.source_event_time_id.as_deref(),
                &row.source_timeline_id,
                &row.source_world_id,
            )
            && valid_endpoint(
                row.target_event_time_id.as_deref(),
                &row.target_timeline_id,
                &row.target_world_id,
            ),
        SCOPE,
    )?;
    write(db, "INSERT INTO timeline_transfers(id,project_id,source_world_id,source_timeline_id,target_world_id,
        target_timeline_id,trigger_event_id,transfer_type,source_event_time_id,target_event_time_id,description,created_at,updated_at)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?12) ON CONFLICT(id) DO UPDATE SET
        source_world_id=excluded.source_world_id,source_timeline_id=excluded.source_timeline_id,
        target_world_id=excluded.target_world_id,target_timeline_id=excluded.target_timeline_id,trigger_event_id=excluded.trigger_event_id,
        transfer_type=excluded.transfer_type,source_event_time_id=excluded.source_event_time_id,
        target_event_time_id=excluded.target_event_time_id,description=excluded.description,updated_at=max(updated_at,excluded.updated_at)
        WHERE timeline_transfers.project_id=excluded.project_id AND timeline_transfers.deleted_at IS NULL",
        params![row.id,project,row.source_world_id,row.source_timeline_id,row.target_world_id,row.target_timeline_id,
            row.trigger_event_id,row.transfer_type.trim(),row.source_event_time_id,row.target_event_time_id,row.description,now])
}

fn put_loop(
    db: &Connection,
    project: &str,
    graph: &Graph,
    row: &CausalLoop,
    now: i64,
) -> Result<(), String> {
    require(
        name(&row.name, 150)
            && text_len(&row.description, 20000)
            && row.events.len() <= 128
            && [row.consistency_status.as_ref(), row.origin_status.as_ref()]
                .into_iter()
                .flatten()
                .all(|s| name(s, 150))
            && matches!(
                row.loop_type.as_str(),
                "self_consistent" | "bootstrap" | "paradox" | "unresolved" | "custom"
            )
            && row.events.iter().all(|member| text_len(&member.role, 64)),
        INVALID,
    )?;
    require(
        row.events
            .iter()
            .all(|member| event(graph, &member.event_id)),
        SCOPE,
    )?;
    write(db, "INSERT INTO causal_loops(id,project_id,name,loop_type,description,created_at,updated_at,consistency_status,origin_status)
        VALUES(?1,?2,?3,?4,?5,?6,?6,coalesce(?7,'unresolved'),coalesce(?8,'unresolved')) ON CONFLICT(id) DO UPDATE SET name=excluded.name,loop_type=excluded.loop_type,
        description=excluded.description,consistency_status=coalesce(?7,consistency_status),origin_status=coalesce(?8,origin_status),
        updated_at=max(updated_at,excluded.updated_at),revision=revision+1
        WHERE causal_loops.project_id=excluded.project_id AND causal_loops.deleted_at IS NULL",
        params![row.id,project,row.name.trim(),row.loop_type,row.description,now,row.consistency_status,row.origin_status])?;
    let mut statement = db
        .prepare_cached(
            "SELECT id,event_id FROM causal_loop_events WHERE project_id=?1 AND loop_id=?2
        AND deleted_at IS NULL ORDER BY sequence_order",
        )
        .map_err(save::sql_error)?;
    let mut members = BTreeMap::<String, VecDeque<String>>::new();
    for pair in statement
        .query_map(params![project, row.id], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(save::sql_error)?
    {
        let (id, event_id) = pair.map_err(save::sql_error)?;
        members.entry(event_id).or_default().push_back(id);
    }
    retire_loop_members(db, project, &row.id, now)?;
    for (index, member) in row.events.iter().enumerate() {
        let id = match members
            .get_mut(&member.event_id)
            .and_then(VecDeque::pop_front)
        {
            Some(id) => id,
            None => ids::new_id()?,
        };
        write(db, "INSERT INTO causal_loop_events(id,project_id,loop_id,event_id,sequence_order,loop_role,created_at,updated_at)
            VALUES(?1,?2,?3,?4,?5,?6,?7,?7) ON CONFLICT(id) DO UPDATE SET
            sequence_order=excluded.sequence_order,loop_role=excluded.loop_role,deleted_at=NULL,
            updated_at=max(updated_at,excluded.updated_at)
            WHERE causal_loop_events.project_id=excluded.project_id AND causal_loop_events.loop_id=excluded.loop_id
            AND causal_loop_events.event_id=excluded.event_id",
            params![id,project,row.id,member.event_id,index as i64,member.role,now])?;
    }
    Ok(())
}

fn retire_loop_members(db: &Connection, project: &str, id: &str, now: i64) -> Result<(), String> {
    db.execute(
        "UPDATE causal_loop_events SET deleted_at=max(updated_at,?1),updated_at=max(updated_at,?1)
        WHERE project_id=?2 AND loop_id=?3 AND deleted_at IS NULL",
        params![now, project, id],
    )
    .map_err(save::sql_error)?;
    Ok(())
}

fn validate_objects(db: &Connection, values: &[&String]) -> Result<(), String> {
    // Validate object shape in SQLite; persist the author's exact JSON text,
    // including unknown keys and integer literals outside the JS number range.
    for raw in values {
        let object = db
            .query_row(
                "SELECT CASE WHEN json_valid(?1) THEN json_type(?1)='object' ELSE 0 END",
                [raw],
                |r| r.get::<_, bool>(0),
            )
            .map_err(save::sql_error)?;
        require(object, INVALID)?;
    }
    Ok(())
}

fn put_calendar(
    db: &Connection,
    project: &str,
    graph: &Graph,
    row: &Calendar,
    now: i64,
) -> Result<(), String> {
    require(
        row.schema_version == 1
            && name(&row.name, 150)
            && matches!(row.status.as_str(), "active" | "draft" | "archived"),
        INVALID,
    )?;
    if let Some(world) = &row.world_id {
        require(graph.worlds.iter().any(|w| w.id == *world), SCOPE)?;
        // Archived positions also retain their original world/calendar interpretation.
        require(!exists(db,"SELECT EXISTS(SELECT 1 FROM event_times t JOIN timelines l ON l.id=t.timeline_id AND l.project_id=t.project_id
            WHERE t.project_id=?1 AND t.calendar_id=?2 AND l.world_id<>?3)",params![project,row.id,world])?,REFERENCED)?;
    }
    if let Some(current) = graph.calendars.iter().find(|c| c.id == row.id)
        && (current.epoch != row.epoch
            || current.units != row.units
            || current.conversion != row.conversion)
    {
        require(
            !exists(
                db,
                "SELECT EXISTS(SELECT 1 FROM event_times WHERE project_id=?1 AND calendar_id=?2)",
                params![project, row.id],
            )?,
            "CALENDAR_DEFINITION_IN_USE",
        )?;
    }
    validate_objects(db, &[&row.epoch, &row.units, &row.conversion])?;
    super::scale::validate(db, &row.conversion)?;
    write(db,"INSERT INTO calendars(id,project_id,world_id,name,status,epoch_definition_json,unit_definition_json,conversion_rules_json,created_at,updated_at)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?9)
        ON CONFLICT(id) DO UPDATE SET world_id=excluded.world_id,name=excluded.name,status=excluded.status,
        epoch_definition_json=excluded.epoch_definition_json,unit_definition_json=excluded.unit_definition_json,
        conversion_rules_json=excluded.conversion_rules_json,updated_at=max(updated_at,excluded.updated_at)
        WHERE calendars.project_id=excluded.project_id AND calendars.schema_version=1",
        params![row.id,project,row.world_id,row.name.trim(),row.status,row.epoch,row.units,row.conversion,now])
}

fn put_rule(
    db: &Connection,
    project: &str,
    graph: &Graph,
    row: &TemporalRule,
    now: i64,
) -> Result<(), String> {
    require(
        match row.scope.as_str() {
            "project" => row.world_id.is_none() && row.line_id.is_none(),
            "world" => {
                row.line_id.is_none()
                    && row
                        .world_id
                        .as_deref()
                        .is_some_and(|id| graph.worlds.iter().any(|w| w.id == id))
            }
            "timeline" => {
                row.world_id.is_none()
                    && row
                        .line_id
                        .as_deref()
                        .is_some_and(|id| timeline(graph, id).is_some())
            }
            _ => false,
        },
        SCOPE,
    )?;
    require(
        row.schema_version == 1
            && name(&row.name, 150)
            && text_len(&row.description, 20000)
            && matches!(
                row.status.as_str(),
                "draft" | "active" | "unresolved" | "archived"
            )
            && (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&row.priority),
        INVALID,
    )?;
    validate_objects(db, &[&row.conditions, &row.consequences])?;
    write(db,"INSERT INTO temporal_rules(id,project_id,rule_scope,world_id,timeline_id,name,description,status,priority,conditions_json,consequences_json,created_at,updated_at)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?12)
        ON CONFLICT(id) DO UPDATE SET rule_scope=excluded.rule_scope,world_id=excluded.world_id,timeline_id=excluded.timeline_id,
        name=excluded.name,description=excluded.description,status=excluded.status,priority=excluded.priority,conditions_json=excluded.conditions_json,
        consequences_json=excluded.consequences_json,updated_at=max(updated_at,excluded.updated_at),revision=revision+1
        WHERE temporal_rules.project_id=excluded.project_id AND deleted_at IS NULL AND schema_version=1",
        params![row.id,project,row.scope,row.world_id,row.line_id,row.name,row.description,row.status,row.priority,row.conditions,row.consequences,now])
}

pub(super) fn apply(
    db: &Connection,
    project: &str,
    graph: &Graph,
    action: &Action,
    now: i64,
) -> Result<(), String> {
    let table = match action {
        Action::PutCalendar { calendar } => return put_calendar(db, project, graph, calendar, now),
        Action::ArchiveCalendar { id } => {
            return write(
                db,
                "UPDATE calendars SET status='archived',updated_at=max(updated_at,?1) WHERE project_id=?2 AND id=?3 AND status<>'archived' AND schema_version=1",
                params![now, project, id],
            );
        }
        Action::PutTemporalRule { rule } => return put_rule(db, project, graph, rule, now),
        Action::RemoveTemporalRule { id } => {
            require(
                graph
                    .rules
                    .iter()
                    .any(|r| r.id == *id && r.schema_version == 1),
                MISSING,
            )?;
            "temporal_rules"
        }
        Action::PutTimeline { timeline } => return put_timeline(db, project, graph, timeline, now),
        Action::PutEventTime { event_time } => {
            return put_event_time(db, project, graph, event_time, now);
        }
        Action::PutTimeRelation { relation } => {
            return put_relation(db, project, graph, relation, now);
        }
        Action::PutTransfer { transfer } => return put_transfer(db, project, graph, transfer, now),
        Action::PutLoop { r#loop } => return put_loop(db, project, graph, r#loop, now),
        Action::RemoveTimeline { id } => {
            require(
                !graph
                    .timelines
                    .iter()
                    .any(|t| t.parent_timeline_id.as_deref() == Some(id))
                    && !graph.event_times.iter().any(|t| t.timeline_id == *id)
                    && !graph
                        .time_relations
                        .iter()
                        .any(|r| r.timeline_id.as_deref() == Some(id))
                    && !graph
                        .transfers
                        .iter()
                        .any(|t| t.source_timeline_id == *id || t.target_timeline_id == *id)
                    && !exists(
                        db,
                        "SELECT EXISTS(SELECT 1 FROM temporal_rules WHERE timeline_id=?1 AND project_id=?2 AND deleted_at IS NULL)",
                        params![id, project],
                    )?,
                REFERENCED,
            )?;
            "timelines"
        }
        Action::RemoveEventTime { id } => {
            let time = graph
                .event_times
                .iter()
                .find(|row| row.id == *id)
                .ok_or(MISSING)?;
            require(
                !time.coordinate_read_only,
                "该时位采用扩展历法编码，当前坐标表单无法保真修改。",
            )?;
            let another = graph.event_times.iter().any(|row| {
                row.id != *id
                    && row.event_id == time.event_id
                    && row.timeline_id == time.timeline_id
            });
            require(
                !graph.transfers.iter().any(|t| {
                    t.source_event_time_id.as_deref() == Some(id)
                        || t.target_event_time_id.as_deref() == Some(id)
                }) && (another
                    || !graph.time_relations.iter().any(|r| {
                        r.timeline_id.as_deref() == Some(&time.timeline_id)
                            && (r.source_event_id == time.event_id
                                || r.target_event_id == time.event_id)
                    })),
                REFERENCED,
            )?;
            "event_times"
        }
        Action::RemoveTimeRelation { .. } => "time_relations",
        Action::RemoveTransfer { .. } => "timeline_transfers",
        Action::RemoveLoop { id } => {
            retire_loop_members(db, project, id, now)?;
            "causal_loops"
        }
    };
    let (_, kind, id) = action.target();
    require(!graph.fact(kind, id).is_null(), MISSING)?;
    // Table is selected only from the enum above. Identity and prior facts stay
    // available for the D10 operation and any historical references.
    write(
        db,
        &format!(
            "UPDATE {table} SET deleted_at=max(updated_at,?1),
        updated_at=max(updated_at,?1) WHERE project_id=?2 AND id=?3 AND deleted_at IS NULL"
        ),
        params![now, project, id],
    )
}
