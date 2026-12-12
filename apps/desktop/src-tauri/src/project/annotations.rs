//! Development editor comments. The host authorizes the active project before
//! dispatch. Scope, author and source text come from that same native project.
mod anchor;
mod lineage;
mod storage;
#[cfg(all(test, windows))]
mod tests;

use super::Project;
use crate::{
    checkpoints, ids,
    manuscripts::{self, Work},
    save::{self, Command, Effect, sql_error},
};
use anchor::Anchor;
use rusqlite::{Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::json;

const CONFLICT: &str = "REVISION_CONFLICT";
const INVALID: &str = "批注记录不完整，已停止操作。请保留项目并检查备份。";
const DENIED: &str = "COMMAND_PERMISSION_DENIED";
const BAD: &str = "COMMAND_INVALID";
const DRAFT: &str = "这部作品有未处理的草稿，请先处理草稿再更改书签与批注。";
const CHANGED: &str = "这条标记已经变更，请刷新后再试。";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    Bookmark,
    AuthorNote,
    NarrativeIssue,
    LogicIssue,
    ContinuityIssue,
    RevisionRequest,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Status {
    Open,
    Resolved,
    Dismissed,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Target {
    chapter_id: String,
    start: usize,
    quote: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
enum Action {
    Create {
        kind: Kind,
        body: String,
        target: Target,
    },
    Edit {
        id: String,
        version: i64,
        body: String,
    },
    SetStatus {
        id: String,
        version: i64,
        status: Status,
    },
    Reattach {
        id: String,
        version: i64,
        target: Target,
    },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Change {
    work_id: String,
    document_id: String,
    expected_revision: i64,
    command_id: String,
    action: Action,
}

// Deliberately no "revision" field. History and structure undo use that key
// exclusively for commands that advance the authoritative document revision.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Receipt {
    id: String,
    version: i64,
}

#[derive(Clone, Debug, Serialize)]
struct Record {
    id: String,
    author: String,
    kind: Kind,
    status: Status,
    body: String,
    version: i64,
    created: i64,
    updated: i64,
    anchor: Anchor,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Annotation {
    id: String,
    version: i64,
    kind: Kind,
    status: Status,
    body: String,
    updated_at: i64,
    chapter_id: String,
    quote: String,
    start: Option<usize>,
    archived: bool,
    read_only: bool,
}

fn scope(db: &Connection, project: &str, work_id: &str, document: &str) -> Result<Work, String> {
    if !ids::valid_id(work_id) || !ids::valid_id(document) {
        return Err(BAD.into());
    }
    let work = manuscripts::get(db, project, document)?;
    if work.id != work_id {
        return Err(DENIED.into());
    }
    Ok(work)
}

impl Record {
    fn validate(&self) -> Result<(), String> {
        if !ids::valid_id(&self.id)
            || !ids::valid_id(&self.author)
            || !ids::valid_id(&self.anchor.chapter)
            || !ids::valid_id(&self.anchor.block)
            || !(1..=serde_jcs::MAX_SAFE_INTEGER as i64).contains(&self.version)
            || self.body.contains('\0')
            || self.body.encode_utf16().count() > 4096
            || (self.kind != Kind::Bookmark && self.body.trim().is_empty())
        {
            return Err(INVALID.into());
        }
        self.anchor.validate()
    }

    fn view(self, work: &Work, actor: &str) -> Result<Annotation, String> {
        self.validate()?;
        let a = self.anchor;
        let chapter = work
            .chapters
            .iter()
            .find(|item| item.id == a.chapter)
            .ok_or(INVALID)?;
        let start = (!chapter.archived && a.matches(chapter)).then_some(a.position.start);
        Ok(Annotation {
            id: self.id,
            version: self.version,
            kind: self.kind,
            status: self.status,
            body: self.body,
            updated_at: self.updated,
            chapter_id: a.chapter,
            quote: a.context.quote,
            start,
            archived: chapter.archived,
            read_only: self.author != actor,
        })
    }
}

impl Project {
    pub(crate) fn annotations(
        &self,
        work_id: &str,
        document: &str,
        expected: i64,
    ) -> Result<Vec<Annotation>, String> {
        self.verify()?;
        let tx = self.db.unchecked_transaction().map_err(sql_error)?;
        let work = scope(&tx, self.id(), work_id, document)?;
        if work.revision != expected {
            return Err(CONFLICT.into());
        }
        let list = storage::read(&tx, self.id(), document, None, None)?
            .into_iter()
            .map(|r| r.view(&work, &self.binding.actor))
            .collect::<Result<_, _>>()?;
        tx.commit().map_err(sql_error)?;
        self.verify()?;
        Ok(list)
    }

    pub(crate) fn annotate(&mut self, change: &Change) -> Result<Receipt, String> {
        self.verify()?;
        let actor = &self.binding.actor;
        let project = &self.binding.id;
        let command = Command::new(
            project,
            actor,
            &change.command_id,
            "annotation.change",
            json!(change),
        )?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_error)?;
        let work = scope(&tx, project, &change.work_id, &change.document_id)?;
        let reply = if let Some(value) = command.replay(&tx)? {
            let receipt: Receipt = serde_json::from_value(value).map_err(|_| INVALID)?;
            if !ids::valid_id(&receipt.id) || receipt.version < 1 {
                return Err(INVALID.into());
            }
            tx.commit().map_err(sql_error)?;
            receipt
        } else {
            if work.revision != change.expected_revision {
                return Err(CONFLICT.into());
            }
            if !checkpoints::pending(&tx, project, actor, &work)?.is_empty() {
                return Err(DRAFT.into());
            }
            let now = ids::now_ms().max(work.updated_at);
            let (previous, next) = apply(&tx, project, actor, &work, &change.action, now)?;
            next.validate().map_err(|_| BAD)?;
            storage::write(&tx, project, &work, &next, previous.is_none())?;
            let receipt = Receipt {
                id: next.id.clone(),
                version: next.version,
            };
            command.commit(tx,&work,next.updated, Effect {
                group:ids::new_id()?,result:json!(receipt),
                forward:json!({"document_id":work.document_id,"annotation":next}),
                inverse:json!({"document_id":work.document_id,"annotation_id":next.id,"annotation":previous}),
            })?;
            receipt
        };
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(reply)
    }
}

fn apply(
    db: &Connection,
    project: &str,
    actor: &str,
    work: &Work,
    action: &Action,
    now: i64,
) -> Result<(Option<Record>, Record), String> {
    let capture = |target: &Target| {
        let chapter = save::selected(work, Some(&target.chapter_id))?;
        Anchor::capture(chapter, target)
    };
    let (id, version) = match action {
        Action::Create { kind, body, target } => {
            let row = Record {
                id: ids::new_id()?,
                author: actor.to_owned(),
                kind: *kind,
                status: Status::Open,
                body: body.clone(),
                version: 1,
                created: now,
                updated: now,
                anchor: capture(target)?,
            };
            return Ok((None, row));
        }
        Action::Edit { id, version, .. }
        | Action::SetStatus { id, version, .. }
        | Action::Reattach { id, version, .. } => (id, *version),
    };
    let old = storage::read(db, project, &work.document_id, Some(id), None)?
        .pop()
        .ok_or("TARGET_NOT_FOUND")?;
    old.validate()?;
    if old.author != actor {
        return Err(DENIED.into());
    }
    if version != old.version || version >= serde_jcs::MAX_SAFE_INTEGER as i64 {
        return Err(CHANGED.into());
    }
    let mut row = old.clone();
    match action {
        Action::SetStatus { status, .. } if *status != old.status => row.status = *status,
        Action::Edit { body, .. } if old.status == Status::Open && *body != old.body => {
            row.body = body.clone()
        }
        Action::Reattach { target, .. } if old.status == Status::Open => {
            row.anchor = capture(target)?
        }
        _ => return Err(BAD.into()),
    }
    row.version += 1;
    row.updated = now.max(old.updated);
    Ok((Some(old), row))
}

/// Called once inside save::Command::finish for document revision changes.
/// The input Work may describe the pre- or post-edit state. Never relocate by
/// title, a nearby offset, or a different chapter with coincidentally equal text.
pub(crate) fn reconcile(
    tx: &rusqlite::Transaction<'_>,
    project: &str,
    scope_work: &Work,
    group: &str,
    now: i64,
) -> Result<(), String> {
    // Development 004 has no annotation tables. Only legacy projects may skip this hook.
    let legacy: bool = tx
        .query_row(
            "SELECT (SELECT user_version FROM pragma_user_version)=4 AND NOT EXISTS(
          SELECT 1 FROM sqlite_schema WHERE name IN ('comments','content_anchors'))",
            [],
            |r| r.get(0),
        )
        .map_err(sql_error)?;
    if legacy {
        return Ok(());
    }
    let changed = storage::read(tx, project, &scope_work.document_id, None, Some(group))?;
    if changed.is_empty() {
        return Ok(());
    }
    let work = scope(tx, project, &scope_work.id, &scope_work.document_id)?;
    for mut record in changed {
        record.validate()?;
        let a = &record.anchor;
        let chapter = work
            .chapters
            .iter()
            .find(|c| c.id == a.chapter)
            .ok_or(INVALID)?;
        let relocated = if a.block == chapter.block_id && !chapter.archived {
            let before = scope_work.chapters.iter().find(|c| {
                c.id == a.chapter && c.block_id == a.block && c.block_revision == a.block_revision
            });
            a.relocate(chapter, before)
        } else {
            lineage::follow(tx, &work, a, group)?
        };
        if let Some(new) = relocated {
            record.anchor = new;
        } else {
            record.anchor.orphaned = true;
        }
        record.version += 1;
        record.updated = record.updated.max(now);
        record.validate()?;
        storage::write(tx, project, &work, &record, false)?;
    }
    Ok(())
}
