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

/// Proof used when reading a historical batch without retaining its original
/// selection. Derive the pre-batch document head from the one transaction.
/// Its rows can be interleaved with visits to other documents.
pub(crate) struct AppliedBatch<'a> {
    pub project: &'a str,
    pub transaction: &'a str,
    pub digest: &'a str,
    pub sealed: &'a Value,
    pub after: &'a str,
    pub delta: (usize, &'a str, &'a str),
}

impl EditSpan {
    pub(crate) fn verify(&self, db: &Connection, applied: AppliedBatch<'_>) -> Result<(), String> {
        let AppliedBatch {
            project,
            transaction,
            digest,
            sealed,
            after,
            delta: (position, removed, inserted),
        } = applied;
        let trace = &sealed["batch"];
        let actor = trace["actor_id"].as_str().ok_or(INVALID_HISTORY)?;
        let document = sealed["document_id"].as_str().ok_or(INVALID_HISTORY)?;
        let command = sealed["command_id"].as_str().ok_or(INVALID_HISTORY)?;
        let chapter = sealed["chapter_id"].as_str().ok_or(INVALID_HISTORY)?;
        let revision = sealed["revision"].as_i64().ok_or(INVALID_HISTORY)?;
        let expected: i64 = db
            .query_row(
                "SELECT MIN(json_extract(r.result_json,'$.revision'))-1
             FROM edit_operations o JOIN command_receipts r ON r.operation_id=o.id
                AND r.project_id=o.project_id AND r.environment_id=o.environment_id
                AND r.transaction_id=o.transaction_id AND r.command_id=o.command_id
             WHERE o.project_id=?1 AND o.transaction_id=?2 AND o.environment_id='development'
                AND o.source='system' AND o.sequence_no=1 AND o.operation_type='chapter.save'
                AND o.target_type='document' AND o.target_id=?3",
                rusqlite::params![project, transaction, document],
                |row| row.get(0),
            )
            .map_err(|_| INVALID_HISTORY)?;
        let stop = position
            .checked_add(inserted.len())
            .ok_or(INVALID_HISTORY)?;
        if expected < 1
            || expected >= revision
            || revision - expected > MAX_ITEMS as i64
            || after.get(position..stop) != Some(inserted)
        {
            return Err(INVALID_HISTORY.into());
        }
        let mut before = after.to_owned();
        before.replace_range(position..stop, removed);
        let offset = self.offset_bytes;
        let old_end = offset
            .checked_add(self.delete_bytes)
            .ok_or(INVALID_HISTORY)?;
        let new_end = offset
            .checked_add(self.insert_bytes)
            .ok_or(INVALID_HISTORY)?;
        let original = before.get(offset..old_end).ok_or(INVALID_HISTORY)?;
        let updated = after.get(offset..new_end).ok_or(INVALID_HISTORY)?;
        if before[..offset] != after[..offset]
            || before[old_end..] != after[new_end..]
            || hash_bytes(original.as_bytes()) != self.removed_sha256
            || hash_bytes(updated.as_bytes()) != self.inserted_sha256
            || hash_bytes(before.as_bytes()) != sealed["before_sha256"]
            || hash_bytes(after.as_bytes()) != sealed["after_sha256"]
        {
            return Err(INVALID_HISTORY.into());
        }
        let edit = Edit {
            command_id: command.into(),
            document_id: document.into(),
            chapter_id: chapter.into(),
            expected_revision: expected,
            find: original.into(),
            replace: updated.into(),
        };
        let payload = json!({"batch":trace,"edit":edit,"result_revision":revision});
        if Command::request_digest(
            project,
            actor,
            command,
            "chapter.save",
            &payload,
            "desktop_cli",
        )? != digest
        {
            return Err(INVALID_HISTORY.into());
        }
        Ok(())
    }
}

pub(crate) fn present_span<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<EditSpan>, D::Error> {
    EditSpan::deserialize(d).map(Some)
}
