use super::{BAD, FAILED, PROJECT_ENV, types::*};
use crate::{maps::geometry::validate, save::sql_error};
use rusqlite::{Connection, Row, params};
use sha2::{Digest, Sha256};

pub(super) fn digest(value: &[u8]) -> String {
    format!("{:x}", Sha256::digest(value))
}

fn collect<T>(
    db: &Connection,
    sql: &str,
    project: &str,
    mut read: impl FnMut(&Row<'_>) -> Result<T, String>,
) -> Result<Vec<T>, String> {
    let mut query = db.prepare_cached(sql).map_err(sql_error)?;
    let mut rows = query.query([project]).map_err(sql_error)?;
    let mut all = Vec::new();
    while let Some(row) = rows.next().map_err(sql_error)? {
        all.push(read(row)?);
    }
    Ok(all)
}
fn frame(row: &Row<'_>) -> rusqlite::Result<Frame> {
    Ok(Frame {
        id: row.get(0)?,
        name: row.get(1)?,
        world_id: row.get(2)?,
        asset_id: row.get(3)?,
        asset_version_id: row.get(4)?,
    })
}

pub(super) fn load(db: &Connection, project: &str) -> Result<Data, String> {
    let maps = collect(
        db,
        "SELECT id,name,world_id,asset_id,asset_version_id FROM image_maps
      WHERE project_id=?1 ORDER BY created_at,id",
        project,
        |r| frame(r).map_err(sql_error),
    )?;
    let atlases = collect(
        db,
        "SELECT id,name,world_id,asset_id,asset_version_id,map_id FROM map_atlases
      WHERE project_id=?1 ORDER BY created_at,id",
        project,
        |r| {
            Ok(Atlas {
                frame: frame(r).map_err(sql_error)?,
                map_id: r.get(5).map_err(sql_error)?,
            })
        },
    )?;
    let lore = collect(
        db,
        "SELECT id,name,status='archived' OR deleted_at IS NOT NULL FROM lore_entities
      WHERE project_id=?1 ORDER BY created_at,id",
        project,
        |r| {
            Ok(Choice {
                id: r.get(0).map_err(sql_error)?,
                name: r.get(1).map_err(sql_error)?,
                archived: r.get(2).map_err(sql_error)?,
            })
        },
    )?;
    let features = collect(
        db,
        "SELECT id,atlas_id,revision,archived_at IS NOT NULL,generation_id,name,
       description,feature_type,vertices_json,lore_entity_id FROM atlas_features
       WHERE project_id=?1 ORDER BY created_at,id",
        project,
        |r| {
            let kind = r.get::<_, String>(7).map_err(sql_error)?;
            let vertices = r.get::<_, String>(8).map_err(sql_error)?;
            let fields = Fields {
                name: r.get(5).map_err(sql_error)?,
                description: r.get(6).map_err(sql_error)?,
                feature_type: serde_json::from_value(serde_json::Value::String(kind))
                    .map_err(|_| BAD)?,
                vertices: serde_json::from_str(&vertices).map_err(|_| BAD)?,
                lore_entity_id: r.get(9).map_err(sql_error)?,
            };
            if !validate(fields.feature_type.kind(), &fields.vertices) {
                return Err(BAD.into());
            }
            Ok(Feature {
                id: r.get(0).map_err(sql_error)?,
                atlas_id: r.get(1).map_err(sql_error)?,
                revision: r.get(2).map_err(sql_error)?,
                archived: r.get(3).map_err(sql_error)?,
                generation_id: r.get(4).map_err(sql_error)?,
                fields,
            })
        },
    )?;
    let mut query=db.prepare_cached(
        "SELECT r.id,r.subject_id,r.revision_number,r.operation_summary,r.snapshot_scope,r.snapshot_schema_version,
                 r.snapshot_json,r.snapshot_hash,r.integrity_status
           FROM revisions r JOIN atlas_features f ON f.id=r.subject_id AND f.project_id=r.project_id
          WHERE r.project_id=?1 AND r.environment_id=?2 AND r.subject_type='atlas_feature'
          ORDER BY r.subject_id,r.revision_number DESC",
    ).map_err(sql_error)?;
    let mut rows = query
        .query(params![project, PROJECT_ENV])
        .map_err(sql_error)?;
    let mut history = Vec::new();
    while let Some(row) = rows.next().map_err(sql_error)? {
        let raw: String = row.get(6).map_err(|_| BAD)?;
        let hash: String = row.get(7).map_err(|_| BAD)?;
        if digest(raw.as_bytes()) != hash
            || row.get::<_, String>(4).map_err(|_| BAD)? != "entity"
            || row.get::<_, i64>(5).map_err(|_| BAD)? != 1
            || row.get::<_, String>(8).map_err(|_| BAD)? != "verified"
        {
            return Err(BAD.into());
        }
        let fields: Fields = serde_json::from_str(&raw).map_err(|_| BAD)?;
        if !validate(fields.feature_type.kind(), &fields.vertices) {
            return Err(BAD.into());
        }
        history.push(History {
            id: row.get(0).map_err(sql_error)?,
            feature_id: row.get(1).map_err(sql_error)?,
            revision: row.get(2).map_err(sql_error)?,
            reason: row.get(3).map_err(sql_error)?,
            fields,
        });
    }
    let mut data = Data {
        project_id: project.into(),
        snapshot: String::new(),
        maps,
        atlases,
        features,
        history,
        lore,
    };
    data.snapshot = digest(&serde_json::to_vec(&data).map_err(|_| FAILED)?);
    Ok(data)
}
