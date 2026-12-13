use super::{BAD_HISTORY, ENVIRONMENT, SQL_FAILED, types::*};
use crate::save::sql_error;
use rusqlite::{Connection, Row, types::Type};
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

pub(super) fn seal(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn from_json<T: DeserializeOwned>(row: &Row<'_>, index: usize) -> rusqlite::Result<T> {
    let raw: String = row.get(index)?;
    serde_json::from_str(&raw).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(index, Type::Text, Box::new(error))
    })
}

fn choice<T: DeserializeOwned>(row: &Row<'_>, index: usize) -> rusqlite::Result<T> {
    let raw: String = row.get(index)?;
    serde_json::from_value(serde_json::Value::String(raw)).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(index, Type::Text, Box::new(error))
    })
}

fn list<T>(
    db: &Connection,
    sql: &str,
    project: &str,
    row: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, String> {
    let mut query = db.prepare_cached(sql).map_err(sql_error)?;
    query
        .query_map([project], row)
        .map_err(sql_error)?
        .collect::<rusqlite::Result<_>>()
        .map_err(sql_error)
}

fn record(row: &Row<'_>) -> rusqlite::Result<Record> {
    Ok(Record {
        id: row.get(0)?,
        project_id: row.get(1)?,
    })
}

fn version(row: &Row<'_>) -> rusqlite::Result<Version> {
    Ok(Version {
        record: record(row)?,
        revision: row.get(2)?,
    })
}

pub(super) fn projection(db: &Connection, project: &str) -> Result<Data, String> {
    let worlds = list(
        db,
        "SELECT id, project_id, revision, name, description, world_type, parent_world_id,
                status='archived' OR deleted_at IS NOT NULL
         FROM worlds WHERE project_id=?1 ORDER BY created_at,id",
        project,
        |row| {
            Ok(World {
                version: version(row)?,
                archived: row.get(7)?,
                fields: WorldFields {
                    name: row.get(3)?,
                    description: row.get(4)?,
                    world_type: choice(row, 5)?,
                    parent_world_id: row.get(6)?,
                },
            })
        },
    )?;
    let entities = list(db,
        "SELECT id, project_id, revision, name, description, world_id, entity_type,
                coalesce(json_extract(metadata_json,'$.attributes'),'[]'),
                coalesce(json_extract(metadata_json,'$.sources'),'[]'), status='archived' OR deleted_at IS NOT NULL
         FROM lore_entities WHERE project_id=?1 ORDER BY created_at,id",
        project, |row| Ok(Lore {
            version: version(row)?,
            archived: row.get(9)?,
            fields: LoreFields {
                name: row.get(3)?, description: row.get(4)?, world_id: row.get(5)?, entity_type: row.get(6)?,
                attributes: from_json(row,7)?, sources: from_json(row,8)?,
            }
        }),
    )?;
    let proposals = list(db,
        "SELECT id, project_id, revision, entity_id, base_revision, stage, fields_json
         FROM lore_proposals WHERE project_id=?1 AND stage IN ('proposal','pending') ORDER BY created_at,id",
        project, |row| Ok(Proposal {
            version: version(row)?,
            entity_id: row.get(3)?, base_revision: row.get(4)?, stage: row.get(5)?, fields: from_json(row,6)?,
        }),
    )?;
    let relations = list(
        db,
        "SELECT id,project_id,source_entity_id,target_entity_id,relation_type,description
         FROM lore_relations WHERE project_id=?1 AND status='active' ORDER BY created_at,id",
        project,
        |row| {
            Ok(Relation {
                record: record(row)?,
                source_entity_id: row.get(2)?,
                target_entity_id: row.get(3)?,
                relation_type: row.get(4)?,
                description: row.get(5)?,
            })
        },
    )?;
    let targets = list(db,
        "SELECT id, project_id, name, 'work' AS kind, id AS work_id, archived_at IS NOT NULL OR deleted_at IS NOT NULL
          FROM works WHERE project_id=?1
         UNION ALL SELECT n.id,w.project_id,n.title,'storyNode',w.id,
            w.archived_at IS NOT NULL OR w.deleted_at IS NOT NULL OR n.deleted_at IS NOT NULL OR n.status='archived'
          FROM story_nodes n JOIN works w ON w.id=n.work_id WHERE w.project_id=?1
         UNION ALL SELECT e.id,e.project_id,e.title,'storyEvent',NULL,e.deleted_at IS NOT NULL OR e.status!='active'
          FROM story_events e WHERE e.project_id=?1
         UNION ALL SELECT d.id,w.project_id,d.title,'document',w.id,
            w.archived_at IS NOT NULL OR w.deleted_at IS NOT NULL OR d.deleted_at IS NOT NULL OR d.status='archived'
          FROM documents d JOIN works w ON w.id=d.work_id WHERE w.project_id=?1
         UNION ALL SELECT c.id,c.project_id,c.name,'character',NULL,c.deleted_at IS NOT NULL OR c.status='archived'
          FROM characters c WHERE c.project_id=?1
         ORDER BY kind,id",
        project, |row| Ok(UsageTarget {
            record: record(row)?, name: row.get(2)?, target_type: choice(row,3)?,
            work_id: row.get(4)?, world_id: None, archived: row.get(5)?,
        }),
    )?;
    let usages = list(db,
        "SELECT id,project_id,lore_entity_id,work_id,'work' AS kind,usage_role,alias,context_note,created_at
          FROM lore_work_usages WHERE project_id=?1
         UNION ALL SELECT id,project_id,lore_entity_id,node_id,'storyNode',usage_role,alias,context_note,created_at
          FROM lore_story_node_usages WHERE project_id=?1
         UNION ALL SELECT id,project_id,lore_entity_id,event_id,'storyEvent',usage_role,alias,context_note,created_at
          FROM lore_story_event_usages WHERE project_id=?1
         UNION ALL SELECT id,project_id,lore_entity_id,document_id,'document',usage_role,alias,context_note,created_at
          FROM lore_document_usages WHERE project_id=?1
         UNION ALL SELECT id,project_id,lore_entity_id,character_id,'character',usage_role,alias,context_note,created_at
          FROM lore_character_usages WHERE project_id=?1
         ORDER BY created_at,id,kind",
        project, |row| Ok(Usage {
            record: record(row)?, lore_entity_id: row.get(2)?, target_id: row.get(3)?, target_type: choice(row,4)?,
            usage_role: row.get(5)?, alias: row.get(6)?, context_note: row.get(7)?,
        }),
    )?;
    let history = history(db, project)?;
    let version: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(sql_error)?;
    let (calendars, timelines) = if version >= 11 {
        super::rules::scopes(db, project)?
    } else {
        (vec![], vec![])
    };
    let rules = if version >= 12 {
        super::rules::load(db, project)?
    } else {
        vec![]
    };
    let mut data = Data {
        project_id: project.into(),
        snapshot: String::new(),
        worlds,
        entities,
        relations,
        targets,
        usages,
        proposals,
        history,
        calendars,
        timelines,
        rules,
    };
    let bytes = serde_json::to_vec(&data).map_err(|_| SQL_FAILED)?;
    data.snapshot = seal(&bytes);
    Ok(data)
}

fn history(db: &Connection, project: &str) -> Result<Vec<History>, String> {
    let mut query = db.prepare_cached(
        "SELECT id,project_id,revision_number,subject_id,operation_summary,snapshot_json,snapshot_hash,
                snapshot_scope,snapshot_schema_version,integrity_status
         FROM revisions WHERE subject_type='lore_entity' AND project_id=?1 AND environment_id=?2
         ORDER BY subject_id,revision_number",
    ).map_err(sql_error)?;
    let mut rows = query.query((project, ENVIRONMENT)).map_err(sql_error)?;
    let mut entries = Vec::new();
    while let Some(row) = rows.next().map_err(sql_error)? {
        let raw: String = row.get(5).map_err(|_| BAD_HISTORY)?;
        let hash: String = row.get(6).map_err(|_| BAD_HISTORY)?;
        if seal(raw.as_bytes()) != hash
            || row.get::<_, String>(7).map_err(sql_error)? != "entity"
            || row.get::<_, i64>(8).map_err(sql_error)? != 1
            || row.get::<_, String>(9).map_err(sql_error)? != "verified"
        {
            return Err(BAD_HISTORY.into());
        }
        entries.push(History {
            version: version(row).map_err(sql_error)?,
            entity_id: row.get(3).map_err(sql_error)?,
            reason: row.get(4).map_err(sql_error)?,
            fields: serde_json::from_str(&raw).map_err(|_| BAD_HISTORY)?,
        });
    }
    Ok(entries)
}
