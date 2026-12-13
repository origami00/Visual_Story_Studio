use super::*;
use rusqlite::{OptionalExtension, Params};
use sha2::{Digest, Sha256};

const STATE_JSON: &str =
    "json_object('id',id,'characterId',character_id,'stateCategory',state_category,
    'stateName',state_name,'description',description,'valueType',value_type)";
const CHANGE_JSON: &str = "json_object('id',id,'characterId',character_id,'stateId',state_id,'eventId',event_id,
    'beforeValue',json(before_value_json),'afterValue',json(after_value_json),'changeDescription',change_description,
    'importance',importance,'effectiveEventTimeId',effective_event_time_id,'transferId',transfer_id,'createdAt',created_at)";
const ARC_JSON: &str = "json_object('id',id,'characterId',character_id,'initialState',initial_state,
    'coreBelief',core_belief,'centralConflict',central_conflict,'transformationDirection',transformation_direction,
    'finalState',final_state,'arcType',arc_type,'version',revision)";
const MAX_ROWS: usize = 10_000;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ArcVersion {
    id: String,
    arc_id: String,
    version: i64,
    created_at: i64,
    action: String,
    arc: Arc,
    #[serde(skip_serializing_if = "Option::is_none")]
    reference: Option<ArcReference>,
}

pub(super) fn check_work(
    db: &Connection,
    project: &str,
    work: &str,
    document: Option<&str>,
) -> Result<(), String> {
    require(exists(db,"SELECT EXISTS(SELECT 1 FROM works w JOIN projects p ON p.id=w.project_id
        WHERE p.id=?1 AND w.id=?2 AND p.deleted_at IS NULL AND w.deleted_at IS NULL AND w.archived_at IS NULL
         AND (?3 IS NULL OR EXISTS(SELECT 1 FROM documents d WHERE d.id=?3 AND d.work_id=w.id AND d.deleted_at IS NULL)))",
        params![project,work,document])?,SCOPE)
}

pub(super) fn revision(db: &Connection, project: &str) -> Result<i64, String> {
    db.query_row(
        "SELECT character_arc_graph_revision FROM projects WHERE id=?1 AND deleted_at IS NULL",
        [project],
        |r| r.get(0),
    )
    .optional()
    .map_err(save::sql_error)?
    .ok_or_else(|| SCOPE.into())
}

fn exists(db: &Connection, sql: &str, parameters: impl Params) -> Result<bool, String> {
    db.query_row(sql, parameters, |r| r.get(0))
        .map_err(save::sql_error)
}

fn rows(db: &Connection, sql: &str, parameters: impl Params) -> Result<Vec<Value>, String> {
    let mut statement = db.prepare_cached(sql).map_err(save::sql_error)?;
    let mut records = statement.query(parameters).map_err(save::sql_error)?;
    let mut out = Vec::new();
    while let Some(row) = records.next().map_err(save::sql_error)? {
        require(
            out.len() < MAX_ROWS,
            "人物状态与弧光条目过多，无法完整读取。",
        )?;
        let value: String = row.get(0).map_err(save::sql_error)?;
        out.push(serde_json::from_str(&value).map_err(|_| HISTORY)?);
    }
    Ok(out)
}

pub(super) fn graph(db: &Connection, project: &str, work: &str) -> Result<Graph, String> {
    check_work(db, project, work, None)?;
    Ok(Graph{
        revision:revision(db,project)?,
        characters:rows(db,"SELECT json_object('id',id,'name',name) FROM characters
            WHERE project_id=?1 AND deleted_at IS NULL ORDER BY name,id",[project])?,
        events:rows(db,"SELECT json_object('id',id,'title',title) FROM story_events
            WHERE project_id=?1 AND deleted_at IS NULL ORDER BY title,id",[project])?,
        worlds:rows(db,"SELECT json_object('id',id,'name',name) FROM worlds
            WHERE project_id=?1 AND deleted_at IS NULL ORDER BY name,id",[project])?,
        timelines:rows(db,"SELECT json_object('id',id,'worldId',world_id,'name',name) FROM timelines
            WHERE project_id=?1 AND deleted_at IS NULL ORDER BY name,id",[project])?,
        event_times:rows(db,"SELECT json_object('id',p.id,'eventId',p.event_id,'timelineId',p.timeline_id,
            'localTimeLabel',p.local_time_label,'precision',p.time_precision,'calendarName',c.name,
            'start',CASE WHEN json_extract(p.start_value_json,'$.schemaVersion')=1
                AND json_type(p.start_value_json,'$.tick')='integer'
                AND json_extract(p.start_value_json,'$.tick') BETWEEN -9007199254740991 AND 9007199254740991
                THEN json_extract(p.start_value_json,'$.tick') END,
            'end',CASE WHEN json_extract(p.end_value_json,'$.schemaVersion')=1
                AND json_type(p.end_value_json,'$.tick')='integer'
                AND json_extract(p.end_value_json,'$.tick') BETWEEN -9007199254740991 AND 9007199254740991
                THEN json_extract(p.end_value_json,'$.tick') END)
            FROM event_times p LEFT JOIN calendars c ON c.id=p.calendar_id AND c.project_id=p.project_id
            WHERE p.project_id=?1 AND p.deleted_at IS NULL ORDER BY p.created_at,p.id",[project])?,
        transfers:rows(db,"SELECT json_object('id',id,'triggerEventId',trigger_event_id,
            'sourceTimelineId',source_timeline_id,'targetTimelineId',target_timeline_id,
            'sourceEventTimeId',source_event_time_id,'targetEventTimeId',target_event_time_id,
            'transferType',transfer_type) FROM timeline_transfers WHERE project_id=?1 AND deleted_at IS NULL
            ORDER BY created_at,id",[project])?,
        states:rows(db,&format!("SELECT {STATE_JSON} FROM character_states WHERE project_id=?1 AND deleted_at IS NULL
            ORDER BY state_category,state_name,id"),[project])?,
        changes:rows(db,&format!("SELECT {CHANGE_JSON} FROM state_changes WHERE project_id=?1 ORDER BY created_at,id"),[project])?,
        arcs:rows(db,&format!("SELECT {ARC_JSON} FROM character_arcs WHERE project_id=?1 AND work_id=?2
            AND deleted_at IS NULL ORDER BY character_id,id"),params![project,work])?,
        arc_history:history(db,project,work,None)?,
    })
}

fn history(
    db: &Connection,
    project: &str,
    work: &str,
    only_id: Option<&str>,
) -> Result<Vec<ArcVersion>, String> {
    let mut statement=db.prepare_cached(
        "SELECT r.id,r.subject_id,r.revision_number,r.created_at,r.operation_summary,r.snapshot_json,r.snapshot_hash,
            (SELECT coalesce(json_extract(o.operation_data_json,'$.arcReference'),'null') FROM edit_operations o
             JOIN command_receipts c ON c.operation_id=o.id AND c.command_id=o.command_id
               AND c.environment_id=o.environment_id AND c.project_id=o.project_id AND c.transaction_id=o.transaction_id
               AND c.session_id=o.session_id AND c.operation_group_id=o.operation_group_id AND c.command_type=o.operation_type
             JOIN edit_sessions s ON s.id=o.session_id AND s.project_id=o.project_id AND s.environment_id=o.environment_id AND s.status='closed'
             WHERE o.target_type='character_arc' AND o.target_id=r.subject_id AND o.transaction_id=r.transaction_id
               AND o.project_id=r.project_id AND o.environment_id=r.environment_id
               AND o.operation_type=CASE WHEN r.operation_summary='removed' THEN 'character_arc.remove' ELSE 'character_arc.put' END
               AND json_extract(c.result_json,'$.entity_id')=r.subject_id)
         FROM revisions r JOIN character_arcs a ON a.id=r.subject_id AND a.project_id=r.project_id
         WHERE r.subject_type='character_arc' AND r.project_id=?1 AND a.work_id=?2 AND r.environment_id='development' AND (?3 IS NULL OR r.id=?3)
         ORDER BY r.created_at DESC,r.subject_id,r.revision_number DESC").map_err(save::sql_error)?;
    let mut records = statement
        .query(params![project, work, only_id])
        .map_err(save::sql_error)?;
    let mut versions = Vec::new();
    while let Some(row) = records.next().map_err(save::sql_error)? {
        require(
            versions.len() < MAX_ROWS,
            "人物弧光历史条目过多，无法完整读取。",
        )?;
        let id = row.get(0).map_err(save::sql_error)?;
        let arc_id: String = row.get(1).map_err(save::sql_error)?;
        let version = row.get(2).map_err(save::sql_error)?;
        let created_at = row.get(3).map_err(save::sql_error)?;
        let action: String = row.get(4).map_err(save::sql_error)?;
        let raw: String = row.get(5).map_err(save::sql_error)?;
        let digest: String = row.get(6).map_err(save::sql_error)?;
        let recorded: Option<String> = row.get(7).map_err(save::sql_error)?;
        let reference: Option<ArcReference> =
            serde_json::from_str(recorded.as_deref().ok_or(HISTORY)?).map_err(|_| HISTORY)?;
        require(
            matches!(action.as_str(), "created" | "edited" | "removed")
                && format!("{:x}", Sha256::digest(raw.as_bytes())) == digest,
            HISTORY,
        )?;
        let arc: Arc = serde_json::from_str(&raw).map_err(|_| HISTORY)?;
        require(arc.id == arc_id, HISTORY)?;
        versions.push(ArcVersion {
            id,
            arc_id,
            version,
            created_at,
            action,
            arc,
            reference,
        });
    }
    Ok(versions)
}

fn write(db: &Connection, sql: &str, parameters: impl Params) -> Result<(), String> {
    require(
        db.execute(sql, parameters).map_err(save::sql_error)? == 1,
        SCOPE,
    )
}

fn character(db: &Connection, project: &str, id: &str) -> Result<(), String> {
    require(
        exists(
            db,
            "SELECT EXISTS(SELECT 1 FROM characters WHERE project_id=?1 AND id=?2 AND deleted_at IS NULL)",
            params![project, id],
        )?,
        SCOPE,
    )
}

fn referenced_state(db: &Connection, project: &str, id: &str) -> Result<bool, String> {
    exists(
        db,
        "SELECT EXISTS(SELECT 1 FROM state_changes WHERE project_id=?1 AND state_id=?2)",
        params![project, id],
    )
}

fn state(db: &Connection, project: &str, id: &str) -> Result<Value, String> {
    Ok(rows(db,&format!("SELECT {STATE_JSON} FROM character_states WHERE project_id=?1 AND id=?2 AND deleted_at IS NULL"),
        params![project,id])?.pop().unwrap_or(Value::Null))
}

fn update_state(
    db: &Connection,
    project: &str,
    value: &State,
    before: &Value,
    now: i64,
) -> Result<(), String> {
    require(
        name(&value.state_category, 100)
            && name(&value.state_name, 150)
            && text(&value.description, 20000)
            && matches!(
                value.value_type.as_str(),
                "string" | "number" | "integer" | "boolean" | "object" | "array"
            ),
        INVALID,
    )?;
    character(db, project, &value.character_id)?;
    if !before.is_null() {
        require(
            before["characterId"].as_str() == Some(&value.character_id),
            SCOPE,
        )?;
        if before["valueType"].as_str() != Some(&value.value_type) {
            require(!referenced_state(db, project, &value.id)?, REFERENCED)?;
        }
    }
    require(
        !exists(
            db,
            "SELECT EXISTS(SELECT 1 FROM character_states WHERE project_id=?1 AND character_id=?2
        AND state_category=?3 AND state_name=?4 AND id<>?5 AND deleted_at IS NULL)",
            params![
                project,
                value.character_id,
                value.state_category.trim(),
                value.state_name.trim(),
                value.id
            ],
        )?,
        DUPLICATE,
    )?;
    write(db,"INSERT INTO character_states(id,project_id,character_id,state_category,state_name,description,value_type,created_at,updated_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?8) ON CONFLICT(id) DO UPDATE SET
         state_category=excluded.state_category,state_name=excluded.state_name,description=excluded.description,
         value_type=excluded.value_type,updated_at=max(updated_at,excluded.updated_at)
         WHERE character_states.project_id=excluded.project_id AND character_states.character_id=excluded.character_id
         AND character_states.deleted_at IS NULL",
        params![value.id,project,value.character_id,value.state_category.trim(),value.state_name.trim(),value.description,value.value_type,now])
}

fn valid_json(value: &Value, depth: usize) -> bool {
    if depth > 24 {
        return false;
    }
    match value {
        Value::Number(number) if number.is_i64() || number.is_u64() => number
            .as_i64()
            .is_some_and(|integer| (-MAX_SAFE..=MAX_SAFE).contains(&integer)),
        Value::Array(items) => items.iter().all(|item| valid_json(item, depth + 1)),
        Value::Object(items) => items.values().all(|item| valid_json(item, depth + 1)),
        _ => true,
    }
}

fn valid_value(value: &Value, kind: &str) -> bool {
    if value.is_null() {
        return true;
    }
    let typed = match kind {
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.as_i64().is_some(),
        "boolean" => value.is_boolean(),
        "object" => value.is_object(),
        "array" => value.is_array(),
        _ => false,
    };
    typed && valid_json(value, 0) && value.to_string().len() <= 65536
}

fn append(db: &Connection, project: &str, change: &Change, now: i64) -> Result<Value, String> {
    require(
        (1..=5).contains(&change.importance) && text(&change.change_description, 20000),
        INVALID,
    )?;
    character(db, project, &change.character_id)?;
    require(
        exists(
            db,
            "SELECT EXISTS(SELECT 1 FROM story_events WHERE project_id=?1 AND id=?2 AND deleted_at IS NULL)",
            params![project, change.event_id],
        )?,
        SCOPE,
    )?;
    let definition = state(db, project, &change.state_id)?;
    require(
        definition["characterId"].as_str() == Some(&change.character_id),
        SCOPE,
    )?;
    let value_type = definition["valueType"].as_str().ok_or(HISTORY)?;
    require(
        (!change.before_value.is_null() || !change.after_value.is_null())
            && valid_value(&change.before_value, value_type)
            && valid_value(&change.after_value, value_type),
        VALUE_TYPE,
    )?;
    let timeline = if let Some(id) = &change.effective_event_time_id {
        Some(
            db.query_row(
                "SELECT p.timeline_id FROM event_times p JOIN timelines t ON t.id=p.timeline_id
            AND t.project_id=p.project_id WHERE p.id=?1 AND p.event_id=?2 AND p.project_id=?3
            AND p.deleted_at IS NULL AND t.deleted_at IS NULL",
                params![id, change.event_id, project],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(save::sql_error)?
            .ok_or(SCOPE)?,
        )
    } else {
        None
    };
    if let Some(id) = &change.transfer_id {
        require(exists(db,"SELECT EXISTS(SELECT 1 FROM timeline_transfers WHERE id=?1 AND project_id=?2
          AND trigger_event_id=?3 AND target_timeline_id=?4 AND target_event_time_id=?5 AND deleted_at IS NULL)",
          params![id,project,change.event_id,timeline,change.effective_event_time_id])?,SCOPE)?;
    }
    require(
        !exists(
            db,
            "SELECT EXISTS(SELECT 1 FROM state_changes WHERE id=?1)",
            [&change.id],
        )?,
        DUPLICATE,
    )?;
    write(db,"INSERT INTO state_changes(id,project_id,event_id,character_id,state_id,before_value_json,after_value_json,
        change_description,importance,effective_event_time_id,effective_timeline_id,transfer_id,created_at)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
        params![change.id,project,change.event_id,change.character_id,change.state_id,change.before_value.to_string(),
            change.after_value.to_string(),change.change_description,change.importance,change.effective_event_time_id,
            timeline,change.transfer_id,now])?;
    rows(
        db,
        &format!("SELECT {CHANGE_JSON} FROM state_changes WHERE project_id=?1 AND id=?2"),
        params![project, change.id],
    )?
    .pop()
    .ok_or_else(|| HISTORY.into())
}

fn active_arc(db: &Connection, project: &str, work: &str, id: &str) -> Result<Value, String> {
    Ok(rows(
        db,
        &format!(
            "SELECT {ARC_JSON} FROM character_arcs WHERE project_id=?1 AND work_id=?2 AND id=?3
        AND deleted_at IS NULL"
        ),
        params![project, work, id],
    )?
    .pop()
    .unwrap_or(Value::Null))
}

fn verify_reference(
    db: &Connection,
    project: &str,
    work: &str,
    arc: &Arc,
    reference: &ArcReference,
) -> Result<(), String> {
    const STALE: &str = "ARC_REFERENCE_CHANGED";
    require(
        reference.work_id != work
            && reference.arc_id != arc.id
            && [&reference.work_id, &reference.arc_id, &reference.history_id]
                .into_iter()
                .all(|id| ids::valid_id(id))
            && !reference.fields.is_empty()
            && reference.fields.len() <= 6
            && reference.version > 0
            && reference.head_version >= reference.version,
        SCOPE,
    )?;
    check_work(db, project, &reference.work_id, None)?;
    require(exists(db,"SELECT EXISTS(SELECT 1 FROM character_arcs
       WHERE id=?1 AND project_id=?2 AND work_id=?3 AND character_id=?4 AND revision=?5 AND deleted_at IS NULL)",
       params![reference.arc_id,project,reference.work_id,arc.character_id,reference.head_version])?, STALE)?;
    let version = history(db, project, &reference.work_id, Some(&reference.history_id))?
        .pop()
        .ok_or(STALE)?;
    require(
        version.arc_id == reference.arc_id
            && version.arc.character_id == arc.character_id
            && version.version == reference.version
            && version.action != "removed",
        STALE,
    )?;
    let source = json!(version.arc);
    let target = json!(arc);
    let mut seen = std::collections::HashSet::new();
    for key in &reference.fields {
        require(
            matches!(
                key.as_str(),
                "arcType"
                    | "initialState"
                    | "coreBelief"
                    | "centralConflict"
                    | "transformationDirection"
                    | "finalState"
            ) && seen.insert(key),
            INVALID,
        )?;
        require(source[key] == target[key], STALE)?;
    }
    Ok(())
}

fn put_arc(
    db: &Connection,
    project: &str,
    work: &str,
    arc: &Arc,
    before: &Value,
    now: i64,
) -> Result<(), String> {
    require(
        name(&arc.arc_type, 64)
            && [
                &arc.initial_state,
                &arc.core_belief,
                &arc.central_conflict,
                &arc.transformation_direction,
                &arc.final_state,
            ]
            .into_iter()
            .all(|value| text(value, 20000)),
        INVALID,
    )?;
    character(db, project, &arc.character_id)?;
    require(
        before.is_null() || before["characterId"].as_str() == Some(&arc.character_id),
        SCOPE,
    )?;
    require(
        !exists(
            db,
            "SELECT EXISTS(SELECT 1 FROM character_arcs WHERE project_id=?1 AND work_id=?2
        AND character_id=?3 AND id<>?4 AND deleted_at IS NULL)",
            params![project, work, arc.character_id, arc.id],
        )?,
        DUPLICATE,
    )?;
    write(db,"INSERT INTO character_arcs(id,project_id,work_id,character_id,initial_state,core_belief,central_conflict,
         transformation_direction,final_state,arc_type,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11)
         ON CONFLICT(id) DO UPDATE SET initial_state=excluded.initial_state,core_belief=excluded.core_belief,
         central_conflict=excluded.central_conflict,transformation_direction=excluded.transformation_direction,
         final_state=excluded.final_state,arc_type=excluded.arc_type,updated_at=max(updated_at,excluded.updated_at),
         revision=revision+1 WHERE character_arcs.project_id=excluded.project_id AND character_arcs.work_id=excluded.work_id
         AND character_arcs.character_id=excluded.character_id AND character_arcs.deleted_at IS NULL",
         params![arc.id,project,work,arc.character_id,arc.initial_state,arc.core_belief,arc.central_conflict,
            arc.transformation_direction,arc.final_state,arc.arc_type.trim(),now])
}

fn version_arc(
    db: &Connection,
    project: &str,
    transaction: &str,
    snapshot: &Value,
    action: &str,
    now: i64,
) -> Result<(), String> {
    let mut snapshot = snapshot.clone();
    let version = snapshot
        .as_object_mut()
        .and_then(|row| row.remove("version"))
        .and_then(|v| v.as_i64())
        .ok_or(HISTORY)?;
    let version = if action == "removed" {
        version.checked_add(1).ok_or(HISTORY)?
    } else {
        version
    };
    let arc: Arc = serde_json::from_value(snapshot).map_err(|_| HISTORY)?;
    let raw = serde_json::to_string(&arc).map_err(|_| HISTORY)?;
    let digest = format!("{:x}", Sha256::digest(raw.as_bytes()));
    let parent: Option<String> = db
        .query_row(
            "SELECT id FROM revisions WHERE subject_type='character_arc' AND subject_id=?1
        AND project_id=?2 AND environment_id='development' AND revision_number=?3",
            params![arc.id, project, version - 1],
            |r| r.get(0),
        )
        .optional()
        .map_err(save::sql_error)?;
    require((version == 1) == parent.is_none(), HISTORY)?;
    let kind = if action == "created" {
        "initial"
    } else {
        "manual"
    };
    write(db,"INSERT INTO revisions(id,environment_id,project_id,subject_type,subject_id,revision_number,parent_revision_id,
        transaction_id,revision_kind,operation_summary,snapshot_scope,snapshot_schema_version,snapshot_json,snapshot_hash,
        integrity_status,source,created_at)
        VALUES(?1,'development',?2,'character_arc',?3,?4,?5,?6,?7,?8,'entity',1,?9,?10,'verified','user',?11)",
        params![ids::new_id()?,project,arc.id,version,parent,transaction,kind,action,raw,digest,now])
}

pub(super) fn apply(
    db: &Connection,
    project: &str,
    work: &str,
    action: &Action,
    transaction: &str,
    now: i64,
) -> Result<(Value, Value), String> {
    match action {
        Action::PutState { state: value } => {
            let before = state(db, project, &value.id)?;
            update_state(db, project, value, &before, now)?;
            Ok((before, state(db, project, &value.id)?))
        }
        Action::RemoveState { id } => {
            let before = state(db, project, id)?;
            require(!before.is_null(), SCOPE)?;
            require(!referenced_state(db, project, id)?, REFERENCED)?;
            write(db,"UPDATE character_states SET deleted_at=max(updated_at,?1),updated_at=max(updated_at,?1)
                WHERE project_id=?2 AND id=?3 AND deleted_at IS NULL",params![now,project,id])?;
            Ok((before, Value::Null))
        }
        Action::AppendChange { change } => Ok((Value::Null, append(db, project, change, now)?)),
        Action::PutArc { arc, reference } => {
            if let Some(reference) = reference {
                verify_reference(db, project, work, arc, reference)?;
            }
            let before = active_arc(db, project, work, &arc.id)?;
            put_arc(db, project, work, arc, &before, now)?;
            let after = active_arc(db, project, work, &arc.id)?;
            version_arc(
                db,
                project,
                transaction,
                &after,
                if before.is_null() {
                    "created"
                } else {
                    "edited"
                },
                now,
            )?;
            Ok((before, after))
        }
        Action::RemoveArc { id } => {
            let before = active_arc(db, project, work, id)?;
            require(!before.is_null(), SCOPE)?;
            version_arc(db, project, transaction, &before, "removed", now)?;
            write(db,"UPDATE character_arcs SET deleted_at=max(updated_at,?1),updated_at=max(updated_at,?1),revision=revision+1
                WHERE project_id=?2 AND work_id=?3 AND id=?4 AND deleted_at IS NULL",params![now,project,work,id])?;
            Ok((before, Value::Null))
        }
    }
}
