//! Event, narrative and worldline evidence read under a single SQLite snapshot.
use super::{Graph, MISSING, storage};
use crate::{ids, save};
use rusqlite::{Connection, params};
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Proof {
    project_id: String,
    document_id: String,
    work_id: String,
    graph: Graph,
    works: Vec<Value>,
    presentations: Vec<Value>,
    causal_edges: Vec<Value>,
    rules: Vec<Value>,
    loop_details: Vec<Value>,
}

pub(crate) fn read(db: &Connection, project: &str, document: &str) -> Result<Proof, String> {
    if !ids::valid_id(project) || !ids::valid_id(document) {
        return Err(MISSING.into());
    }
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    let work=tx.query_row("SELECT w.id FROM documents d JOIN works w ON w.id=d.work_id
      WHERE d.id=?1 AND w.project_id=?2 AND d.deleted_at IS NULL AND w.archived_at IS NULL AND w.deleted_at IS NULL",
      params![document,project],|r|r.get(0)).map_err(|e|match e {rusqlite::Error::QueryReturnedNoRows=>MISSING.to_owned(),other=>save::sql_error(other)})?;
    let rows = |sql: &str| storage::rows(&tx, project, sql);
    let proof=Proof{
        project_id:project.into(),document_id:document.into(),work_id:work,
        graph:storage::graph(&tx,project)?,
        works:rows("SELECT json_object('id',id,'name',name) FROM works WHERE project_id=?1 AND deleted_at IS NULL AND archived_at IS NULL ORDER BY name,id")?,
        presentations:rows("SELECT json_object('id',p.id,'eventId',e.id,'workId',w.id,'nodeId',n.id,'node',n.title,
           'kind',p.presentation_type,'reveal',p.reveal_order,'description',p.description,'viewpoint',c.name,'linkId',l.id)
           FROM event_presentations p JOIN story_events e ON e.id=p.event_id AND e.project_id=p.project_id
           JOIN event_work_links l ON l.id=p.event_work_link_id AND l.event_id=e.id AND l.work_id=p.work_id AND l.project_id=p.project_id
           JOIN works w ON w.id=p.work_id AND w.project_id=p.project_id JOIN story_nodes n ON n.id=p.node_id AND n.work_id=w.id
           LEFT JOIN characters c ON c.id=p.viewpoint_character_id AND c.project_id=p.project_id
           WHERE p.project_id=?1 AND p.deleted_at IS NULL AND e.deleted_at IS NULL AND e.status='active' AND l.status='active'
           AND n.deleted_at IS NULL AND w.deleted_at IS NULL AND w.archived_at IS NULL ORDER BY w.name,w.id,p.reveal_order,p.id")?,
        causal_edges:rows("SELECT json_object('id',r.id,'from',r.source_event_id,'to',r.target_event_id,'kind',r.relation_type,
           'canonical',json(CASE WHEN r.is_canonical=1 THEN 'true' ELSE 'false' END),'description',r.description)
           FROM event_relations r JOIN story_events a ON a.id=r.source_event_id AND a.project_id=r.project_id
           JOIN story_events b ON b.id=r.target_event_id AND b.project_id=r.project_id WHERE r.project_id=?1 AND r.deleted_at IS NULL
           AND a.deleted_at IS NULL AND b.deleted_at IS NULL AND a.status='active' AND b.status='active' ORDER BY r.id")?,
        rules:rows("SELECT json_object('id',id,'name',name,'scope',rule_scope,'worldId',world_id,'lineId',timeline_id,
           'description',description,'status',status,'priority',priority,'conditions',json(conditions_json),'consequences',json(consequences_json))
           FROM temporal_rules WHERE project_id=?1 AND deleted_at IS NULL ORDER BY priority DESC,name,id")?,
        loop_details:rows("SELECT json_object('id',id,'consistency',consistency_status,'origin',origin_status,'rules',json(rules_json))
           FROM causal_loops WHERE project_id=?1 AND deleted_at IS NULL ORDER BY id")?,

    };
    tx.commit().map_err(save::sql_error)?;
    Ok(proof)
}
