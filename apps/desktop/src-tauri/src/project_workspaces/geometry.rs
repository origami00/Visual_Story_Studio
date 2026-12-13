//! A portable layout contains only panel roles, proportions and project references.
//! Device coordinates and paths deliberately cannot deserialize as slot fields.
use super::{INVALID, SCOPE};
use crate::{ids, manuscripts, save::sql_error};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Geometry {
    tree: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    slots: Option<Vec<Slot>>,
}
#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Slot {
    role: Role,
    target: Target,
}
#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
enum Role {
    Reference,
    Navigator,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Target {
    work_id: String,
    document_id: String,
    chapter_id: String,
}

fn tree<'a>(node: &'a Value, depth: usize, seen: &mut HashSet<&'a str>) -> bool {
    let Some(obj) = node.as_object() else {
        return false;
    };
    let Some(id) = node["id"].as_str() else {
        return false;
    };
    if seen.len() >= 47
        || depth > 24
        || id.is_empty()
        || id.len() > 80
        || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        || !seen.insert(id)
    {
        return false;
    }
    if let Some(kind) = node["kind"].as_str() {
        return obj.len() == 2
            && (kind == "script") == (id == "script")
            && matches!(
                kind,
                "script" | "tree" | "history" | "preview" | "properties"
            );
    }
    id != "script"
        && obj.len() == 5
        && matches!(node["axis"].as_str(), Some("x" | "y"))
        && node["ratio"].as_f64().is_some_and(|r| r > 0.0 && r < 1.0)
        && tree(&node["first"], depth + 1, seen)
        && tree(&node["second"], depth + 1, seen)
}

impl Geometry {
    pub(super) fn checked(&self) -> Result<(), String> {
        let mut ids = HashSet::new();
        if !tree(&self.tree, 0, &mut ids)
            || !ids.contains("script")
            || self.slots.as_ref().is_some_and(|slots| {
                slots.len() > 3
                    || slots.iter().any(|s| {
                        let t = &s.target;
                        ![&t.work_id, &t.document_id, &t.chapter_id]
                            .iter()
                            .all(|i| ids::valid_id(i))
                    })
            })
        {
            return Err(INVALID.into());
        }
        Ok(())
    }
    pub(super) fn available(&self, targets: &mut Targets<'_>) -> Result<bool, String> {
        for slot in self.slots.iter().flatten() {
            if !targets.has(&slot.target)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

pub(super) fn active_document(
    db: &Connection,
    project: &str,
    document: &str,
) -> Result<Option<String>, String> {
    use rusqlite::OptionalExtension;
    if !ids::valid_id(project) || !ids::valid_id(document) {
        return Err(SCOPE.into());
    }
    db.query_row(
        "SELECT w.id FROM documents d JOIN works w ON w.id=d.work_id
         JOIN projects p ON w.project_id=p.id WHERE p.id=?1 AND p.deleted_at IS NULL AND d.id=?2
         AND w.archived_at IS NULL AND w.deleted_at IS NULL AND d.deleted_at IS NULL
         AND d.status<>'archived' AND d.editor_type='novel' AND d.format='prose'",
        [project, document],
        |r| r.get(0),
    )
    .optional()
    .map_err(sql_error)
}

// Load each referenced manuscript once per transaction and retain only chapter identities.
pub(super) struct Targets<'a> {
    db: &'a Connection,
    project: &'a str,
    cache: HashMap<String, (String, HashSet<String>)>,
}
impl<'a> Targets<'a> {
    pub(super) fn new(db: &'a Connection, project: &'a str) -> Self {
        Self {
            db,
            project,
            cache: HashMap::new(),
        }
    }
    fn has(&mut self, target: &Target) -> Result<bool, String> {
        if !self.cache.contains_key(&target.document_id) {
            if active_document(self.db, self.project, &target.document_id)?.as_ref()
                != Some(&target.work_id)
            {
                return Ok(false);
            }
            let info = manuscripts::get(self.db, self.project, &target.document_id)?;
            let chapters = info
                .chapters
                .into_iter()
                .filter(|c| !c.archived)
                .map(|c| c.id)
                .collect();
            self.cache.insert(info.document_id, (info.id, chapters));
        }
        Ok(self
            .cache
            .get(&target.document_id)
            .is_some_and(|(id, chapters)| {
                *id == target.work_id && chapters.contains(&target.chapter_id)
            }))
    }
}
