//! Restore exact original bytes to an already registered version.
use super::*;

pub(super) const SOURCE_MISMATCH: &str = "ASSET_RESTORE_SOURCE_MISMATCH";
pub(super) const TARGET_OCCUPIED: &str = "ASSET_RESTORE_TARGET_OCCUPIED";
const NOT_MISSING: &str = "ASSET_RESTORE_NOT_MISSING";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub(crate) project_id: String,
    document_id: String,
    expected_revision: i64,
    command_id: String,
    pub(crate) token: String,
    asset_id: String,
    version_id: String,
}

#[cfg(windows)]
pub(crate) fn selected(
    db: &mut Connection,
    root: &crate::folder::FolderGuard,
    actor: &str,
    request: &Request,
    source: &Selected,
) -> Result<Graph, String> {
    let mut pin = None;
    restore(db, actor, request, |physical| {
        pin = Some(source.restore_to(root, physical)?);
        Ok(())
    })
}

pub(super) fn restore(
    db: &mut Connection,
    actor: &str,
    request: &Request,
    restore_file: impl FnOnce(&Physical) -> Result<(), String>,
) -> Result<Graph, String> {
    let Request {
        project_id,
        document_id,
        expected_revision,
        command_id,
        asset_id,
        version_id,
        ..
    } = request;
    validate_request(document_id, *expected_revision)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(save::sql_error)?;
    storage::check_document(&tx, project_id, document_id)?;
    let (_, physical) = storage::resolve(&tx, project_id, asset_id, Some(version_id))?;
    let command = Command::new(
        project_id,
        actor,
        command_id,
        "asset.restore_file",
        json!({
            "document_id":document_id,"expected_revision":expected_revision,
            "asset_id":asset_id,"version_id":version_id,"sha256":physical.sha256,
            "size":physical.size
        }),
    )?;
    if let Some(receipt) =
        command.replay_scoped(&tx, document_id, "asset_version", Some(version_id))?
    {
        require(
            receipt["revision"].as_i64() == Some(expected_revision + 1)
                && receipt["asset_id"].as_str() == Some(asset_id)
                && receipt["version_id"].as_str() == Some(version_id),
            "HISTORY_INVALID",
        )?;
        let graph = select(storage::graph(&tx, project_id)?, asset_id, version_id);
        tx.commit().map_err(save::sql_error)?;
        return Ok(graph);
    }
    check_revision(&tx, project_id, *expected_revision)?;
    require(
        storage::availability(&tx, project_id, &physical)? == "missing",
        NOT_MISSING,
    )?;
    // The native file stays pinned through commit. If the SQLite write fails
    // after publishing, retry verifies the already published bytes in place.
    let group = ids::new_id()?;
    restore_file(&physical)?;
    let now = ids::now_ms();
    storage::set_availability(&tx, project_id, &physical, "available", now)?;
    increment(&tx, project_id, *expected_revision)?;
    let graph = select(storage::graph(&tx, project_id)?, asset_id, version_id);
    command.commit_scoped(
        tx,
        document_id,
        "asset_version",
        version_id,
        now,
        Effect {
            group,
            result: json!({"asset_id":asset_id,"version_id":version_id,"revision":graph.revision}),
            forward: json!({"asset_id":asset_id,"version_id":version_id,"availability":"available"}),
            inverse: json!({"previous_availability":"missing","retains_restored_file":true}),
        },
    )?;
    Ok(graph)
}
