//! Independent authored atlas overlays, pinned to a map's existing image frame.
mod changes;
mod contour;
mod generator;
mod read;
#[cfg(test)]
mod tests;
mod types;
#[cfg(test)]
mod upgrade_tests;
pub(crate) use types::{Data, Generation, GenerationRequest, Request, Response};

use crate::{
    ids,
    save::{Command, Effect, sql_error},
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde_json::json;
use types::{Edit, Receipt};

const INVALID: &str = "COMMAND_INVALID";
const MISSING: &str = "TARGET_NOT_FOUND";
const CONFLICT: &str = "REVISION_CONFLICT";
const BAD: &str = "HISTORY_INVALID";
const FAILED: &str = "MIGRATION_SQL_FAILED";
const PROJECT_ENV: &str = "development";

fn checked(valid: bool) -> Result<(), String> {
    valid.then_some(()).ok_or_else(|| INVALID.into())
}
fn name(text: &str) -> bool {
    !text.trim().is_empty() && text.chars().count() <= 200 && !text.chars().any(char::is_control)
}
pub(crate) fn load(db: &Connection, project: &str) -> Result<Data, String> {
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let data = read::load(&tx, project)?;
    tx.commit().map_err(sql_error)?;
    Ok(data)
}
pub(crate) fn preview(
    db: &Connection,
    project: &str,
    request: GenerationRequest,
) -> Result<Generation, String> {
    if request.project_id != project {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let data = read::load(&tx, project)?;
    if data.snapshot != request.snapshot {
        return Err(CONFLICT.into());
    }
    data.atlas(&request.atlas_id)?;
    let preview = generator::generate(
        &request.atlas_id,
        &data.snapshot,
        &request.recipe,
        &data.features,
    )?;
    tx.commit().map_err(sql_error)?;
    Ok(preview)
}
pub(crate) fn commit<Pin>(
    db: &mut Connection,
    project: &str,
    actor: &str,
    document_id: &str,
    request: Request,
    pin_image: impl FnOnce(&Connection, &str, &str) -> Result<Pin, String>,
) -> Result<Response, String> {
    if request.project_id != project
        || !ids::valid_id(document_id)
        || !ids::valid_id(&request.work_id)
    {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    checked(
        request.snapshot.len() == 64
            && request
                .snapshot
                .bytes()
                .all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f')),
    )?;
    let kind = match &request.edit {
        Edit::CreateAtlas { .. } => "atlas.create",
        Edit::SaveFeature { .. } => "atlas.save_feature",
        Edit::ArchiveFeature { .. } => "atlas.archive_feature",
        Edit::RestoreVersion { .. } => "atlas.restore_version",
        Edit::ConfirmGeneration { .. } => "atlas.confirm_generation",
    };
    let command = Command::new(
        project,
        actor,
        &request.command_id,
        kind,
        json!({
            "documentId":document_id,"workId":request.work_id,"snapshot":request.snapshot,"edit":request.edit
        }),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let (target, id) = match &request.edit {
        Edit::CreateAtlas { .. } => ("map_atlas", None),
        Edit::SaveFeature { feature_id, .. } => ("atlas_feature", feature_id.as_deref()),
        Edit::ArchiveFeature { feature_id, .. } | Edit::RestoreVersion { feature_id, .. } => {
            ("atlas_feature", Some(feature_id.as_str()))
        }
        Edit::ConfirmGeneration { .. } => ("atlas_generation", None),
    };
    if let Some(value) = command.replay_scoped(&tx, document_id, target, id)? {
        let receipt: Receipt = serde_json::from_value(value).map_err(|_| BAD)?;
        if receipt.project_id != project
            || receipt.command_id != request.command_id
            || receipt.previous_snapshot != request.snapshot
            || !ids::valid_id(&receipt.record_id)
        {
            return Err(BAD.into());
        }
        let data = read::load(&tx, project)?;
        tx.commit().map_err(sql_error)?;
        return Ok(Response { receipt, data });
    }
    let work_matches: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id
         WHERE d.id=?1 AND w.id=?2 AND w.project_id=?3 AND d.deleted_at IS NULL AND d.status<>'archived' AND w.deleted_at IS NULL AND w.archived_at IS NULL)",
            params![document_id, request.work_id, project],
            |row| row.get(0),
        )
        .map_err(sql_error)?;
    if !work_matches {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    let before = read::load(&tx, project)?;
    if before.snapshot != request.snapshot {
        return Err(CONFLICT.into());
    }
    let now = ids::now_ms();
    let frame = match &request.edit {
        Edit::CreateAtlas { map_id, .. } => {
            let map = before
                .maps
                .iter()
                .find(|m| m.id == *map_id)
                .ok_or(MISSING)?;
            Some((map.asset_id.as_str(), map.asset_version_id.as_str()))
        }
        _ => None,
    };
    let held = frame.map(|(a, v)| pin_image(&tx, a, v)).transpose()?;
    let change = changes::apply(
        &before,
        &tx,
        &request.edit,
        command.transaction(),
        now,
        frame,
    )?;
    let data = read::load(&tx, project)?;
    let receipt = Receipt {
        project_id: project.into(),
        command_id: request.command_id.clone(),
        previous_snapshot: before.snapshot,
        snapshot: data.snapshot.clone(),
        record_id: change.id,
    };
    command.commit_scoped(tx,document_id,change.target,&receipt.record_id,now,Effect{
        result:json!(receipt),forward:json!({"edit":request.edit,"previousSnapshot":receipt.previous_snapshot,"snapshot":receipt.snapshot}),
        inverse:change.prior,group:ids::new_id()?,
    })?;
    drop(held);
    Ok(Response { receipt, data })
}
