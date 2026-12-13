//! Approved UTF-8 positions are distinct from the canonical shortest delta
//! used by history and word counts. Neither proof stores a second copy of text.
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct EditSpan {
    offset_bytes: usize,
    delete_bytes: usize,
    insert_bytes: usize,
    removed_sha256: String,
    inserted_sha256: String,
}

impl EditSpan {
    pub(super) fn approved(edit: &Edit, snapshot: &Snapshot) -> Self {
        Self {
            offset_bytes: snapshot.offset_bytes,
            delete_bytes: edit.find.len(),
            insert_bytes: edit.replace.len(),
            removed_sha256: hash_bytes(edit.find.as_bytes()),
            inserted_sha256: hash_bytes(edit.replace.as_bytes()),
        }
    }
    pub(crate) fn inverse(&self) -> Self {
        Self {
            offset_bytes: self.offset_bytes,
            delete_bytes: self.insert_bytes,
            insert_bytes: self.delete_bytes,
            removed_sha256: self.inserted_sha256.clone(),
            inserted_sha256: self.removed_sha256.clone(),
        }
    }
    pub(crate) fn valid(&self) -> bool {
        self.offset_bytes <= serde_jcs::MAX_SAFE_INTEGER as usize
            && self.delete_bytes <= MAX_FRAGMENT_CHARS * 4
            && self.insert_bytes <= MAX_FRAGMENT_CHARS * 4
            && self.removed_sha256 != self.inserted_sha256
            && valid_hash(&self.removed_sha256)
            && valid_hash(&self.inserted_sha256)
    }
}

pub(super) fn verify_operations(
    tx: &Transaction<'_>,
    project: &str,
    entry: &Pending<'_>,
    result: &Value,
    trace: &Value,
) -> Result<(), String> {
    let edit = entry.edit;
    let proof = entry.snapshot;
    let (forward, inverse): (String, String) = tx
        .query_row(
            "SELECT o.operation_data_json,o.inverse_data_json
         FROM command_receipts r JOIN edit_operations o ON o.id=r.operation_id
         WHERE r.environment_id='development' AND r.project_id=?1 AND r.command_id=?2
          AND o.sequence_no=1 AND o.target_type='document' AND o.target_id=?3
          AND o.operation_type='chapter.save' AND o.source='system'
          AND r.completed_at=o.created_at AND o.status IN ('applied','redo_applied')",
            rusqlite::params![project, edit.command_id, edit.document_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| INVALID_HISTORY)?;
    let a: Value = serde_json::from_str(&forward).map_err(|_| INVALID_HISTORY)?;
    let b: Value = serde_json::from_str(&inverse).map_err(|_| INVALID_HISTORY)?;
    for (operation, hash, revision) in [
        (&a, &proof.after_sha256, proof.block_revision + 1),
        (&b, &proof.before_sha256, proof.block_revision),
    ] {
        if operation["batch"] != *trace
            || operation["chapter_id"] != edit.chapter_id
            || operation["block_id"] != proof.block_id
            || operation["block_revision"] != revision
            || operation["sha256"].as_str() != Some(hash.as_str())
        {
            return Err(INVALID_HISTORY.into());
        }
    }
    // Older sealed groups have no span in any of the three records. They are
    // still bound by the original request digest, selection and body hashes.
    let span = EditSpan::approved(edit, proof);
    match (result.get("editSpan"), a.get("editSpan"), b.get("editSpan")) {
        (None, None, None) => Ok(()),
        (Some(saved), Some(positive), Some(negative))
            if span.valid()
                && saved == positive
                && *positive == json!(span)
                && *negative == json!(span.inverse()) =>
        {
            Ok(())
        }
        _ => Err(INVALID_HISTORY.into()),
    }
}
