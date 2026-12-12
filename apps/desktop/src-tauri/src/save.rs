//! Development-only commands for an already authenticated, bound desktop project.
use crate::{ids, manuscripts, manuscripts::Work};
use rusqlite::{
    Connection, ErrorCode, OptionalExtension, Transaction, TransactionBehavior, params,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const ENVIRONMENT: &str = "development";
const MAX_REVISION: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;
const SQL_FAILED: &str = "MIGRATION_SQL_FAILED";

fn sql_error(error: rusqlite::Error) -> String {
    match error.sqlite_error_code() {
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => "PROJECT_BUSY",
        _ => SQL_FAILED,
    }
    .into()
}

fn require_one(result: rusqlite::Result<usize>) -> Result<(), String> {
    match result.map_err(sql_error)? {
        1 => Ok(()),
        _ => Err(SQL_FAILED.into()),
    }
}

#[derive(Clone, Copy)]
enum Action<'a> {
    Create(&'a str),
    Save {
        document: &'a str,
        expected: i64,
        text: &'a str,
    },
}

struct Command<'a> {
    project: &'a str,
    id: &'a str,
    action: Action<'a>,
    kind: &'static str,
    hash: String,
}

impl<'a> Command<'a> {
    fn new(project: &'a str, actor: &str, id: &'a str, action: Action<'a>) -> Result<Self, String> {
        let valid = |s: &str| !s.is_empty() && s.trim() == s && !s.chars().any(char::is_control);
        if !valid(actor) {
            return Err("COMMAND_PERMISSION_DENIED".into());
        }
        if !valid(id) {
            return Err("COMMAND_INVALID".into());
        }
        let (kind, payload) = match action {
            Action::Create(name) => ("work.create", json!({"name": name})),
            Action::Save {
                document,
                expected,
                text,
            } => {
                if !(1..=MAX_REVISION).contains(&expected) {
                    return Err("COMMAND_INVALID".into());
                }
                (
                    "document.save",
                    json!({
                        "document_id": document, "expected_revision": expected, "text": text
                    }),
                )
            }
        };
        // Generated IDs and timestamps are execution details, excluded from the digest.
        let bytes = serde_jcs::to_vec(&json!({
            "schema_version": 1,
            "environment_id": ENVIRONMENT,
            "project_id": project,
            "command_id": id,
            "command_type": kind,
            "payload": payload,
            "actor": {"id": actor, "source": "user"}
        }))
        .map_err(|_| "COMMAND_INVALID".to_owned())?;
        Ok(Self {
            project,
            id,
            action,
            kind,
            hash: format!("{:x}", Sha256::digest(&bytes)),
        })
    }

    fn replay(&self, tx: &Transaction<'_>) -> Result<Option<Value>, String> {
        let receipt = tx
            .query_row(
                "SELECT request_hash, command_type, result_schema_version, result_json
                 FROM command_receipts
                 WHERE environment_id=?1 AND project_id=?2 AND command_id=?3",
                params![ENVIRONMENT, self.project, self.id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                },
            )
            .optional()
            .map_err(sql_error)?;
        let Some((sealed_hash, kind, version, result)) = receipt else {
            return Ok(None);
        };
        if sealed_hash != self.hash {
            return Err("IDEMPOTENCY_KEY_REUSED".into());
        }
        if kind != self.kind || version != 1 {
            return Err(SQL_FAILED.into());
        }
        serde_json::from_str(&result)
            .map(Some)
            .map_err(|_| SQL_FAILED.into())
    }

    /// A new Work must already exist inside this transaction for the EditSession
    /// foreign key. Every first execution has one session and one primary operation.
    fn commit(self, tx: Transaction<'_>, work: &Work, now: i64) -> Result<(), String> {
        let (target_type, target_id, result, forward, inverse) = match self.action {
            Action::Create(_) => (
                "work",
                &work.id,
                json!({"work_id": work.id, "document_id": work.document_id}),
                json!({"name": work.title, "document_id": work.document_id}),
                json!({"work_id": work.id, "deleted": true}),
            ),
            Action::Save { expected, text, .. } => {
                let (forward, inverse) = splice(&work.text, text);
                (
                    "document",
                    &work.document_id,
                    json!({"document_id": work.document_id, "revision": expected + 1}),
                    forward,
                    inverse,
                )
            }
        };
        let session = ids::new_id()?;
        let transaction = ids::new_id()?;
        let group = ids::new_id()?;
        let operation = ids::new_id()?;
        require_one(tx.execute(
            "INSERT INTO edit_sessions
                (id, environment_id, project_id, editor_type, document_id, started_at, last_activity_at)
             SELECT ?1, ?2, ?3, editor_type, id, ?4, ?4 FROM documents
             WHERE id=?5 AND work_id=?6 AND deleted_at IS NULL",
            params![session, ENVIRONMENT, self.project, now, work.document_id, work.id],
        ))?;

        // 003 defers the operation FK. Its trigger validates the receipt, session,
        // transaction and group when we insert the primary operation below.
        require_one(tx.execute(
            "INSERT INTO command_receipts
                (environment_id, project_id, command_id, session_id, command_type, request_hash,
                 result_json, result_schema_version, transaction_id, operation_group_id,
                 operation_id, completed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?9, ?10, ?11)",
            params![
                ENVIRONMENT,
                self.project,
                self.id,
                session,
                self.kind,
                self.hash,
                result.to_string(),
                transaction,
                group,
                operation,
                now,
            ],
        ))?;
        if let Action::Save {
            document,
            expected,
            text,
        } = self.action
        {
            let saved = manuscripts::set_text(&tx, self.project, document, expected, text, now)?;
            if saved != expected + 1 {
                return Err("REVISION_CONFLICT".into());
            }
        }
        require_one(tx.execute(
            "INSERT INTO edit_operations
                (id, environment_id, project_id, session_id, transaction_id, operation_group_id,
                 sequence_no, target_type, target_id, operation_type, operation_data_json,
                 inverse_data_json, source, command_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8, ?9, ?10, ?11, 'user', ?12, ?13)",
            params![
                operation,
                ENVIRONMENT,
                self.project,
                session,
                transaction,
                group,
                target_type,
                target_id,
                self.kind,
                forward.to_string(),
                inverse.to_string(),
                self.id,
                now,
            ],
        ))?;
        require_one(tx.execute(
            "UPDATE edit_sessions SET status='closed', closed_at=?1, revision=revision+1
             WHERE id=?2 AND status='open'",
            params![now, session],
        ))?;
        tx.commit()
            .map_err(|_| "MIGRATION_COMMIT_UNKNOWN".to_owned())
    }
}

/// The sealed creation result identifies the work. Fetch its current contents
/// on replay so a delayed response can never replace later edits with a blank draft.
pub fn create_work(
    db: &mut Connection,
    project: &str,
    actor: &str,
    name: &str,
    command_id: &str,
) -> Result<Work, String> {
    let command = Command::new(project, actor, command_id, Action::Create(name))?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let active: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1 AND deleted_at IS NULL)",
            [project],
            |row| row.get(0),
        )
        .map_err(sql_error)?;
    if !active {
        return Err("TARGET_NOT_FOUND".into());
    }
    if let Some(reply) = command.replay(&tx)? {
        let document = reply["document_id"].as_str().ok_or(SQL_FAILED)?;
        let work = manuscripts::get(&tx, project, document)?;
        if reply["work_id"].as_str() != Some(work.id.as_str()) {
            return Err(SQL_FAILED.into());
        }
        tx.commit().map_err(sql_error)?;
        return Ok(work);
    }
    let now = ids::now_ms();
    let work = manuscripts::create(&tx, project, name, now)?;
    command.commit(tx, &work, now)?;
    Ok(work)
}

fn saved_revision(
    command: &Command<'_>,
    tx: &Transaction<'_>,
    document: &str,
    expected: i64,
) -> Result<Option<i64>, String> {
    let Some(reply) = command.replay(tx)? else {
        return Ok(None);
    };
    let revision = reply["revision"].as_i64().ok_or(SQL_FAILED)?;
    if reply["document_id"].as_str() != Some(document)
        || revision != expected + 1
        || revision > MAX_REVISION
    {
        return Err(SQL_FAILED.into());
    }
    Ok(Some(revision))
}

/// Observe both receipt and body in a single read snapshot. No missing receipt
/// can cause execution of the old command here, even after a transport failure.
pub fn observe_save(
    db: &mut Connection,
    project: &str,
    actor: &str,
    document: &str,
    expected: i64,
    text: &str,
    command_id: &str,
) -> Result<(Work, Option<i64>), String> {
    let command = Command::new(
        project,
        actor,
        command_id,
        Action::Save {
            document,
            expected,
            text,
        },
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Deferred)
        .map_err(sql_error)?;
    let current = manuscripts::get(&tx, project, document)?;
    let saved = saved_revision(&command, &tx, document, expected)?;
    tx.commit().map_err(sql_error)?;
    Ok((current, saved))
}

/// Retry an uncertain commit with the same command ID, text and base revision.
pub fn save(
    db: &mut Connection,
    project: &str,
    actor: &str,
    document: &str,
    expected: i64,
    text: &str,
    command_id: &str,
) -> Result<i64, String> {
    let command = Command::new(
        project,
        actor,
        command_id,
        Action::Save {
            document,
            expected,
            text,
        },
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    // Recheck the active Document -> Work -> Project chain before any replay.
    let current = manuscripts::get(&tx, project, document)?;
    if let Some(revision) = saved_revision(&command, &tx, document, expected)? {
        tx.commit().map_err(sql_error)?;
        return Ok(revision);
    }
    if current.revision != expected || expected == MAX_REVISION {
        return Err("REVISION_CONFLICT".into());
    }
    command.commit(tx, &current, ids::now_ms().max(current.updated_at))?;
    Ok(expected + 1)
}

/// Offsets and lengths count UTF-8 bytes. Match whole characters and exclude the
/// common prefix before finding the suffix so repeated substrings cannot overlap.
fn splice(before: &str, after: &str) -> (Value, Value) {
    fn common(a: impl Iterator<Item = char>, b: impl Iterator<Item = char>) -> usize {
        a.zip(b)
            .take_while(|(a, b)| a == b)
            .map(|(ch, _)| ch.len_utf8())
            .sum()
    }
    let start = common(before.chars(), after.chars());
    let (old, new) = (&before[start..], &after[start..]);
    let suffix = common(old.chars().rev(), new.chars().rev());
    let removed = &old[..old.len() - suffix];
    let inserted = &new[..new.len() - suffix];
    let edit = |delete_bytes: usize, insert: &str| {
        json!({
            "offset_bytes": start,
            "delete_bytes": delete_bytes,
            "insert": insert
        })
    };
    (edit(removed.len(), inserted), edit(inserted.len(), removed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splice_round_trips_utf8_and_omits_unchanged_text() {
        fn apply(input: &str, edit: &Value) -> String {
            let mut output = input.to_owned();
            let start = edit["offset_bytes"].as_u64().unwrap() as usize;
            let end = start + edit["delete_bytes"].as_u64().unwrap() as usize;
            output.replace_range(start..end, edit["insert"].as_str().unwrap());
            output
        }
        for (before, after) in [
            ("甲🙂\r\n尾", "甲🙃好\r\n尾"),
            ("一一一", "一一"),
            ("", "新稿"),
            ("删空", ""),
            ("相同", "相同"),
            ("e\u{301}结尾", "é结尾"),
        ] {
            let (forward, inverse) = splice(before, after);
            assert_eq!(apply(before, &forward), after);
            assert_eq!(apply(after, &inverse), before);
        }
        let (forward, inverse) = splice("甲🙂\r\n尾", "甲🙃好\r\n尾");
        assert_eq!(forward["offset_bytes"], 3);
        assert_eq!(forward["delete_bytes"], 4);
        assert_eq!(forward["insert"], "🙃好");
        assert_eq!(inverse["insert"], "🙂");
    }
}
