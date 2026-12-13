use super::{BAD, FAILED, types::*};
use crate::save::sql_error;
use rusqlite::{Connection, Row};
use sha2::{Digest, Sha256};

fn values<T>(
    db: &Connection,
    sql: &str,
    project: &str,
    mut row: impl FnMut(&Row<'_>) -> Result<T, String>,
) -> Result<Vec<T>, String> {
    let mut query = db.prepare_cached(sql).map_err(sql_error)?;
    let mut rows = query.query([project]).map_err(sql_error)?;
    let mut result = Vec::new();
    while let Some(record) = rows.next().map_err(sql_error)? {
        result.push(row(record)?);
    }
    Ok(result)
}

fn map(row: &Row<'_>) -> rusqlite::Result<Map> {
    Ok(Map {
        id: row.get(0)?,
        revision: row.get(1)?,
        details: Details {
            name: row.get(2)?,
            description: row.get(3)?,
            world_id: row.get(4)?,
            lore_entity_id: row.get(5)?,
        },
        image: Image {
            asset_id: row.get(6)?,
            asset_version_id: row.get(7)?,
        },
    })
}
fn layer(row: &Row<'_>) -> rusqlite::Result<Layer> {
    Ok(Layer {
        id: row.get(0)?,
        map_id: row.get(1)?,
        name: row.get(2)?,
        order: row.get(3)?,
        visible: row.get(4)?,
        revision: row.get(5)?,
    })
}
fn marker(row: &Row<'_>) -> Result<Marker, String> {
    let kind = row.get::<_, String>(8).map_err(sql_error)?;
    let raw = row.get::<_, String>(9).map_err(sql_error)?;
    let fields = MarkFields {
        name: row.get(4).map_err(sql_error)?,
        note: row.get(5).map_err(sql_error)?,
        layer_id: row.get(6).map_err(sql_error)?,
        lore_entity_id: row.get(7).map_err(sql_error)?,
        geometry_kind: serde_json::from_value(serde_json::Value::String(kind)).map_err(|_| BAD)?,
        vertices: serde_json::from_str(&raw).map_err(|_| BAD)?,
    };
    if !super::geometry::validate(fields.geometry_kind, &fields.vertices) {
        return Err(BAD.into());
    }
    Ok(Marker {
        id: row.get(0).map_err(sql_error)?,
        map_id: row.get(1).map_err(sql_error)?,
        archived: row.get(2).map_err(sql_error)?,
        revision: row.get(3).map_err(sql_error)?,
        fields,
    })
}
fn choice(row: &Row<'_>) -> rusqlite::Result<Choice> {
    Ok(Choice {
        id: row.get(0)?,
        name: row.get(1)?,
        world_id: row.get(2)?,
        archived: row.get(3)?,
    })
}

pub(super) fn data(db: &Connection, project: &str) -> Result<Data, String> {
    let maps = values(
        db,
        "SELECT id,revision,name,description,world_id,lore_entity_id,asset_id,asset_version_id
        FROM image_maps WHERE project_id=?1 ORDER BY created_at,id",
        project,
        |r| map(r).map_err(sql_error),
    )?;
    let layers = values(
        db,
        "SELECT id,map_id,name,sort_order,visible,revision FROM image_map_layers
        WHERE project_id=?1 ORDER BY map_id,sort_order,id",
        project,
        |r| layer(r).map_err(sql_error),
    )?;
    let markers=values(db,"SELECT id,map_id,archived_at IS NOT NULL,revision,name,note,layer_id,lore_entity_id,geometry_kind,vertices_json
        FROM image_map_markers WHERE project_id=?1 ORDER BY created_at,id",project,marker)?;
    let worlds = values(
        db,
        "SELECT id,name,NULL,status='archived' OR deleted_at IS NOT NULL
        FROM worlds WHERE project_id=?1 ORDER BY created_at,id",
        project,
        |r| choice(r).map_err(sql_error),
    )?;
    let lore = values(
        db,
        "SELECT id,name,world_id,status='archived' OR deleted_at IS NOT NULL
        FROM lore_entities WHERE project_id=?1 ORDER BY created_at,id",
        project,
        |r| choice(r).map_err(sql_error),
    )?;
    let mut data = Data {
        project_id: project.into(),
        snapshot: String::new(),
        maps,
        layers,
        markers,
        story_links: super::links::load(db, project)?,
        worlds,
        lore,
    };
    let bytes = serde_json::to_vec(&data).map_err(|_| FAILED)?;
    data.snapshot = format!("{:x}", Sha256::digest(bytes));
    Ok(data)
}
