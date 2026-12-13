use super::*;
use rusqlite::{OptionalExtension, Transaction};

pub(super) fn load(db: &Connection, project: &str) -> Result<Graph, String> {
    let revision = db
        .query_row(
            "SELECT event_graph_revision FROM projects WHERE id=?1 AND deleted_at IS NULL",
            [project],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_error)?
        .ok_or(MISSING)?;
    let events = db
        .prepare(
            "SELECT id,title,description,event_category,narrative_functions_json,importance
         FROM story_events WHERE project_id=?1 AND deleted_at IS NULL AND status<>'archived'
         ORDER BY created_at,id",
        )
        .map_err(sql_error)?
        .query_map([project], |row| {
            let functions: String = row.get(4)?;
            Ok(StoryEvent {
                id: row.get(0)?,
                title: row.get(1)?,
                description: row.get(2)?,
                event_category: row.get(3)?,
                narrative_functions: serde_json::from_str(&functions)
                    .map_err(|_| rusqlite::Error::InvalidQuery)?,
                importance: row.get(5)?,
            })
        })
        .map_err(sql_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| CORRUPT)?;
    let work_links = db.prepare(
        "SELECT l.event_id,l.work_id,l.usage_role,l.adaptation_note
         FROM event_work_links l JOIN works w ON w.project_id=l.project_id AND w.id=l.work_id
         WHERE l.project_id=?1 AND l.status='active' AND w.archived_at IS NULL AND w.deleted_at IS NULL
           AND NOT EXISTS (SELECT 1 FROM story_events e WHERE e.project_id=l.project_id
               AND e.id=l.event_id AND (e.status='archived' OR e.deleted_at IS NOT NULL))
         ORDER BY l.sort_order,l.event_id,l.work_id"
    ).map_err(sql_error)?.query_map([project], |row| Ok(WorkLink {
        event_id:row.get(0)?, work_id:row.get(1)?, usage_role:row.get(2)?, adaptation_note:row.get(3)?,
    })).map_err(sql_error)?.collect::<rusqlite::Result<Vec<_>>>().map_err(|_|CORRUPT)?;
    let relations = db
        .prepare(
            "SELECT id,source_event_id,target_event_id,relation_type,description,is_canonical
         FROM event_relations r WHERE project_id=?1 AND deleted_at IS NULL
           AND NOT EXISTS (SELECT 1 FROM story_events e WHERE e.project_id=r.project_id
               AND e.id IN (r.source_event_id,r.target_event_id)
               AND (e.status='archived' OR e.deleted_at IS NOT NULL))
         ORDER BY created_at,id",
        )
        .map_err(sql_error)?
        .query_map([project], |row| {
            Ok(Relation {
                id: row.get(0)?,
                source_event_id: row.get(1)?,
                target_event_id: row.get(2)?,
                relation_type: row.get(3)?,
                description: row.get(4)?,
                is_canonical: row.get(5)?,
            })
        })
        .map_err(sql_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| CORRUPT)?;
    let graph = Graph {
        revision,
        events,
        work_links,
        relations,
    };
    graph.verify()?;
    Ok(graph)
}

pub(super) struct Change {
    pub target_type: &'static str,
    pub id: String,
    pub inverse: Value,
}

pub(super) fn apply(
    tx: &Transaction<'_>,
    project: &str,
    graph: &Graph,
    action: &Action,
    now: i64,
) -> Result<Change, String> {
    let active = |id: &str| graph.events.iter().any(|e| e.id == id);
    match action {
        Action::PutEvent { event: e } => {
            let before = graph.events.iter().find(|event| event.id == e.id);
            require_one(tx.execute(
                "INSERT INTO story_events
                   (id,project_id,title,description,event_category,narrative_functions_json,importance,created_at,updated_at)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?8)
                 ON CONFLICT(id) DO UPDATE SET title=excluded.title,description=excluded.description,
                   event_category=excluded.event_category,narrative_functions_json=excluded.narrative_functions_json,
                   importance=excluded.importance,updated_at=max(updated_at,excluded.updated_at),revision=revision+1
                 WHERE project_id=excluded.project_id AND deleted_at IS NULL AND status<>'archived'",
                params![e.id,project,e.title,e.description,e.event_category,json!(e.narrative_functions).to_string(),e.importance,now],
            ))?;
            Ok(Change {
                target_type: "story_event",
                id: e.id.clone(),
                inverse: json!({"event":before}),
            })
        }
        Action::PutWorkLink { link } => {
            if !active(&link.event_id) {
                return Err(MISSING.into());
            }
            let before = graph
                .work_links
                .iter()
                .find(|l| l.event_id == link.event_id && l.work_id == link.work_id);
            let id=tx.query_row(
                "INSERT INTO event_work_links
                   (id,project_id,event_id,work_id,usage_role,adaptation_note,created_at,updated_at)
                 SELECT ?1,?2,?3,id,?5,?6,?7,?7 FROM works
                 WHERE id=?4 AND project_id=?2 AND archived_at IS NULL AND deleted_at IS NULL
                 ON CONFLICT(event_id,work_id) DO UPDATE SET usage_role=excluded.usage_role,
                   adaptation_note=excluded.adaptation_note,status='active',updated_at=max(updated_at,excluded.updated_at)
                 WHERE project_id=excluded.project_id RETURNING id",
                params![ids::new_id()?,project,link.event_id,link.work_id,link.usage_role,link.adaptation_note,now],
                |row|row.get(0),
            ).optional().map_err(sql_error)?.ok_or(MISSING)?;
            Ok(Change {
                target_type: "event_work_link",
                id,
                inverse: json!({"link":before}),
            })
        }
        Action::RemoveWorkLink { event_id, work_id } => {
            crate::presentations::require_event_link_detachable(tx, project, event_id, work_id)?;
            let before = graph
                .work_links
                .iter()
                .find(|l| l.event_id == *event_id && l.work_id == *work_id)
                .ok_or(MISSING)?;
            let id=tx.query_row(
                "UPDATE event_work_links SET status='archived',updated_at=max(updated_at,?1)
                 WHERE project_id=?2 AND event_id=?3 AND work_id=?4 AND status='active' RETURNING id",
                params![now,project,event_id,work_id],|row|row.get(0),
            ).optional().map_err(sql_error)?.ok_or(MISSING)?;
            Ok(Change {
                target_type: "event_work_link",
                id,
                inverse: json!({"link":before}),
            })
        }
        Action::PutRelation { relation: r } => {
            if !active(&r.source_event_id) || !active(&r.target_event_id) {
                return Err(MISSING.into());
            }
            let before = graph.relations.iter().find(|rel| rel.id == r.id);
            require_one(tx.execute(
                "INSERT INTO event_relations
                  (id,project_id,source_event_id,target_event_id,relation_type,description,is_canonical,created_at,updated_at)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?8)
                 ON CONFLICT(id) DO UPDATE SET source_event_id=excluded.source_event_id,target_event_id=excluded.target_event_id,
                   relation_type=excluded.relation_type,description=excluded.description,is_canonical=excluded.is_canonical,
                   updated_at=max(updated_at,excluded.updated_at)
                 WHERE project_id=excluded.project_id AND deleted_at IS NULL AND ?9",
                params![r.id,project,r.source_event_id,r.target_event_id,r.relation_type,r.description,r.is_canonical,now,before.is_some()],
            ))?;
            Ok(Change {
                target_type: "event_relation",
                id: r.id.clone(),
                inverse: json!({"relation":before}),
            })
        }
        Action::RemoveRelation { id } => {
            let before = graph
                .relations
                .iter()
                .find(|r| r.id == *id)
                .ok_or(MISSING)?;
            require_one(tx.execute(
                "UPDATE event_relations SET deleted_at=max(updated_at,?1),updated_at=max(updated_at,?1)
                 WHERE project_id=?2 AND id=?3 AND deleted_at IS NULL",params![now,project,id],
            ))?;
            Ok(Change {
                target_type: "event_relation",
                id: id.to_owned(),
                inverse: json!({"relation":before}),
            })
        }
    }
}
