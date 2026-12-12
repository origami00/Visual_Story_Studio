//! One-step structural undo/redo is an append-only compensating command.
//! Native project authentication remains the caller's responsibility. All
//! database scope, receipt, placement and revision checks are repeated here.
mod history;
pub(crate) mod seal;
pub(crate) mod state;
mod transition;

use crate::{
    chapters::{ChapterResult, placement_state},
    ids,
    manuscripts::{self, Work},
    save::{Command, Effect, require_one as one, sql_error as sql},
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::Serialize;
use serde_json::json;

const CONFLICT: &str = "REVISION_CONFLICT";
const INVALID: &str = "COMMAND_INVALID";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Candidate {
    pub operation_id: String,
    pub redo: bool,
    pub name: String,
    pub chapter_id: String,
}

pub(crate) fn candidate(
    db: &Connection,
    project: &str,
    work: &Work,
) -> Result<Option<Candidate>, String> {
    let current = manuscripts::get(db, project, &work.document_id)?;
    if current.id != work.id || placement_state(&current) != placement_state(work) {
        return Err(CONFLICT.into());
    }
    if current.revision >= serde_jcs::MAX_SAFE_INTEGER as i64 {
        return Ok(None);
    }
    let Some(chain) = history::latest(db, project, &current)? else {
        return Ok(None);
    };
    Ok(Some(chain.candidate()))
}

pub(crate) fn apply(
    db: &mut Connection,
    project: &str,
    actor: &str,
    document: &str,
    expected: i64,
    operation_id: &str,
    command: &str,
) -> Result<ChapterResult, String> {
    if !ids::valid_id(document)
        || !ids::valid_id(operation_id)
        || !(1..serde_jcs::MAX_SAFE_INTEGER as i64).contains(&expected)
    {
        return Err(INVALID.into());
    }
    // Validate actor/project/command before any receipt read, as other commands do.
    Command::new(project, actor, command, "chapter.undo", json!({}))?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql)?;
    let before = manuscripts::get(&tx, project, document)?;
    // A known command fixes its kind before looking up a possibly changed
    // target. Otherwise a reused key could bypass the digest conflict by
    // naming a nonexistent operation.
    let kind = match history::command_kind(&tx, project, command)? {
        Some(kind) => kind,
        None => {
            let targeted = history::load(&tx, project, document, operation_id)?;
            if targeted.kind == "chapter.undo" {
                "chapter.redo"
            } else {
                "chapter.undo"
            }
        }
    };
    let cmd = Command::new(
        project,
        actor,
        command,
        kind,
        json!({"document_id":document,"expected_revision":expected,
               "operation_id":operation_id}),
    )?;
    if let Some(reply) = cmd.replay(&tx)? {
        let selected = reply["selected_id"].as_str().ok_or(CONFLICT)?;
        if reply["document_id"].as_str() != Some(document)
            || reply["revision"].as_i64() != Some(expected + 1)
            || !ids::valid_id(selected)
            || before.revision != expected + 1
            || !before
                .chapters
                .iter()
                .any(|c| c.id == selected && !c.archived)
        {
            return Err(CONFLICT.into());
        }
        let chain = history::latest(&tx, project, &before)?.ok_or(CONFLICT)?;
        if chain.latest.command != command
            || chain.latest.kind != kind
            || chain.latest.action["operation_id"].as_str() != Some(operation_id)
            || chain.latest.selected != selected
        {
            return Err(CONFLICT.into());
        }
        let selected_id = selected.to_owned();
        tx.commit().map_err(sql)?;
        return Ok(ChapterResult {
            work: before,
            selected_id,
        });
    }
    if before.revision != expected {
        return Err(CONFLICT.into());
    }
    let chain = history::latest(&tx, project, &before)?.ok_or(CONFLICT)?;
    if chain.latest.id != operation_id {
        return Err(CONFLICT.into());
    }
    let undo = kind == "chapter.undo";
    let group = ids::new_id()?;
    let now = before
        .chapters
        .iter()
        .fold(ids::now_ms().max(before.updated_at), |time, chapter| {
            time.max(chapter.updated_at)
        });
    let selected_id = transition::write(&tx, &before, &chain.root, undo, &group, now)?;
    one(tx.execute(
        "UPDATE documents SET revision=revision+1,updated_at=?1
         WHERE id=?2 AND work_id=?3 AND revision=?4 AND deleted_at IS NULL",
        params![now, document, before.id, expected],
    ))?;
    one(tx.execute(
        "UPDATE works SET updated_at=max(updated_at,?1)
         WHERE id=?2 AND project_id=?3 AND deleted_at IS NULL",
        params![now, before.id, project],
    ))?;
    let after = manuscripts::get(&tx, project, document)?;
    if after.id != before.id || after.revision != expected + 1 {
        return Err(CONFLICT.into());
    }
    let mut forward = placement_state(&after);
    forward["chapter_id"] = json!(chain.root.chapter);
    forward["action"] = json!({
        "kind": if undo { "undo" } else { "redo" },
        "operation_id": operation_id,
    });
    transition::verify_compensation(
        &tx,
        &chain.root,
        &state::State::from_work(&before)?,
        &state::State::from_work(&after)?,
        undo,
        &group,
        &selected_id,
    )?;
    cmd.commit(
        tx,
        &after,
        now,
        Effect {
            group,
            forward,
            inverse: placement_state(&before),
            result: json!({"document_id":document,"revision":expected+1,"selected_id":selected_id}),
        },
    )?;
    Ok(ChapterResult {
        work: after,
        selected_id,
    })
}
