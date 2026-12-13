//! Immutable screenplay aggregate history. Restoration is a new transaction,
//! never a replacement of an existing Revision or its native placement IDs.
use crate::{
    ids,
    save::{Command, Effect, sql_error},
    screenplay::{self, Snapshot},
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
const INVALID: &str = "HISTORY_INVALID";
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Version {
    pub id: String,
    pub number: i64,
    pub kind: String,
    pub snapshot: Snapshot,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Restore {
    pub project_id: String,
    pub work_id: String,
    pub document_id: String,
    pub expected_revision: i64,
    pub version_id: String,
    pub command_id: String,
}
pub(crate) fn list(
    db: &Connection,
    project: &str,
    work: &str,
    document: &str,
) -> Result<Vec<Version>, String> {
    history_rows(db, project, work, document, None)
}
pub(crate) fn history_version(
    db: &Connection,
    project: &str,
    work: &str,
    document: &str,
    history_id: &str,
) -> Result<Version, String> {
    if !ids::valid_id(history_id) {
        return Err("HISTORY_NOT_FOUND".into());
    }
    history_rows(db, project, work, document, Some(history_id))?
        .pop()
        .ok_or_else(|| "HISTORY_NOT_FOUND".into())
}
fn history_rows(
    db: &Connection,
    project: &str,
    work: &str,
    document: &str,
    history_id: Option<&str>,
) -> Result<Vec<Version>, String> {
    let current = screenplay::get(db, project, document)?;
    if current.work_id != work {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    let mut query=db.prepare("SELECT id,revision_number,revision_kind,snapshot_json,snapshot_hash,transaction_id FROM revisions WHERE environment_id='development' AND project_id=?1 AND subject_type='document' AND subject_id=?2 AND (?3 IS NULL OR id=?3) ORDER BY revision_number DESC").map_err(sql_error)?;
    let mut rows = query
        .query(params![project, document, history_id])
        .map_err(sql_error)?;
    let mut result = vec![];
    while let Some(row) = rows.next().map_err(sql_error)? {
        let raw: String = row.get(3).map_err(sql_error)?;
        if !crate::save::linked_history_transaction(
            db,
            project,
            "document",
            document,
            &row.get::<_, String>(5).map_err(sql_error)?,
        )? {
            return Err(INVALID.into());
        }
        let hash: String = row.get(4).map_err(sql_error)?;
        if hash != format!("{:x}", Sha256::digest(raw.as_bytes())) {
            return Err(INVALID.into());
        }
        let value: Value = serde_json::from_str(&raw).map_err(|_| INVALID)?;
        let snapshot: Snapshot =
            serde_json::from_value(value["document"].clone()).map_err(|_| INVALID)?;
        if snapshot.kind != "screenplay"
            || snapshot.project_id != project
            || snapshot.work_id != work
            || snapshot.document_id != document
            || !(1..=serde_jcs::MAX_SAFE_INTEGER as i64).contains(&snapshot.revision)
            || value["sections"] != json!([])
        {
            return Err(INVALID.into());
        }
        screenplay::validate(&snapshot.lines)?;
        screenplay::validate_cast(db, project, &snapshot.lines, &snapshot.lines)
            .map_err(|_| INVALID)?;
        if let Some(owner) = screenplay::node::binding(db, document)? {
            screenplay::node::verify_snapshot(
                db,
                &owner,
                &snapshot,
                &value,
                &row.get::<_, String>(5).map_err(sql_error)?,
            )?;
        } else {
            if value["schema"] != "vss.screenplay_snapshot.v1" || value["nodeLinks"] != json!([]) {
                return Err(INVALID.into());
            }
            let items = value["items"].as_array().ok_or(INVALID)?;
            if items.len() != snapshot.lines.len() {
                return Err(INVALID.into());
            }
            let mut placements = std::collections::HashSet::new();
            let mut blocks = std::collections::HashSet::new();
            for (index, (item, line)) in items.iter().zip(&snapshot.lines).enumerate() {
                let id = item["id"].as_str().ok_or(INVALID)?;
                let block = item["standaloneContentBlockId"].as_str().ok_or(INVALID)?;
                if !ids::valid_id(id)
                    || !placements.insert(id)
                    || !ids::valid_id(block)
                    || !blocks.insert(block)
                    || item["documentId"] != document
                    || item["sortOrder"] != index
                    || item["itemType"] != "standalone_content"
                    || item["originDocumentId"] != document
                    || item["ownerDocumentId"] != document
                    || item["blockRevision"] != 1
                    || item["blockType"] != format!("vss.screenplay.{}.v1", line.kind)
                {
                    return Err(INVALID.into());
                }
                let valid:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM content_blocks WHERE id=?1 AND origin_document_id=?2 AND owner_document_id=?2 AND revision=1 AND block_type=?3 AND content_json=?4 AND deleted_at IS NULL)",params![block,document,item["blockType"].as_str().ok_or(INVALID)?,serde_json::to_string(line).map_err(|_|INVALID)?],|r|r.get(0)).map_err(sql_error)?;
                if !valid {
                    return Err(INVALID.into());
                }
            }
        }
        let id: String = row.get(0).map_err(sql_error)?;
        let number: i64 = row.get(1).map_err(sql_error)?;
        if !ids::valid_id(&id) || !(1..=serde_jcs::MAX_SAFE_INTEGER as i64).contains(&number) {
            return Err(INVALID.into());
        }
        result.push(Version {
            id,
            number,
            kind: row.get(2).map_err(sql_error)?,
            snapshot,
        });
    }
    Ok(result)
}
pub(crate) fn restore(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: &Restore,
) -> Result<Snapshot, String> {
    if request.project_id != project
        || !ids::valid_id(&request.version_id)
        || !(1..serde_jcs::MAX_SAFE_INTEGER as i64).contains(&request.expected_revision)
    {
        return Err("COMMAND_INVALID".into());
    }
    let command = Command::new(
        project,
        actor,
        &request.command_id,
        "screenplay.restore",
        json!(request),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let before = screenplay::get(&tx, project, &request.document_id)?;
    if before.work_id != request.work_id {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    if let Some(reply) = command.replay(&tx)? {
        if reply["documentId"].as_str() != Some(before.document_id.as_str())
            || reply["revision"].as_i64() != Some(request.expected_revision + 1)
            || before.revision != request.expected_revision + 1
        {
            return Err("REVISION_CONFLICT".into());
        }
        tx.commit().map_err(sql_error)?;
        return Ok(before);
    }
    if before.revision != request.expected_revision {
        return Err("REVISION_CONFLICT".into());
    }
    let history = list(&tx, project, &request.work_id, &request.document_id)?;
    let selected = history
        .iter()
        .find(|v| v.id == request.version_id)
        .ok_or("HISTORY_NOT_FOUND")?;
    let now = ids::now_ms();
    let group = ids::new_id()?;
    screenplay::capture(&tx, &before, command.transaction(), now, "pre_restore")?;
    let after = screenplay::replace(
        &tx,
        &before,
        &selected.snapshot.lines,
        &selected.snapshot.lines,
        &group,
        now,
    )?;
    crate::creative_recovery::retire(
        &tx,
        project,
        actor,
        &crate::creative_recovery::Current::Screenplay(before.clone()),
        now,
    )?;
    screenplay::capture(&tx, &after, command.transaction(), now, "post_restore")?;
    command.commit(
        tx,
        &after.work(),
        now,
        Effect {
            result: json!({"documentId":after.document_id,"revision":after.revision}),
            forward: json!({"sourceRevisionId":selected.id,"snapshot":after}),
            inverse: json!({"snapshot":before}),
            group,
        },
    )?;
    Ok(after)
}
