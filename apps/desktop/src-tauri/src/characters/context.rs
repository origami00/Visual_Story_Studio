//! A person-scoped read model. Its evidence has separate lifetimes from D06
//! directory commands, so loading it never changes their historical fingerprints.
use super::{INVALID, MISSING};
use crate::{ids, save::sql_error};
use rusqlite::{Connection, params};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Context {
    project_id: String,
    character_id: String,
    cards: Vec<Value>,
    events: Vec<Value>,
    times: Vec<Value>,
    changes: Vec<Value>,
    time_relations: Vec<Value>,
    cyclic_order_lines: Vec<String>,
    transfers: Vec<Value>,
    relations: Vec<Value>,
    appearances: Vec<Value>,
    viewpoints: Vec<Value>,
    protagonists: Vec<Value>,
    loops: Vec<Value>,
    arcs: Vec<Value>,
}

// An appearance in a node is intentionally absent here. Sharing a scene with an
// event presentation does not identify the person as a participant or viewpoint.
const EVENTS: &str = "WITH personal(event_id) AS (
  SELECT event_id FROM state_changes WHERE project_id=?1 AND character_id=?2
  UNION SELECT valid_from_event_id FROM character_relations WHERE project_id=?1 AND (source_character_id=?2 OR target_character_id=?2)
  UNION SELECT valid_to_event_id FROM character_relations WHERE project_id=?1 AND (source_character_id=?2 OR target_character_id=?2)
  UNION SELECT event_id FROM event_presentations WHERE project_id=?1 AND viewpoint_character_id=?2 AND deleted_at IS NULL
  UNION SELECT event_id FROM inciting_incident_profiles WHERE project_id=?1 AND protagonist_id=?2 AND deleted_at IS NULL
) ";

// Cycles may pass through events unrelated to the person. Check all authored
// before/after edges on their lines without returning unrelated event identities.
fn cyclic_lines(db: &Connection, project: &str, person: &str) -> Result<Vec<String>, String> {
    let sql=format!("{EVENTS} SELECT r.timeline_id,r.source_event_id,r.target_event_id,r.relation_type
        FROM time_relations r WHERE r.project_id=?1 AND r.deleted_at IS NULL AND r.relation_type IN ('before','after')
        AND r.timeline_id IN (SELECT t.timeline_id FROM event_times t JOIN personal p ON p.event_id=t.event_id
          WHERE t.project_id=?1 AND t.deleted_at IS NULL)");
    let mut stmt = db.prepare_cached(&sql).map_err(sql_error)?;
    let mut rows = stmt.query(params![project, person]).map_err(sql_error)?;
    let mut lines = BTreeMap::<String, Vec<(String, String)>>::new();
    while let Some(row) = rows.next().map_err(sql_error)? {
        let (line, source, target, kind): (String, String, String, String) = (
            row.get(0).map_err(sql_error)?,
            row.get(1).map_err(sql_error)?,
            row.get(2).map_err(sql_error)?,
            row.get(3).map_err(sql_error)?,
        );
        let edge = if kind == "before" {
            (source, target)
        } else {
            (target, source)
        };
        lines.entry(line).or_default().push(edge);
    }
    let mut cyclic = Vec::new();
    for (line, edges) in lines {
        let mut outgoing = HashMap::<&str, Vec<&str>>::new();
        let mut incoming = HashMap::<&str, usize>::new();
        for (from, to) in &edges {
            outgoing.entry(from).or_default().push(to);
            incoming.entry(from).or_insert(0);
            *incoming.entry(to).or_insert(0) += 1;
        }
        let mut ready: Vec<_> = incoming
            .iter()
            .filter_map(|(&id, &degree)| (degree == 0).then_some(id))
            .collect();
        let mut seen = 0;
        while let Some(id) = ready.pop() {
            seen += 1;
            if let Some(next) = outgoing.get(id) {
                for target in next {
                    let degree = incoming
                        .get_mut(target)
                        .expect("destination was registered");
                    *degree -= 1;
                    if *degree == 0 {
                        ready.push(target);
                    }
                }
            }
        }
        if seen != incoming.len() {
            cyclic.push(line)
        }
    }
    Ok(cyclic)
}

pub(crate) fn load(db: &Connection, project: &str, person: &str) -> Result<Context, String> {
    if !ids::valid_id(project) || !ids::valid_id(person) {
        return Err(INVALID.into());
    }
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    if !tx
        .prepare(
            "SELECT 1 FROM characters c JOIN projects p ON p.id=c.project_id
      WHERE c.project_id=?1 AND c.id=?2 AND p.deleted_at IS NULL",
        )
        .map_err(sql_error)?
        .exists(params![project, person])
        .map_err(sql_error)?
    {
        return Err(MISSING.into());
    }
    let rows = |sql: &str| -> Result<Vec<Value>, String> {
        let mut statement = tx.prepare_cached(sql).map_err(sql_error)?;
        let mut cursor = statement
            .query(params![project, person])
            .map_err(sql_error)?;
        let mut result = Vec::new();
        while let Some(row) = cursor.next().map_err(sql_error)? {
            let raw: String = row.get(0).map_err(sql_error)?;
            result.push(serde_json::from_str(&raw).map_err(|_| super::SQL_FAILED)?);
        }
        Ok(result)
    };
    let context=Context {
        project_id:project.into(),character_id:person.into(),
        cards:rows("SELECT json_object('id',l.id,'workId',w.id,'work',w.name,'displayName',l.display_name,
         'role',l.usage_role,'description',l.role_description,'profile',json(l.local_profile_override_json),
         'active',json(CASE WHEN l.status='active' AND w.deleted_at IS NULL AND w.archived_at IS NULL THEN 'true' ELSE 'false' END))
         FROM character_work_links l JOIN works w ON w.id=l.work_id AND w.project_id=l.project_id
         WHERE l.project_id=?1 AND l.character_id=?2 ORDER BY w.name,w.id")?,
        events:rows(&format!("{EVENTS} SELECT json_object('id',e.id,'title',e.title,'description',e.description,
          'archived',json(CASE WHEN e.status<>'active' OR e.deleted_at IS NOT NULL THEN 'true' ELSE 'false' END),
          'uses',json((SELECT json_group_array(json_object('id',l.id,'workId',w.id,'work',w.name,'role',l.usage_role))
              FROM event_work_links l JOIN works w ON w.id=l.work_id AND w.project_id=l.project_id
              WHERE l.project_id=e.project_id AND l.event_id=e.id AND l.status='active' AND w.deleted_at IS NULL AND w.archived_at IS NULL)))
          FROM story_events e JOIN personal x ON x.event_id=e.id WHERE e.project_id=?1 ORDER BY e.title,e.id"))?,
        times:rows(&format!("{EVENTS} SELECT json_object('id',t.id,'eventId',t.event_id,'timelineId',l.id,'timeline',l.name,'model',l.time_model,'worldId',w.id,'world',w.name,
          'calendarId',t.calendar_id,'calendar',k.name,'precision',t.time_precision,'label',t.local_time_label,
          'hasEnd',json(CASE WHEN t.end_value_json IS NULL THEN 'false' ELSE 'true' END),
          'start',CASE WHEN json_extract(t.start_value_json,'$.schemaVersion')=1 AND json_type(t.start_value_json,'$.tick')='integer'
             AND json_extract(t.start_value_json,'$.tick') BETWEEN -9007199254740991 AND 9007199254740991 THEN json_extract(t.start_value_json,'$.tick') END,
          'end',CASE WHEN json_extract(t.end_value_json,'$.schemaVersion')=1 AND json_type(t.end_value_json,'$.tick')='integer'
             AND json_extract(t.end_value_json,'$.tick') BETWEEN -9007199254740991 AND 9007199254740991 THEN json_extract(t.end_value_json,'$.tick') END)
          FROM event_times t JOIN personal x ON x.event_id=t.event_id JOIN timelines l ON l.id=t.timeline_id AND l.project_id=t.project_id
          JOIN worlds w ON w.id=l.world_id AND w.project_id=l.project_id LEFT JOIN calendars k ON k.id=t.calendar_id AND k.project_id=t.project_id
          WHERE t.project_id=?1 AND t.deleted_at IS NULL AND l.deleted_at IS NULL AND w.deleted_at IS NULL ORDER BY w.name,l.name,t.id"))?,
        cyclic_order_lines:cyclic_lines(&tx,project,person)?,
        time_relations:rows(&format!("{EVENTS} SELECT json_object('id',r.id,'from',r.source_event_id,'to',r.target_event_id,
          'line',r.timeline_id,'kind',r.relation_type) FROM time_relations r JOIN personal a ON a.event_id=r.source_event_id
          JOIN personal b ON b.event_id=r.target_event_id WHERE r.project_id=?1 AND r.deleted_at IS NULL ORDER BY r.id"))?,
        changes:rows("SELECT json_object('id',c.id,'eventId',c.event_id,'stateId',s.id,'state',s.state_name,'category',s.state_category,
          'before',json(c.before_value_json),'after',json(c.after_value_json),'description',c.change_description,
          'timeId',c.effective_event_time_id,'transferId',c.transfer_id)
          FROM state_changes c JOIN character_states s ON s.id=c.state_id AND s.project_id=c.project_id AND s.character_id=c.character_id
          WHERE c.project_id=?1 AND c.character_id=?2 ORDER BY s.state_category,s.state_name,c.id")?,
        transfers:rows("SELECT DISTINCT json_object('id',t.id,'eventId',t.trigger_event_id,'type',t.transfer_type,'description',t.description,
          'fromWorld',sw.name,'fromLine',sl.name,'fromLineId',sl.id,'fromTimeId',t.source_event_time_id,
          'toWorld',tw.name,'toLine',tl.name,'toLineId',tl.id,'toTimeId',t.target_event_time_id)
          FROM state_changes c JOIN timeline_transfers t ON t.id=c.transfer_id AND t.project_id=c.project_id AND t.trigger_event_id=c.event_id
          JOIN timelines sl ON sl.id=t.source_timeline_id AND sl.project_id=t.project_id
          JOIN timelines tl ON tl.id=t.target_timeline_id AND tl.project_id=t.project_id
          JOIN worlds sw ON sw.id=t.source_world_id AND sw.project_id=t.project_id
          JOIN worlds tw ON tw.id=t.target_world_id AND tw.project_id=t.project_id
          WHERE c.project_id=?1 AND c.character_id=?2 AND t.deleted_at IS NULL ORDER BY 1")?,
        relations:rows("SELECT json_object('id',r.id,'fromId',a.id,'from',a.name,'toId',b.id,'to',b.name,'type',r.relation_type,
          'description',r.description,'startEvent',r.valid_from_event_id,'endEvent',r.valid_to_event_id,'status',r.status)
          FROM character_relations r JOIN characters a ON a.id=r.source_character_id AND a.project_id=r.project_id
          JOIN characters b ON b.id=r.target_character_id AND b.project_id=r.project_id
          WHERE r.project_id=?1 AND (a.id=?2 OR b.id=?2) ORDER BY r.created_at,r.id")?,
        appearances:rows("SELECT json_object('id',u.id,'nodeId',n.id,'node',n.title,'workId',w.id,'work',w.name,'cardId',u.character_work_link_id,'description',u.description,'archived',json(CASE WHEN n.status='archived' OR w.archived_at IS NOT NULL OR w.deleted_at IS NOT NULL THEN 'true' ELSE 'false' END))
          FROM story_node_character_links u JOIN story_nodes n ON n.id=u.node_id AND n.work_id=u.work_id
          JOIN works w ON w.id=u.work_id AND w.project_id=u.project_id
          WHERE u.project_id=?1 AND u.character_id=?2 AND u.deleted_at IS NULL AND n.deleted_at IS NULL ORDER BY w.name,n.title,u.id")?,
        viewpoints:rows("SELECT json_object('id',u.id,'eventId',u.event_id,'nodeId',n.id,'node',n.title,'workId',w.id,'work',w.name,'description',u.description,'revealOrder',u.reveal_order,'archived',json(CASE WHEN n.status='archived' OR w.archived_at IS NOT NULL OR w.deleted_at IS NOT NULL THEN 'true' ELSE 'false' END))
          FROM event_presentations u JOIN story_nodes n ON n.id=u.node_id AND n.work_id=u.work_id
          JOIN works w ON w.id=u.work_id AND w.project_id=u.project_id
          WHERE u.project_id=?1 AND u.viewpoint_character_id=?2 AND u.deleted_at IS NULL AND n.deleted_at IS NULL ORDER BY w.name,u.reveal_order,u.id")?,
        protagonists:rows("SELECT json_object('eventId',event_id,'disruption',disruption,'description',life_change_description)
          FROM inciting_incident_profiles WHERE project_id=?1 AND protagonist_id=?2 AND deleted_at IS NULL ORDER BY event_id")?,
        loops:rows(&format!("{EVENTS} SELECT json_object('id',l.id,'name',l.name,'kind',l.loop_type,'status',l.consistency_status,'eventId',m.event_id)
          FROM causal_loop_events m JOIN personal x ON x.event_id=m.event_id JOIN causal_loops l ON l.id=m.loop_id AND l.project_id=m.project_id
          WHERE m.project_id=?1 AND l.deleted_at IS NULL AND m.deleted_at IS NULL ORDER BY l.id,m.sequence_order"))?,
        arcs:rows("SELECT json_object('id',a.id,'workId',w.id,'work',w.name,'type',a.arc_type,'initial',a.initial_state,'final',a.final_state,'version',a.revision)
          FROM character_arcs a JOIN works w ON w.id=a.work_id AND w.project_id=a.project_id
          WHERE a.project_id=?1 AND a.character_id=?2 AND a.deleted_at IS NULL ORDER BY w.name,a.id")?,
    };
    tx.commit().map_err(sql_error)?;
    Ok(context)
}
