use super::{INVALID, Reader, Selection, State, Target};
use crate::{ids, save::sql_error};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const MAX_PAIR_BYTES: usize = 4 * 1024 * 1024;
const OVER_BUDGET: &str = "RECOVERY_COMPARE_BUDGET";
const CHECKPOINT_UNAVAILABLE: &str = "RECOVERY_COMPARE_CHECKPOINT_UNAVAILABLE";

/// Both sides necessarily share the target, the native unit and the verified
/// copy that owns this Reader. Absence of a right checkpoint means current.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Pair {
    target: Target,
    unit_id: String,
    left_history_id: String,
    right_history_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Side {
    history_id: Option<String>,
    number: i64,
    text: String,
    sha256: String,
    bytes: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Comparison {
    target: Target,
    unit_id: String,
    left: Side,
    right: Side,
}

impl Reader<'_> {
    pub(crate) fn compare(&self, pair: Pair) -> Result<Comparison, String> {
        if !ids::valid_id(&pair.left_history_id)
            || pair
                .right_history_id
                .as_deref()
                .is_some_and(|id| !ids::valid_id(id) || id == pair.left_history_id.as_str())
        {
            return Err(INVALID.into());
        }
        // Keep both version proofs and bodies on the same read snapshot.
        let snapshot = self.db.unchecked_transaction().map_err(sql_error)?;
        let reader = Reader {
            db: &snapshot,
            project: self.project,
            has_archive: self.has_archive,
        };
        let left = reader.compare_side(&pair, Some(&pair.left_history_id), MAX_PAIR_BYTES)?;
        let right = reader.compare_side(
            &pair,
            pair.right_history_id.as_deref(),
            MAX_PAIR_BYTES - left.bytes,
        )?;
        snapshot.commit().map_err(sql_error)?;
        Ok(Comparison {
            target: pair.target,
            unit_id: pair.unit_id,
            left,
            right,
        })
    }

    fn compare_side(
        &self,
        pair: &Pair,
        history: Option<&str>,
        budget: usize,
    ) -> Result<Side, String> {
        let number = history
            .map(|id| {
                let (subject, target) = pair.target.subject();
                self.db
                    .query_row(
                        "SELECT revision_number FROM revisions
                         WHERE id=?1 AND environment_id='development' AND project_id=?2
                           AND subject_type=?3 AND subject_id=?4 AND snapshot_scope='aggregate'
                           AND integrity_status='verified' AND snapshot_json IS NOT NULL
                           AND snapshot_hash IS NOT NULL",
                        params![id, self.project, subject, target],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(sql_error)?
                    .ok_or_else(|| CHECKPOINT_UNAVAILABLE.to_owned())
            })
            .transpose()?;
        // The established text projection checks the immutable snapshot hash,
        // transaction/receipt chain and native unit before returning any prose.
        let saved = self
            .text(&Selection {
                state: State {
                    target: pair.target.clone(),
                    history_id: history.map(str::to_owned),
                },
                unit_id: pair.unit_id.clone(),
            })
            .map_err(|error| match error.as_str() {
                "HISTORY_NOT_FOUND" => CHECKPOINT_UNAVAILABLE.to_owned(),
                INVALID if history.is_some() => CHECKPOINT_UNAVAILABLE.to_owned(),
                _ => error,
            })?;
        let number = number.unwrap_or(saved.revision);
        if !(1..=serde_jcs::MAX_SAFE_INTEGER as i64).contains(&number) {
            return Err(INVALID.into());
        }
        let bytes = saved.text.len();
        if bytes > budget {
            return Err(OVER_BUDGET.into());
        }
        Ok(Side {
            history_id: history.map(str::to_owned),
            number,
            sha256: format!("{:x}", Sha256::digest(saved.text.as_bytes())),
            text: saved.text,
            bytes,
        })
    }
}
