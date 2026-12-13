//! D10 project workspaces. A configuration or default change is metadata
//! only. The view opens a saved configuration in a separate, explicit step.
mod commands;
mod geometry;
#[cfg(test)]
mod tests;

use crate::{ids, save::sql_error};
pub(crate) use commands::{Request, Saved, commit};
use geometry::{Geometry, Targets, active_document};
use rusqlite::{Connection, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

const INVALID: &str = "WORKSPACE_INVALID";
const SCOPE: &str = "WORKSPACE_SCOPE";
const STALE: &str = "WORKSPACE_CONFLICT";
const BLOCKED: &str = "WORKSPACE_UNAVAILABLE";
const MAX: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Layout {
    id: String,
    name: String,
    profile: String,
    active: bool,
    revision: i64,
    version: i64,
    updated_at: i64,
    available: bool,
    geometry: Option<Geometry>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Space {
    id: String,
    name: String,
    description: String,
    primary: bool,
    archived: bool,
    revision: i64,
    updated_at: i64,
    layouts: Vec<Layout>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Directory {
    project_id: String,
    snapshot: String,
    spaces: Vec<Space>,
}
impl Directory {
    fn space(&self, id: &str) -> Result<&Space, String> {
        self.spaces
            .iter()
            .find(|s| s.id == id)
            .ok_or_else(|| SCOPE.into())
    }
}
impl Space {
    fn layout(&self, id: &str) -> Result<&Layout, String> {
        self.layouts
            .iter()
            .find(|l| l.id == id)
            .ok_or_else(|| SCOPE.into())
    }
}

fn directory(db: &Connection, project: &str, document: &str) -> Result<Directory, String> {
    active_document(db, project, document)?.ok_or(SCOPE)?;
    let mut spaces=db.prepare_cached(
        "SELECT id,name,description,is_default,deleted_at IS NOT NULL,revision,updated_at
         FROM workspaces WHERE scope='project' AND project_id=?1 ORDER BY deleted_at IS NOT NULL,is_default DESC,name,id")
        .map_err(sql_error)?.query_map([project],|r|Ok(Space{
            id:r.get(0)?,name:r.get(1)?,description:r.get(2)?,primary:r.get(3)?,archived:r.get(4)?,
            revision:r.get(5)?,updated_at:r.get(6)?,layouts:Vec::new()
        })).map_err(sql_error)?.collect::<Result<Vec<_>,_>>().map_err(sql_error)?;
    let mut indices = HashMap::new();
    for (i, s) in spaces.iter().enumerate() {
        if !ids::valid_id(&s.id) {
            return Err(INVALID.into());
        }
        indices.insert(s.id.clone(), i);
    }
    let mut statement=db.prepare_cached(
        "SELECT l.workspace_id,l.id,l.layout_name,l.screen_profile,l.is_active,l.revision,
            l.layout_schema_version,l.updated_at,l.layout_json
         FROM workspace_layouts l JOIN workspaces w ON w.id=l.workspace_id
         WHERE w.scope='project' AND w.project_id=?1 ORDER BY l.workspace_id,l.is_active DESC,l.updated_at DESC,l.id")
        .map_err(sql_error)?;
    let mut rows = statement.query(params![project]).map_err(sql_error)?;
    let mut targets = Targets::new(db, project);
    let mut hash = Sha256::new();
    hash.update(b"vss.project-workspaces.v1\0");
    hash.update(project.as_bytes());
    while let Some(r) = rows.next().map_err(sql_error)? {
        let owner: String = r.get(0).map_err(sql_error)?;
        let parent = &mut spaces[*indices.get(&owner).ok_or(SCOPE)?];
        let id: String = r.get(1).map_err(sql_error)?;
        let version: i64 = r.get(6).map_err(sql_error)?;
        if !ids::valid_id(&id) || !(1..=MAX).contains(&version) {
            return Err(INVALID.into());
        }
        let raw: String = r.get(8).map_err(sql_error)?;
        hash.update(Sha256::digest(raw.as_bytes()));
        // An unknown template stays intact and does not make all layouts unusable.
        let geometry = if version == 1 {
            serde_json::from_str::<Geometry>(&raw)
                .ok()
                .filter(|g| g.checked().is_ok())
        } else {
            None
        };
        let available = if let Some(g) = geometry.as_ref() {
            g.available(&mut targets)?
        } else {
            false
        };
        parent.layouts.push(Layout {
            id,
            name: r.get(2).map_err(sql_error)?,
            profile: r.get(3).map_err(sql_error)?,
            active: r.get(4).map_err(sql_error)?,
            revision: r.get(5).map_err(sql_error)?,
            version,
            updated_at: r.get(7).map_err(sql_error)?,
            available,
            geometry,
        });
    }
    hash.update(serde_json::to_vec(&spaces).map_err(|_| INVALID)?);
    Ok(Directory {
        project_id: project.to_owned(),
        snapshot: format!("{:x}", hash.finalize()),
        spaces,
    })
}

pub(crate) fn load(db: &Connection, project: &str, document: &str) -> Result<Directory, String> {
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let data = directory(&tx, project, document)?;
    tx.commit().map_err(sql_error)?;
    Ok(data)
}
