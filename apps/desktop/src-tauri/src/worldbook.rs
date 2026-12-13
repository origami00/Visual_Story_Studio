//! Development world and lore transactions. Proposal and canonical rows have separate lifecycles.
mod changes;
mod read;
mod rules;
pub(crate) mod trace;
#[cfg(test)]
pub(crate) mod tests;
mod types;

pub(crate) use types::{CommitResult, Data, Request};

use crate::{
    ids,
    save::{Command, Effect, sql_error},
};
use rusqlite::{Connection, TransactionBehavior};
use serde_json::json;
use types::{Edit, Receipt};

const ENVIRONMENT: &str = "development";
const INVALID: &str = "COMMAND_INVALID";
const CONFLICT: &str = "REVISION_CONFLICT";
const MISSING: &str = "TARGET_NOT_FOUND";
const SQL_FAILED: &str = "MIGRATION_SQL_FAILED";
const BAD_HISTORY: &str = "HISTORY_INVALID";

pub(crate) fn load(db: &Connection, project: &str) -> Result<Data, String> {
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let result = read::projection(&tx, project)?;
    tx.commit().map_err(sql_error)?;
    Ok(result)
}

pub(crate) fn commit(
    db: &mut Connection,
    project: &str,
    actor: &str,
    document_id: &str,
    request: Request,
) -> Result<CommitResult, String> {
    if request.project_id != project || !ids::valid_id(document_id) {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    if request.snapshot.len() != 64
        || !request
            .snapshot
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(INVALID.into());
    }
    let kind = match &request.edit {
        Edit::SaveWorld { .. } => "worldbook.save_world",
        Edit::SaveRule { .. } => "worldbook.save_rule",
        Edit::Propose { .. } => "worldbook.propose",
        Edit::RequestReview(_) => "worldbook.request_review",
        Edit::Confirm(_) => "worldbook.confirm",
        Edit::Reject(_) => "worldbook.reject",
        Edit::Relate { .. } => "worldbook.relate",
        Edit::Use { .. } => "worldbook.use",
    };
    let command = Command::new(
        project,
        actor,
        &request.command_id,
        kind,
        json!({
            "documentId": document_id,
            "snapshot": request.snapshot,
            "edit": request.edit,
        }),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let target = match &request.edit {
        Edit::SaveWorld { .. } => "world",
        Edit::SaveRule { .. } => "setting_rule",
        Edit::Propose { .. } | Edit::RequestReview(_) | Edit::Reject(_) => "lore_proposal",
        Edit::Confirm(_) => "lore_entity",
        Edit::Relate { .. } => "lore_relation",
        Edit::Use { .. } => "lore_usage_link",
    };
    if let Some(data) = command.replay_scoped(&tx, document_id, target, None)? {
        let receipt: Receipt = serde_json::from_value(data).map_err(|_| BAD_HISTORY)?;
        if receipt.project_id != project
            || receipt.command_id != request.command_id
            || receipt.previous_snapshot != request.snapshot
            || !ids::valid_id(&receipt.record_id)
        {
            return Err(BAD_HISTORY.into());
        }
        let data = read::projection(&tx, project)?;
        tx.commit().map_err(sql_error)?;
        return Ok(CommitResult { receipt, data });
    }
    let before = read::projection(&tx, project)?;
    if before.snapshot != request.snapshot {
        return Err(CONFLICT.into());
    }
    let now = ids::now_ms();
    let change = before.apply(&tx, &request.edit, command.transaction(), now)?;
    let data = read::projection(&tx, project)?;
    let receipt = Receipt {
        project_id: project.into(),
        command_id: request.command_id.clone(),
        previous_snapshot: before.snapshot,
        snapshot: data.snapshot.clone(),
        record_id: change.id,
    };
    command.commit_scoped(tx, document_id, change.target, &receipt.record_id, now, Effect {
        result: json!(receipt),
        forward: json!({ "edit": request.edit, "snapshot": receipt.snapshot, "previousSnapshot": receipt.previous_snapshot }),
        inverse: change.previous,
        group: ids::new_id()?,
    })?;
    Ok(CommitResult { receipt, data })
}
