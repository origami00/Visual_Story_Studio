//! A lost IPC response must not apply an already committed replacement twice.
use super::{
    Batch, CONFLICT, Edit, INVALID, MAX_GROWTH, Receipt, Value, Work, hash, save, snapshots,
};
use rusqlite::{Transaction, params};

impl Batch<'_> {
    pub(super) fn verify_replay(
        &self,
        tx: &Transaction<'_>,
        work: &Work,
        positions: &[usize],
        reply: Value,
    ) -> Result<(), String> {
        let batch: Receipt = serde_json::from_value(reply).map_err(|_| INVALID)?;
        if batch.work_id != work.id
            || batch.document_id != work.document_id
            || batch.base_revision != self.request.expected_revision
            || batch.final_revision != self.request.expected_revision + positions.len() as i64
            || batch.children.len() != positions.len()
        {
            return Err(INVALID.into());
        }
        if work.revision != batch.final_revision {
            return Err(CONFLICT.into());
        }
        self.verify_operation(tx, &self.request.command_id, batch.index(), None)?;
        let mut remaining = MAX_GROWTH;
        for (i, &at) in positions.iter().enumerate() {
            let target = &self.request.targets[i];
            let child = &batch.children[i];
            let chapter = &work.chapters[at];
            let expected = batch.base_revision + i as i64;
            if child.chapter_id != chapter.id
                || child.revision != expected + 1
                || child.sha256 != hash(&chapter.text)
                || chapter.block_revision < 2
            {
                return Err(INVALID.into());
            }
            let command = Edit {
                document: &work.document_id,
                chapter: Some(&chapter.id),
                text: &chapter.text,
                expected,
                command: &child.command_id,
            }
            .prepare(self.project, self.actor)?;
            if command.replay(tx)? != Some(child.result(self.request)) {
                return Err(INVALID.into());
            }
            let before =
                snapshots::preview(tx, self.project, work, &chapter.id, &child.snapshot_id)?;
            if hash(&before) != target.sha256
                || self.literal.apply(&before, target.count, &mut remaining)? != chapter.text
            {
                return Err(INVALID.into());
            }
            let mut original = chapter.clone();
            original.text = before;
            original.block_revision -= 1;
            self.verify_operation(
                tx,
                &child.command_id,
                save::changes(&original, &chapter.text),
                Some((&child.snapshot_id, expected)),
            )?;
        }
        Ok(())
    }

    // The receipt is immutable, but both delta columns are mutable. Bind them
    // to the verified before/after text and to this child's own checkpoint.
    fn verify_operation(
        &self,
        tx: &Transaction<'_>,
        command: &str,
        expected: (Value, Value),
        checkpoint: Option<(&str, i64)>,
    ) -> Result<(), String> {
        let (snapshot, base) = checkpoint.unzip();
        let (forward, inverse): (String, String) = tx
            .query_row(
                "SELECT e.operation_data_json, e.inverse_data_json
             FROM command_receipts r
             JOIN edit_operations e ON e.id=r.operation_id
             JOIN edit_sessions s ON s.id=r.session_id
             WHERE r.environment_id='development' AND r.project_id=?1 AND r.command_id=?2
               AND s.document_id=?3 AND s.editor_type='novel' AND s.variant_id IS NULL
               AND e.target_type='document' AND e.target_id=?3 AND e.sequence_no=1
               AND e.source='user' AND e.created_at=r.completed_at
               AND (?4 IS NULL OR EXISTS(
                 SELECT 1 FROM revisions v WHERE v.id=?4 AND v.transaction_id=r.transaction_id
                   AND json_extract(v.operation_summary,'$.documentRevision')=?5))",
                params![
                    self.project,
                    command,
                    self.request.document_id,
                    snapshot,
                    base
                ],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|_| INVALID)?;
        // Compare the exact stored serialization, including the inverse.
        // A serde_json::Value comparison against a String tests a JSON string
        // scalar and cannot authenticate serialized operations.
        let forward_json = serde_json::to_string(&expected.0).map_err(|_| INVALID)?;
        let inverse_json = serde_json::to_string(&expected.1).map_err(|_| INVALID)?;
        if forward != forward_json || inverse != inverse_json {
            return Err(INVALID.into());
        }
        Ok(())
    }
}
