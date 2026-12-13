use super::types::*;
use crate::save::sql_error;
use rusqlite::{Connection, Row, types::Type};
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

fn from_json<T: DeserializeOwned>(row: &Row<'_>, index: usize) -> rusqlite::Result<T> {
    let value: String = row.get(index)?;
    serde_json::from_str(&value).map_err(|error| {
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

fn named(row: &Row<'_>) -> rusqlite::Result<NamedRecord> {
    Ok(NamedRecord {
        id: row.get(0)?,
        project_id: row.get(1)?,
        title: row.get(2)?,
        archived: row.get(3)?,
    })
}

pub(super) fn projection(db: &Connection, project: &str) -> Result<Data, String> {
    let characters = list(
        db,
        "SELECT id, project_id, revision, status='archived' OR deleted_at IS NOT NULL,
                name, character_type, description,
                coalesce(json_extract(metadata_json, '$.aliases'), '[]'),
                coalesce(json_extract(metadata_json, '$.profile'), '{}')
         FROM characters WHERE project_id=?1 ORDER BY created_at, id",
        project,
        |row| {
            Ok(Character {
                id: row.get(0)?,
                project_id: row.get(1)?,
                revision: row.get(2)?,
                archived: row.get(3)?,
                fields: CharacterFields {
                    name: row.get(4)?,
                    character_type: row.get(5)?,
                    description: row.get(6)?,
                    aliases: from_json(row, 7)?,
                    profile: from_json(row, 8)?,
                },
            })
        },
    )?;
    let works = list(
        db,
        "SELECT id, project_id, name, archived_at IS NOT NULL OR deleted_at IS NOT NULL
         FROM works WHERE project_id=?1 ORDER BY created_at, id",
        project,
        named,
    )?;
    let links = list(
        db,
        "SELECT id, project_id, character_id, work_id, status='active', revision,
                display_name, usage_role, role_description, local_profile_override_json
         FROM character_work_links WHERE project_id=?1 ORDER BY created_at, id",
        project,
        |row| {
            Ok(WorkLink {
                id: row.get(0)?,
                project_id: row.get(1)?,
                character_id: row.get(2)?,
                work_id: row.get(3)?,
                active: row.get(4)?,
                revision: row.get(5)?,
                fields: WorkFields {
                    display_name: row.get(6)?,
                    usage_role: row.get(7)?,
                    role_description: row.get(8)?,
                    local_profile: from_json(row, 9)?,
                },
            })
        },
    )?;
    let relations = list(
        db,
        "SELECT id, project_id, valid_to_event_id, status='ended',
                source_character_id, target_character_id, relation_type, description, valid_from_event_id
         FROM character_relations WHERE project_id=?1 ORDER BY created_at, id",
        project,
        |row| Ok(Relation {
            id: row.get(0)?,
            project_id: row.get(1)?,
            valid_to_event_id: row.get(2)?,
            ended: row.get(3)?,
            fields: RelationFields {
                source_character_id: row.get(4)?,
                target_character_id: row.get(5)?,
                relation_type: row.get(6)?,
                description: row.get(7)?,
                valid_from_event_id: row.get(8)?,
            },
        }),
    )?;
    let events = list(
        db,
        "SELECT id, project_id, title, status!='active' OR deleted_at IS NOT NULL
         FROM story_events WHERE project_id=?1 ORDER BY created_at, id",
        project,
        named,
    )?;
    let schema: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(sql_error)?;
    let references = if schema >= 10 {
        list(db,
            "SELECT u.id,u.project_id,u.character_id,l.id,l.name,u.usage_role,u.alias,u.context_note,
                    l.status='archived' OR l.deleted_at IS NOT NULL
             FROM lore_character_usages u JOIN lore_entities l ON l.id=u.lore_entity_id AND l.project_id=u.project_id
             WHERE u.project_id=?1 ORDER BY u.created_at,u.id",
            project, |row| {
                let context = [row.get::<_,String>(5)?,row.get(6)?,row.get(7)?]
                    .into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(" · ");
                Ok(Reference {
                    id: row.get(0)?, project_id: row.get(1)?,character_id: row.get(2)?,
                    reference_type: "lore",target_id: row.get(3)?,work_id: None,label:row.get(4)?,
                    context,archived:row.get(8)?,
                })
            },
        )?
    } else {
        Vec::new()
    };
    let mut data = Data {
        project_id: project.to_owned(),
        snapshot: String::new(),
        characters,
        works,
        links,
        relations,
        events,
        references,
        changes: [],
    };
    let bytes = serde_json::to_vec(&data).map_err(|_| "MIGRATION_SQL_FAILED")?;
    data.snapshot = format!("{:x}", Sha256::digest(&bytes));
    Ok(data)
}
