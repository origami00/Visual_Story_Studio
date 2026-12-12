//! Development-only commands for an already authenticated, bound desktop project.
use crate::{
    ids,
    manuscripts::{self, Chapter, Work},
};
use rusqlite::{
    Connection, ErrorCode, OptionalExtension, Transaction, TransactionBehavior, params,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const ENVIRONMENT: &str = "development";
const MAX_REVISION: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;
const SQL_FAILED: &str = "MIGRATION_SQL_FAILED";

pub(crate) fn sql_error(error: rusqlite::Error) -> String {
    match error.sqlite_error_code() {
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => "PROJECT_BUSY",
        _ => SQL_FAILED,
    }
    .into()
}

pub(crate) fn require_one(result: rusqlite::Result<usize>) -> Result<(), String> {
    match result.map_err(sql_error)? {
        1 => Ok(()),
        _ => Err(SQL_FAILED.into()),
    }
}

pub(crate) struct Effect {
    pub result: Value,
    pub forward: Value,
    pub inverse: Value,
    pub group: String,
}

pub(crate) struct Command<'a> {
    project: &'a str,
    id: &'a str,
    kind: &'static str,
    hash: String,
}

impl<'a> Command<'a> {
    pub(crate) fn new(
        project: &'a str,
        actor: &str,
        id: &'a str,
        kind: &'static str,
        payload: Value,
    ) -> Result<Self, String> {
        if !ids::valid_id(actor) {
            return Err("COMMAND_PERMISSION_DENIED".into());
        }
        if !ids::valid_id(id) || !ids::valid_id(project) {
            return Err("COMMAND_INVALID".into());
        }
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
            kind,
            hash: format!("{:x}", Sha256::digest(&bytes)),
        })
    }

    pub(crate) fn replay(&self, tx: &Transaction<'_>) -> Result<Option<Value>, String> {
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
    pub(crate) fn commit(
        self,
        tx: Transaction<'_>,
        work: &Work,
        now: i64,
        effect: Effect,
    ) -> Result<(), String> {
        let Effect {
            result,
            forward,
            inverse,
            group,
        } = effect;
        let (target_type, target_id) = if self.kind == "work.create" {
            ("work", &work.id)
        } else {
            ("document", &work.document_id)
        };
        let session = ids::new_id()?;
        let transaction = ids::new_id()?;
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
    let command = Command::new(
        project,
        actor,
        command_id,
        "work.create",
        json!({"name": name}),
    )?;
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
    let effect = Effect {
        group: ids::new_id()?,
        result: json!({"work_id": work.id, "document_id": work.document_id}),
        forward: json!({"name": work.title, "document_id": work.document_id}),
        inverse: json!({"work_id": work.id, "deleted": true}),
    };
    command.commit(tx, &work, now, effect)?;
    Ok(work)
}

/// Old document.save digests are byte-compatible and only apply to a single
/// root item. Chapter-aware requests always name their stable placement.
#[derive(Clone, Copy)]
pub struct Edit<'a> {
    pub document: &'a str,
    pub chapter: Option<&'a str>,
    pub expected: i64,
    pub text: &'a str,
    pub command: &'a str,
}

pub fn selected<'a>(work: &'a Work, chapter: Option<&str>) -> Result<&'a Chapter, String> {
    match (chapter, work.chapters.as_slice()) {
        (None, [only]) if only.section_id.is_none() && !only.archived => Ok(only),
        (None, _) => Err("REVISION_CONFLICT".into()),
        (Some(id), chapters) => chapters
            .iter()
            .find(|c| c.id == id && !c.archived)
            .ok_or_else(|| "TARGET_NOT_FOUND".to_owned()),
    }
}

impl<'a> Edit<'a> {
    fn prepare(self, project: &'a str, actor: &str) -> Result<Command<'a>, String> {
        if !ids::valid_id(self.document)
            || self.chapter.is_some_and(|id| !ids::valid_id(id))
            || !(1..=MAX_REVISION).contains(&self.expected)
        {
            return Err("COMMAND_INVALID".into());
        }
        let mut payload = json!({
            "document_id": self.document, "expected_revision": self.expected, "text":self.text
        });
        let kind = if let Some(chapter) = self.chapter {
            payload["chapter_id"] = json!(chapter);
            "chapter.save"
        } else {
            "document.save"
        };
        Command::new(project, actor, self.command, kind, payload)
    }

    fn receipt(self, tx: &Transaction<'_>, command: &Command<'_>) -> Result<Option<i64>, String> {
        let Some(reply) = command.replay(tx)? else {
            return Ok(None);
        };
        if reply["document_id"].as_str() != Some(self.document)
            || reply["chapter_id"].as_str() != self.chapter
            || reply["revision"].as_i64() != Some(self.expected + 1)
            || self.expected >= MAX_REVISION
        {
            return Err(SQL_FAILED.into());
        }
        Ok(Some(self.expected + 1))
    }
}

/// Once a draft changes, check its previous attempt without ever reapplying it.
pub fn check(
    db: &mut Connection,
    project: &str,
    actor: &str,
    edit: Edit<'_>,
    previous: &str,
) -> Result<bool, String> {
    let command = edit.prepare(project, actor)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Deferred)
        .map_err(sql_error)?;
    let current = manuscripts::get(&tx, project, edit.document)?;
    let chapter = selected(&current, edit.chapter)?;
    let saved = edit.receipt(&tx, &command)?;
    let text = if saved.is_some() { edit.text } else { previous };
    if current.revision != saved.unwrap_or(edit.expected) || chapter.text != text {
        return Err("REVISION_CONFLICT".into());
    }
    tx.commit().map_err(sql_error)?;
    Ok(saved.is_some())
}

pub fn save(
    db: &mut Connection,
    project: &str,
    actor: &str,
    edit: Edit<'_>,
) -> Result<i64, String> {
    let command = edit.prepare(project, actor)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let work = manuscripts::get(&tx, project, edit.document)?;
    let chapter = selected(&work, edit.chapter)?;
    if let Some(revision) = edit.receipt(&tx, &command)? {
        tx.commit().map_err(sql_error)?;
        return Ok(revision);
    }
    if work.revision != edit.expected || edit.expected >= MAX_REVISION {
        return Err("REVISION_CONFLICT".into());
    }
    let now = ids::now_ms().max(work.updated_at).max(chapter.updated_at);
    let revision = manuscripts::set_text(&tx, &work, chapter, edit.text, now)?;
    let (mut forward, mut inverse) = splice(&chapter.text, edit.text);
    let mut result = json!({"document_id":work.document_id,"revision":revision});
    if let Some(id) = edit.chapter {
        result["chapter_id"] = json!(id);
        for value in [&mut forward, &mut inverse] {
            value["chapter_id"] = json!(id);
            value["block_id"] = json!(&chapter.block_id);
        }
    }
    command.commit(
        tx,
        &work,
        now,
        Effect {
            result,
            forward,
            inverse,
            group: ids::new_id()?,
        },
    )?;
    Ok(revision)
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
