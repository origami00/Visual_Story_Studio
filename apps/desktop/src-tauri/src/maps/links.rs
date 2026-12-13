//! The marker is the geographical identity. References survive image
//! replacement, layer reordering and a reversible marker archive.
use super::*;
use crate::asset_library::target_projection;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Target {
    pub target_type: String,
    pub target_id: String,
    pub target_revision: i64,
    pub usage_role: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Link {
    pub id: String,
    pub marker_id: String,
    pub map_id: String,
    #[serde(flatten)]
    target: Target,
    target_title: Option<String>,
    current_revision: Option<i64>,
}

struct Source {
    kind: &'static str,
    table: &'static str,
    column: &'static str,
}
const SOURCES: &[Source] = &[
    Source {
        kind: "storyNode",
        table: "image_marker_story_node_links",
        column: "node_id",
    },
    Source {
        kind: "storyEvent",
        table: "image_marker_story_event_links",
        column: "event_id",
    },
    Source {
        kind: "character",
        table: "image_marker_character_links",
        column: "character_id",
    },
];
fn source(kind: &str) -> Result<&'static Source, String> {
    SOURCES
        .iter()
        .find(|source| source.kind == kind)
        .ok_or_else(|| INVALID.into())
}

pub(super) fn load(db: &Connection, project: &str) -> Result<Vec<Link>, String> {
    // A test also drives the original pre-022 product through an interrupted
    // upgrade. Preserve the old snapshot bytes there. A current desktop must
    // always have the tables and cannot fall back to an empty projection.
    #[cfg(test)]
    if db
        .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
        .map_err(sql_error)?
        < 24
    {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for s in SOURCES {
        let sql=format!("SELECT l.id,l.marker_id,l.map_id,l.{},l.target_revision,l.usage_role,t.title,t.revision
            FROM {} l LEFT JOIN ({}) t ON t.id=l.{}
            WHERE l.project_id=?1 AND l.deleted_at IS NULL ORDER BY l.marker_id,l.id",
            s.column,s.table,target_projection(s.kind)?,s.column);
        let mut query = db.prepare_cached(&sql).map_err(sql_error)?;
        let mut rows = query.query([project]).map_err(sql_error)?;
        while let Some(row) = rows.next().map_err(sql_error)? {
            if out.len() >= 10_000 {
                return Err("地图关联过多，未能完整读取。".into());
            }
            let link = Link {
                id: row.get(0).map_err(sql_error)?,
                marker_id: row.get(1).map_err(sql_error)?,
                map_id: row.get(2).map_err(sql_error)?,
                target: Target {
                    target_type: s.kind.to_owned(),
                    target_id: row.get(3).map_err(sql_error)?,
                    target_revision: row.get(4).map_err(sql_error)?,
                    usage_role: row.get(5).map_err(sql_error)?,
                },
                target_title: row.get(6).map_err(sql_error)?,
                current_revision: row.get(7).map_err(sql_error)?,
            };
            if !ids::valid_id(&link.id) || !ids::valid_id(&link.target.target_id) {
                return Err(BAD.into());
            }
            out.push(link)
        }
    }
    Ok(out)
}

fn touch(
    data: &Data,
    tx: &Transaction<'_>,
    map: &str,
    marker: &str,
    now: i64,
) -> Result<(), String> {
    let current = data
        .markers
        .iter()
        .find(|m| m.id == marker && m.map_id == map && !m.archived)
        .ok_or(MISSING)?;
    // A link followed by an unlink must not revive a stale pre-link snapshot.
    require_one(tx.execute(
        "UPDATE image_map_markers SET updated_at=max(updated_at,?1),revision=revision+1
        WHERE id=?2 AND map_id=?3 AND project_id=?4 AND revision=?5 AND archived_at IS NULL",
        params![now, marker, map, data.project_id, current.revision],
    ))
}

pub(super) fn attach(
    data: &Data,
    tx: &Transaction<'_>,
    map: &str,
    marker: &str,
    target: &Target,
    now: i64,
) -> Result<Change, String> {
    let s = source(&target.target_type)?;
    let title = target.usage_role.trim();
    checked(
        ids::valid_id(&target.target_id)
            && label(title)
            && target.usage_role == title
            && title.chars().count() <= 100
            && (1..=serde_jcs::MAX_SAFE_INTEGER as i64).contains(&target.target_revision),
    )?;
    touch(data, tx, map, marker, now)?;
    if data.story_links.iter().any(|l| {
        l.marker_id == marker
            && l.target.target_type == target.target_type
            && l.target.target_id == target.target_id
            && l.target.usage_role == title
    }) {
        return Err("该标注已按此用途关联同一对象。".into());
    }
    let id = ids::new_id()?;
    let (scope, parent) = if s.kind == "storyNode" {
        (",work_id", ",parent")
    } else {
        ("", "")
    };
    let sql=format!("INSERT INTO {}(project_id,id,map_id,marker_id,{},target_revision,usage_role,created_at{scope})
        SELECT ?1,?2,?3,?4,id,revision,?7,?8{parent} FROM ({}) WHERE id=?5 AND revision=?6",
        s.table,s.column,target_projection(s.kind)?);
    let affected = tx
        .execute(
            &sql,
            params![
                data.project_id,
                id,
                map,
                marker,
                target.target_id,
                target.target_revision,
                title,
                now
            ],
        )
        .map_err(sql_error)?;
    if affected != 1 {
        return Err("对象已更新或不可用，请重新查找并选择。".into());
    }
    Ok(Change {
        target: "image_marker_link",
        id,
        before: Value::Null,
    })
}

pub(super) fn detach(
    data: &Data,
    tx: &Transaction<'_>,
    map: &str,
    marker: &str,
    id: &str,
    now: i64,
) -> Result<Change, String> {
    let old = data
        .story_links
        .iter()
        .find(|l| l.id == id && l.marker_id == marker && l.map_id == map)
        .ok_or(MISSING)?;
    let s = source(&old.target.target_type)?;
    touch(data, tx, map, marker, now)?;
    require_one(tx.execute(
        &format!(
            "UPDATE {} SET deleted_at=max(created_at,?1)
            WHERE id=?2 AND project_id=?3 AND map_id=?4 AND marker_id=?5 AND deleted_at IS NULL",
            s.table
        ),
        params![now, id, data.project_id, map, marker],
    ))?;
    Ok(Change {
        target: "image_marker_link",
        id: id.into(),
        before: json!(old),
    })
}
