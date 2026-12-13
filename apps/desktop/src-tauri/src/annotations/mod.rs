//! Frozen Comment + ContentAnchor. Typed Document targets stay separate from
//! revision_subjects. Native commands own identity, scope, CAS and transactions.
mod anchor;
mod store;
#[cfg(test)]
mod tests;

use crate::{
    ids,
    manuscripts::{self, Work},
    save::{self, Command, Effect, sql_error},
};
use anchor::Anchor;
pub(crate) use anchor::{Adjustment, Mapping, on_record, record_adjustments};
use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use store::Stored;

pub(crate) const SCRIPT: &str =
    include_str!("../../../../../crates/migration-runner/database/migrations/013_annotations.sql");
const INVALID: &str = "HISTORY_INVALID";
const CONFLICT: &str = "REVISION_CONFLICT";
const LIMIT: usize = 10_000;
fn hash(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

// No opportunistic DDL. A partially present or unregistered schema fails closed.
fn ready(db: &Connection) -> Result<bool, String> {
    let tables:i64=db.query_row("SELECT count(*) FROM sqlite_schema WHERE type='table' AND name IN ('comments','content_anchors')",[],|r|r.get(0)).map_err(sql_error)?;
    let registered:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=13 AND migration_name='annotations' AND checksum=?1 AND execution_state='applied')",[hash(SCRIPT)],|r|r.get(0)).map_err(sql_error)?;
    if tables == 0 && !registered {
        return Ok(false);
    }
    if tables != 2 || !registered {
        return Err(INVALID.into());
    }
    Ok(true)
}
fn require_schema(db: &Connection) -> Result<(), String> {
    if ready(db)? {
        Ok(())
    } else {
        Err("此项目尚未升级书签与批注存储，请通过项目升级后重试。".into())
    }
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Scope {
    pub work_id: String,
    pub document_id: String,
    pub expected_revision: i64,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Selection {
    pub chapter_id: String,
    pub start: usize,
    pub quote: String,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Action {
    Create {
        kind: String,
        body: String,
        target: Selection,
    },
    Edit {
        id: String,
        version: i64,
        body: String,
    },
    SetStatus {
        id: String,
        version: i64,
        status: String,
    },
    Reattach {
        id: String,
        version: i64,
        target: Selection,
    },
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ChangeRequest {
    pub work_id: String,
    pub document_id: String,
    pub expected_revision: i64,
    pub action: Action,
    pub command_id: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Version {
    pub id: String,
    pub version: i64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Annotation {
    id: String,
    version: i64,
    kind: String,
    status: String,
    body: String,
    updated_at: i64,
    chapter_id: String,
    quote: String,
    start: Option<usize>,
    archived: bool,
    read_only: bool,
}
fn scope(work: &Work, wanted: &Scope, current: bool) -> Result<(), String> {
    if !ids::valid_id(&wanted.work_id)
        || !ids::valid_id(&wanted.document_id)
        || !(1..=serde_jcs::MAX_SAFE_INTEGER as i64).contains(&wanted.expected_revision)
        || work.id != wanted.work_id
        || work.document_id != wanted.document_id
        || current && work.revision != wanted.expected_revision
    {
        return Err(CONFLICT.into());
    }
    Ok(())
}
fn kind(value: &str) -> bool {
    matches!(
        value,
        "bookmark"
            | "author_note"
            | "narrative_issue"
            | "logic_issue"
            | "continuity_issue"
            | "revision_request"
    )
}
fn status(value: &str) -> bool {
    matches!(value, "open" | "resolved" | "dismissed")
}
fn body(kind: &str, value: &str) -> Result<(), String> {
    if value.encode_utf16().count() > 4096
        || kind != "bookmark" && crate::writing_activity::characters(value) == 0
    {
        return Err("请填写 4096 个 UTF-16 单元以内的批注。".into());
    }
    Ok(())
}

pub(crate) fn list(
    db: &Connection,
    project: &str,
    actor: &str,
    wanted: &Scope,
) -> Result<Vec<Annotation>, String> {
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    require_schema(&tx)?;
    let work = manuscripts::get(&tx, project, &wanted.document_id)?;
    scope(&work, wanted, true)?;
    let records = store::load(&tx, project, &work.document_id)?;
    let rows = records
        .iter()
        .map(|r| r.present(&work, actor))
        .collect::<Result<Vec<_>, _>>()?;
    tx.commit().map_err(sql_error)?;
    Ok(rows)
}
pub(crate) fn change(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: ChangeRequest,
) -> Result<Version, String> {
    let wanted = Scope {
        work_id: request.work_id,
        document_id: request.document_id,
        expected_revision: request.expected_revision,
    };
    let name = match &request.action {
        Action::Create { .. } => "comment.create",
        Action::Edit { .. } => "comment.edit",
        Action::SetStatus { .. } => "comment.status",
        Action::Reattach { .. } => "comment.reattach",
    };
    let command = Command::new(
        project,
        actor,
        &request.command_id,
        name,
        json!({"scope":wanted,"action":request.action}),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    require_schema(&tx)?;
    let work = manuscripts::get(&tx, project, &wanted.document_id)?;
    scope(&work, &wanted, false)?;
    let records = store::load(&tx, project, &wanted.document_id)?;
    if let Some(reply) = command.replay_scoped(&tx, &wanted.document_id, "comment", None)? {
        let result: Version = serde_json::from_value(reply).map_err(|_| INVALID)?;
        let row = records
            .iter()
            .find(|r| r.id == result.id && r.version >= result.version && r.author == actor)
            .ok_or(INVALID)?;
        row.present(&work, actor)?;
        tx.commit().map_err(sql_error)?;
        return Ok(result);
    }
    scope(&work, &wanted, true)?;
    // Fail before mutation if any existing anchor has lost its integrity.
    for row in &records {
        row.present(&work, actor)?;
    }
    let now = ids::now_ms().max(work.updated_at);
    let (before, mut after) = match request.action {
        Action::Create {
            kind: category,
            body: text,
            target,
        } => {
            if !kind(&category) || records.len() >= LIMIT {
                return Err("批注类别无效或标记数量已达上限。".into());
            }
            body(&category, &text)?;
            let anchor = Anchor::capture(&work, &target)?;
            (
                None,
                Stored {
                    id: ids::new_id()?,
                    version: 1,
                    kind: category,
                    status: "open".into(),
                    body: text,
                    author: actor.into(),
                    created_at: now,
                    updated_at: now,
                    anchor_id: ids::new_id()?,
                    anchor_revision: 1,
                    chapter_id: target.chapter_id.clone(),
                    block_id: save::selected(&work, Some(&target.chapter_id))?
                        .block_id
                        .clone(),
                    anchor_status: "attached".into(),
                    anchor,
                },
            )
        }
        action => {
            let (id, version) = match &action {
                Action::Edit { id, version, .. }
                | Action::SetStatus { id, version, .. }
                | Action::Reattach { id, version, .. } => (id, version),
                _ => unreachable!(),
            };
            let old = records
                .iter()
                .find(|r| r.id == *id)
                .ok_or("找不到当前批注。")?;
            if old.author != actor {
                return Err("COMMAND_PERMISSION_DENIED".into());
            }
            if old.version != *version
                || old.version >= serde_jcs::MAX_SAFE_INTEGER as i64
                || old.anchor_revision >= serde_jcs::MAX_SAFE_INTEGER as i64
            {
                return Err(CONFLICT.into());
            }
            let view = old.present(&work, actor)?;
            if view.read_only {
                return Err("请先恢复章节，再修改其书签或批注。".into());
            }
            let mut next = old.clone();
            next.version += 1;
            next.updated_at = now.max(old.updated_at);
            match action {
                Action::Edit { body: text, .. } => {
                    body(&next.kind, &text)?;
                    next.body = text;
                }
                Action::SetStatus { status: value, .. } => {
                    if !status(&value) {
                        return Err("COMMAND_INVALID".into());
                    }
                    next.status = value;
                }
                Action::Reattach { target, .. } => {
                    next.anchor = Anchor::capture(&work, &target)?;
                    next.block_id = save::selected(&work, Some(&target.chapter_id))?
                        .block_id
                        .clone();
                    next.chapter_id = target.chapter_id;
                    next.anchor_status = "attached".into();
                    next.anchor_revision += 1;
                }
                _ => unreachable!(),
            }
            (Some(old.clone()), next)
        }
    };
    after.updated_at = after.updated_at.max(after.created_at);
    store::put(&tx, project, &work.document_id, before.as_ref(), &after)?;
    let result = Version {
        id: after.id.clone(),
        version: after.version,
    };
    command.commit_scoped(
        tx,
        &work.document_id,
        "comment",
        &after.id,
        after.updated_at,
        Effect {
            group: ids::new_id()?,
            forward: json!(after),
            inverse: json!(before),
            result: json!(result),
        },
    )?;
    Ok(result)
}

/// Validate the exact archived operation envelope without attaching an old
/// anchor to today's text, or claiming a full annotation snapshot exists.
pub(crate) fn validate_archive_operation(
    kind: &str,
    target: &str,
    forward: &str,
    inverse: &str,
) -> Result<(), String> {
    if ![
        "comment.create",
        "comment.edit",
        "comment.status",
        "comment.reattach",
        "comment.anchor_adjust",
    ]
    .contains(&kind)
    {
        return Err("HISTORY_PACK_UNSUPPORTED".into());
    }
    let after: Stored = serde_json::from_str(forward).map_err(|_| INVALID)?;
    let before: Option<Stored> = serde_json::from_str(inverse).map_err(|_| INVALID)?;
    after.validate_archive()?;
    if after.id != target {
        return Err(INVALID.into());
    }
    if let Some(old) = before {
        old.validate_archive()?;
        if old.id != after.id
            || old.author != after.author
            || old.kind != after.kind
            || old.created_at != after.created_at
            || after.updated_at < old.updated_at
        {
            return Err(INVALID.into());
        }
        if kind == "comment.anchor_adjust" {
            if after.version != old.version + 1
                || after.anchor_id != old.anchor_id
                || after.anchor_revision != old.anchor_revision + 1
                || after.body != old.body
                || after.status != old.status
            {
                return Err(INVALID.into());
            }
        } else if kind == "comment.create" || after.version != old.version + 1 {
            return Err(INVALID.into());
        }
    } else if kind != "comment.create" || after.version != 1 {
        return Err(INVALID.into());
    }
    Ok(())
}
