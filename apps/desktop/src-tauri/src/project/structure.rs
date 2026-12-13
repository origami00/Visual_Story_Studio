//! D02 remains optional. A node belongs to a Work and a versioned template;
//! a document item can be a navigation target, never the identity of the node.
#[cfg(test)]
mod core_tests;
mod history;
mod links;
mod scenes;
mod store;
#[cfg(all(test, windows))]
mod tests;
mod tree;

use super::Project;
use crate::{
    ids,
    manuscripts::{self, Work},
    save::{Command, Effect, require_one as one, sql_error as sql},
};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

const CONFLICT: &str = "REVISION_CONFLICT";
const INVALID: &str = "故事骨架数据不完整或层级不一致，已停止操作。";
const HISTORY: &str = "HISTORY_INVALID";
const TARGET: &str = "找不到当前作品中的目标，请刷新后重试。";
const MAX: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Level {
    id: String,
    name: String,
    index: i64,
    kind: String,
    allow_children: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Template {
    id: String,
    name: String,
    description: String,
    version: i64,
    levels: Vec<Level>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct NodeData {
    title: String,
    summary: String,
    notes: String,
    attributes: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Node {
    id: String,
    parent_id: Option<String>,
    level_id: String,
    order: usize,
    archived: bool,
    archive_root_id: Option<String>,
    revision: i64,
    primary_variant_id: Option<String>,
    #[serde(
        default = "scenes::draft_status",
        skip_serializing_if = "scenes::is_draft"
    )]
    status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scene: Option<scenes::Details>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    metadata_extensions: BTreeMap<String, Value>,
    #[serde(flatten)]
    data: NodeData,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Link {
    id: String,
    node_id: String,
    document_id: String,
    chapter_id: String,
    variant_id: String,
    chapter_title: String,
    chapter_archived: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LinkVariant {
    id: String,
    node_id: String,
    name: String,
    primary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    id: String,
    revision: i64,
    name: String,
    node_id: Option<String>,
    created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct StructureView {
    work_id: String,
    revision: i64,
    document_id: String,
    document_revision: i64,
    template_id: Option<String>,
    templates: Vec<Template>,
    nodes: Vec<Node>,
    links: Vec<Link>,
    history: Vec<Entry>,
    selected_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    link_variants: Vec<LinkVariant>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    scene_available: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    relations: Vec<scenes::Relation>,
}

impl StructureView {
    fn template(&self) -> Result<&Template, String> {
        self.templates
            .iter()
            .find(|t| Some(&t.id) == self.template_id.as_ref())
            .ok_or_else(|| "请先为作品选择故事骨架模板。".into())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct StructureRequest {
    work_id: String,
    #[serde(default)]
    document_id: Option<String>,
    expected_revision: i64,
    command_id: String,
    action: Action,
}

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Action {
    Scene {
        scene_level_id: String,
        change: scenes::Change,
    },
    CreateTemplate {
        name: String,
        description: String,
        levels: Vec<String>,
    },
    SelectTemplate {
        template_id: String,
    },
    Create {
        parent_id: Option<String>,
        level_id: String,
        data: NodeData,
    },
    Update {
        node_id: String,
        data: NodeData,
    },
    Move {
        node_id: String,
        parent_id: Option<String>,
        index: usize,
    },
    Copy {
        node_id: String,
        parent_id: Option<String>,
        index: usize,
    },
    Archive {
        node_id: String,
    },
    Restore {
        node_id: String,
    },
    Link {
        node_id: String,
        document_id: String,
        chapter_id: String,
        expected_document_revision: i64,
        variant_id: Option<String>,
        create_variant: bool,
    },
    Unlink {
        link_id: String,
    },
}

impl Action {
    fn name(&self) -> &'static str {
        match self {
            Self::Scene { change, .. } => change.name(),
            Self::CreateTemplate { .. } => "创建层级模板",
            Self::SelectTemplate { .. } => "选择层级模板",
            Self::Create { .. } => "新建节点",
            Self::Update { .. } => "编辑节点",
            Self::Move { .. } => "移动节点",
            Self::Copy { .. } => "复制子树",
            Self::Archive { .. } => "归档子树",
            Self::Restore { .. } => "恢复子树",
            Self::Link { .. } => "关联正文",
            Self::Unlink { .. } => "解除正文关联",
        }
    }
}

// Also called by the standalone manuscript reader. Projects without links,
// including pre-006 projects, must not require any template or new column.
pub(crate) fn validate_links(db: &Connection, project: &str, work: &Work) -> Result<(), String> {
    let linked: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM document_node_links WHERE document_id=?1)",
            [&work.document_id],
            |r| r.get(0),
        )
        .map_err(sql)?;
    if linked {
        store::view(db, project, work, false)?;
    }
    Ok(())
}

fn current(
    db: &Connection,
    project: &str,
    work_id: &str,
    document_id: Option<&str>,
) -> Result<(Work, StructureView), String> {
    if !ids::valid_id(work_id) {
        return Err(TARGET.into());
    }
    let ready:bool=db.query_row("SELECT count(*)=3 FROM pragma_table_info('works') WHERE name IN ('structure_template_id','archived_at','revision')",[],|r|r.get(0)).map_err(sql)?;
    if !ready {
        return Err(
            "此项目尚未启用故事骨架格式，请先通过项目升级流程完成升级。独立正文仍可继续写作。"
                .into(),
        );
    }
    let document: String = if let Some(id) = document_id {
        if !ids::valid_id(id) {
            return Err(TARGET.into());
        }
        id.into()
    } else {
        db.query_row(
            "SELECT min(d.id) FROM works w JOIN documents d ON d.work_id=w.id
             WHERE w.project_id=?1 AND w.id=?2 AND w.deleted_at IS NULL AND w.archived_at IS NULL
               AND d.deleted_at IS NULL AND d.status<>'archived'
               AND d.document_type IN ('notes','novel') AND d.format='prose'
               AND d.editor_type='novel' AND d.assembly_mode='custom' HAVING count(*)=1",
            params![project, work_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?
        .ok_or("请先选择这部作品中要使用的小说文稿。")?
    };
    let active: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id
         WHERE d.id=?1 AND d.work_id=?2 AND w.project_id=?3 AND d.deleted_at IS NULL
           AND d.status<>'archived' AND w.deleted_at IS NULL AND w.archived_at IS NULL)",
            params![document, work_id, project],
            |row| row.get(0),
        )
        .map_err(sql)?;
    if !active {
        return Err(TARGET.into());
    }
    let work = manuscripts::get(db, project, &document)?;
    if work.id != work_id {
        return Err(TARGET.into());
    }
    let mut view = store::view(db, project, &work, true)?;
    history::populate(db, project, &mut view)?;
    Ok((work, view))
}

impl Project {
    pub(crate) fn structure_read(
        &self,
        work_id: &str,
        document_id: Option<&str>,
    ) -> Result<StructureView, String> {
        let tx = self.db.unchecked_transaction().map_err(sql)?;
        self.verify()?;
        let (_, view) = current(&tx, self.id(), work_id, document_id)?;
        tx.commit().map_err(sql)?;
        Ok(view)
    }

    pub(crate) fn structure_history(
        &self,
        work_id: &str,
        document_id: Option<&str>,
        id: &str,
    ) -> Result<StructureView, String> {
        let tx = self.db.unchecked_transaction().map_err(sql)?;
        self.verify()?;
        let (_, view) = current(&tx, self.id(), work_id, document_id)?;
        let entry = view.history.iter().find(|e| e.id == id).ok_or(TARGET)?;
        let old = history::preview(&tx, self.id(), &view, entry)?;
        tx.commit().map_err(sql)?;
        Ok(old)
    }

    pub(crate) fn structure_edit(
        &mut self,
        request: &StructureRequest,
    ) -> Result<StructureView, String> {
        edit(&self.db, self.id(), &self.binding.actor, request, || {
            self.verify()
        })
    }
}

// The same domain transaction runs with a native identity guard in the desktop,
// or with a real isolated SQLite fixture in cross-platform core tests.
fn edit(
    db: &Connection,
    project: &str,
    actor: &str,
    request: &StructureRequest,
    verify: impl Fn() -> Result<(), String>,
) -> Result<StructureView, String> {
    if !(1..MAX).contains(&request.expected_revision) {
        return Err(CONFLICT.into());
    }
    let mut payload = json!({"work_id": request.work_id, "expected_revision": request.expected_revision,
                            "action": request.action});
    // Old receipts have no routing assertion. They remain replayable only
    // through the unambiguous legacy route that created them.
    if let Some(document_id) = &request.document_id {
        payload["editor_document_id"] = json!(document_id);
    }
    let command = Command::new(
        project,
        actor,
        &request.command_id,
        "structure.edit",
        payload,
    )?;
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate).map_err(sql)?;
    verify()?;
    let (work, mut before) = current(
        &tx,
        project,
        &request.work_id,
        request.document_id.as_deref(),
    )?;
    let replay = command.replay_scoped(&tx, &work.document_id, "work", Some(&work.id))?;
    if let Some(receipt) = replay {
        let latest = before.history.first().ok_or(HISTORY)?;
        if before.revision != request.expected_revision + 1
            || receipt["snapshot_id"] != latest.id
            || receipt["work_id"] != before.work_id
            || receipt["structure_revision"] != before.revision
        {
            return Err(CONFLICT.into());
        }
        history::preview(&tx, project, &before, latest)?;
        before.selected_id = latest.node_id.clone();
        tx.commit().map_err(sql)?;
        return Ok(before);
    }
    if before.revision != request.expected_revision {
        return Err(CONFLICT.into());
    }
    let updated: i64 = tx
        .query_row(
            "SELECT updated_at FROM works WHERE id=?1 AND project_id=?2",
            params![work.id, project],
            |r| r.get(0),
        )
        .map_err(sql)?;
    let now = ids::now_ms()
        .max(work.updated_at)
        .max(updated.checked_add(1).ok_or(CONFLICT)?)
        .max(before.history.first().map_or(0, |e| e.created_at));
    let after = store::apply(&tx, project, &work, &before, &request.action, now)?;
    let effect = history::append(
        &tx,
        project,
        &before,
        &after,
        &command,
        request.action.name(),
        now,
    )?;
    command.start(&tx, &work, now)?;
    command.record(&tx, &work, now, effect)?;
    // Before committing, exercise the same path as reopening the work.
    // Late faults in a session, operation or locator must also roll back.
    let (actual, mut live) = current(
        &tx,
        project,
        &request.work_id,
        request.document_id.as_deref(),
    )?;
    let entries = std::mem::take(&mut live.history);
    let latest = entries.first().ok_or(HISTORY)?;
    live.selected_id = latest.node_id.clone();
    if live != after
        || &entries[1..] != before.history.as_slice()
        || actual.title != work.title
        || actual.updated_at != work.updated_at
        || actual.chapters != work.chapters
    {
        return Err(HISTORY.into());
    }
    history::preview(&tx, project, &live, latest)?;
    live.history = entries;
    verify()?;
    tx.commit().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
    Ok(live)
}

#[cfg(test)]
pub(crate) fn test_dispatch(
    db: &Connection,
    project: &str,
    actor: &str,
    cmd: &str,
    args: &Value,
) -> Result<Value, String> {
    if cmd == "structure_edit" {
        let request = serde_json::from_value(args["request"].clone()).map_err(|_| INVALID)?;
        return edit(db, project, actor, &request, || Ok(())).map(|out| json!(out));
    }
    let tx = db.unchecked_transaction().map_err(sql)?;
    let (_, view) = current(
        &tx,
        project,
        args["workId"].as_str().ok_or(INVALID)?,
        args["documentId"].as_str(),
    )?;
    let result = match cmd {
        "structure_read" => view,
        "structure_history" => {
            let entry = view
                .history
                .iter()
                .find(|e| args["id"] == e.id)
                .ok_or(TARGET)?;
            history::preview(&tx, project, &view, entry)?
        }
        _ => return Err(INVALID.into()),
    };
    tx.commit().map_err(sql)?;
    Ok(json!(result))
}

/// Content-independent, validated D02 facts in a caller-owned read transaction.
pub(crate) fn diagnostic_view(
    db: &Connection,
    project: &str,
    document: &str,
    work: &str,
) -> Result<Value, String> {
    store::diagnostic_view(db, project, document, work)
}
