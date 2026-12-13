//! Chapter edits reuse schema 004. The stable chapter ID is the DocumentItem ID.
//! An old unsectioned manuscript is promoted only in the first structural write.
pub(crate) use crate::save::{require_one as one, sql_error as sql};
use crate::{
    chapter_cut, chapter_store, ids,
    manuscripts::{self, Work},
    save::{Command, Effect},
};
use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum ChapterAction {
    Create { title: String },
    Rename { title: String },
    Move { index: usize },
    Archive,
    Restore,
    Split { title: String, offset: usize },
    Merge,
}

impl ChapterAction {
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::Create { .. } => "chapter.create",
            Self::Rename { .. } => "chapter.rename",
            Self::Move { .. } => "chapter.move",
            Self::Archive => "chapter.archive",
            Self::Restore => "chapter.restore",
            Self::Split { .. } => "chapter.split",
            Self::Merge => "chapter.merge",
        }
    }
    fn validate(&self) -> Result<(), String> {
        match self {
            Self::Create { title } | Self::Rename { title } | Self::Split { title, .. } => {
                ids::title(title)
                    .map_err(|_| "章节名称须为 1 至 100 个字符，且不能包含控制字符。")?;
            }
            _ => (),
        }
        Ok(())
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterResult {
    pub work: Work,
    pub selected_id: String,
}

pub(crate) struct Request<'a> {
    pub document: &'a str,
    pub expected: i64,
    pub id: &'a str,
    pub action: &'a ChapterAction,
    pub command: &'a str,
}

impl Request<'_> {
    fn validate(&self) -> Result<(), String> {
        if !ids::valid_id(self.document)
            || !ids::valid_id(self.id)
            || !(1..serde_jcs::MAX_SAFE_INTEGER as i64).contains(&self.expected)
        {
            return Err("COMMAND_INVALID".into());
        }
        self.action.validate()
    }
}

// Structural history names exact placements, retained blocks and their revisions.
// Text has its own reversible edit stream. Do not copy a novel into each rename.
pub(crate) fn placement_state(work: &Work) -> Value {
    let sections:Vec<_>=work.chapters.iter().enumerate().map(|(order,c)|json!({
        "item_id":c.id,"section_id":c.section_id,"block_id":c.block_id,
        "block_revision":c.block_revision,"sort_order":order,"title":c.title,"archived":c.archived,
    })).collect();
    json!({"document_id":work.document_id,"revision":work.revision,"chapters":sections})
}

pub(crate) fn edit(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: Request<'_>,
) -> Result<ChapterResult, String> {
    request.validate()?;
    let cmd = Command::new(
        project,
        actor,
        request.command,
        request.action.kind(),
        json!({
            "document_id":request.document,"expected_revision":request.expected,
            "chapter_id":request.id,"action":request.action,
        }),
    )?;
    edit_guarded(db, project, request, cmd, None, |_, _| Ok(()))
}

pub(crate) fn edit_guarded(
    db: &mut Connection,
    project: &str,
    request: Request<'_>,
    cmd: Command<'_>,
    cli_trace: Option<Value>,
    guard: impl FnOnce(&Transaction<'_>, &Work) -> Result<(), String>,
) -> Result<ChapterResult, String> {
    request.validate()?;
    let Request {
        document,
        expected,
        id,
        action,
        ..
    } = request;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql)?;
    let before = manuscripts::get(&tx, project, document)?;
    if let Some(reply) = cmd.replay(&tx)? {
        let selected_id = reply["selected_id"]
            .as_str()
            .ok_or("MIGRATION_SQL_FAILED")?
            .to_owned();
        if reply["document_id"].as_str() != Some(document)
            || reply["revision"].as_i64() != Some(expected + 1)
            || !ids::valid_id(&selected_id)
        {
            return Err("MIGRATION_SQL_FAILED".into());
        }
        // A delayed retry must neither recreate a removed item nor resurrect a
        // previously selected chapter after the work has moved on.
        if before.revision != expected + 1
            || !before
                .chapters
                .iter()
                .any(|c| c.id == selected_id && !c.archived)
        {
            return Err("REVISION_CONFLICT".into());
        }
        tx.commit().map_err(sql)?;
        return Ok(ChapterResult {
            work: before,
            selected_id,
        });
    }
    if before.revision != expected {
        return Err("REVISION_CONFLICT".into());
    }
    if !before.chapters.iter().any(|c| c.id == id) {
        return Err("TARGET_NOT_FOUND".into());
    }
    guard(&tx, &before)?;
    let now = ids::now_ms().max(before.updated_at);
    let inverse = placement_state(&before);
    let group = ids::new_id()?;
    let work = if before.chapters[0].section_id.is_none() {
        chapter_store::materialize(&tx, &before, now)?;
        manuscripts::get(&tx, project, document)?
    } else {
        before
    };
    let selected_id = match action {
        ChapterAction::Split { .. } | ChapterAction::Merge => {
            chapter_cut::apply(&tx, &work, id, action, now, &group)?
        }
        _ => chapter_store::apply(&tx, &work, id, action, now)?,
    };
    one(tx.execute(
        "UPDATE documents SET revision=revision+1,updated_at=?1
        WHERE id=?2 AND work_id=?3 AND revision=?4 AND deleted_at IS NULL",
        params![now, document, work.id, expected],
    ))?;
    one(tx.execute(
        "UPDATE works SET updated_at=max(updated_at,?1)
        WHERE id=?2 AND project_id=?3 AND deleted_at IS NULL",
        params![now, work.id, project],
    ))?;
    let after = manuscripts::get(&tx, project, document)?;
    if after.id != work.id
        || after.revision != expected + 1
        || !after
            .chapters
            .iter()
            .any(|c| c.id == selected_id && !c.archived)
    {
        return Err("REVISION_CONFLICT".into());
    }
    let mut forward = placement_state(&after);
    forward["action"] = json!(action);
    forward["chapter_id"] = json!(id);
    let mut result =
        json!({"document_id":document,"revision":after.revision,"selected_id":selected_id});
    if let Some(trace) = cli_trace {
        forward["cli"] = trace.clone();
        result["cli"] = trace;
    }
    cmd.commit(
        tx,
        &after,
        now,
        Effect {
            group,
            forward,
            inverse,
            result,
        },
    )?;
    Ok(ChapterResult {
        work: after,
        selected_id,
    })
}
