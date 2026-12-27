//! One read snapshot and one cursor per retained placement, including the
//! recycle bin. We consume the report's Work so its bodies need no second copy.
use super::{Cursor, Delta, INVALID, Seal, State, decode};
use crate::{
    ids,
    manuscripts::Work,
    save::sql_error,
    writing_activity::{ActivityQuery, VerifiedOperation, characters},
};
use rusqlite::{Connection, Row};
use serde_json::Value;
use std::collections::BTreeMap;

pub(super) struct Totals<'a> {
    pub actor: &'a str,
    query: &'a ActivityQuery,
    pub cursors: BTreeMap<String, Cursor>,
    pub operations: Vec<VerifiedOperation>,
}

impl<'a> Totals<'a> {
    pub fn new(work: Work, actor: &'a str, query: &'a ActivityQuery) -> Self {
        let cursors = work
            .chapters
            .into_iter()
            .map(|chapter| {
                let cursor = Cursor {
                    chapter: chapter.id.clone(),
                    chars: chapter.text.chars().count(),
                    expected_hash: None,
                    text: Some(chapter.text),
                    entries: Vec::new(),
                };
                (chapter.id, cursor)
            })
            .collect();
        Self {
            actor,
            query,
            cursors,
            operations: Vec::new(),
        }
    }

    /// Called only after undo_text has verified the exact forward/inverse
    /// splice and the command or batch proof. No partial report escapes if
    /// even one older revision fails verification.
    pub fn record(&mut self, row: &Row<'_>, a: &Delta, b: &Delta) -> Result<(), String> {
        let revision: i64 = row.get(3).map_err(sql_error)?;
        let completed_at: i64 = row.get(2).map_err(sql_error)?;
        let query = self.query;
        if !(query.day_start..query.day_end).contains(&completed_at)
            && !query
                .session_start_revision
                .is_some_and(|start| revision > start)
        {
            return Ok(());
        }
        let command_id: String = row.get(9).map_err(sql_error)?;
        if !ids::valid_id(&command_id) {
            return Err(INVALID.into());
        }
        // The common walk already bound this exact CLI batch to a system
        // save, command, actor, inverse and receipt. Neither direction counts.
        if a.batch.is_some() {
            return Ok(());
        }
        let source: String = row.get(8).map_err(sql_error)?;
        let result: Value = decode(&row.get::<_, String>(7).map_err(sql_error)?)?;
        if source != "user" || result.get("batch").is_some() {
            return Err(INVALID.into());
        }
        let batch_id = match result.get("batch_id") {
            None | Some(Value::Null) => None,
            Some(Value::String(id)) if ids::valid_id(id) => Some(id.clone()),
            _ => return Err(INVALID.into()),
        };
        self.operations.push(VerifiedOperation {
            command_id,
            command_type: row.get(1).map_err(sql_error)?,
            source,
            batch_id,
            revision,
            completed_at,
            inserted: characters(&a.insert),
            removed: characters(&b.insert),
        });
        Ok(())
    }

    /// Structural edits can replace more than one block. Match by placement
    /// ID across reorders, and retire only the item introduced by create/split.
    pub fn rewind_structure(
        &mut self,
        db: &Connection,
        state: &State,
        prior: &State,
        group: &str,
        seal: Option<&Seal>,
        added: Option<&str>,
    ) -> Result<(), String> {
        let mut previous: BTreeMap<_, _> = prior
            .chapters
            .iter()
            .map(|p| (p.item_id.as_str(), p))
            .collect();
        for current in &state.chapters {
            let id = current.item_id.as_str();
            let cursor = self.cursors.get_mut(id).ok_or(INVALID)?;
            let old = previous.remove(id);
            if let Some(proof) = seal
                && old.is_none_or(|p| p.block_id != current.block_id)
            {
                proof.verify_body(&current.block_id, cursor.text.as_deref().ok_or(INVALID)?)?;
            }
            if added == Some(id) {
                if old.is_some() {
                    return Err(INVALID.into());
                }
                cursor.verify_boundary()?;
                self.cursors.remove(id);
            } else {
                cursor.prior_block(
                    db,
                    &state.document_id,
                    current,
                    old.ok_or(INVALID)?,
                    group,
                    seal,
                )?;
            }
        }
        if !previous.is_empty() || self.cursors.len() != prior.chapters.len() {
            return Err(INVALID.into());
        }
        Ok(())
    }
}
