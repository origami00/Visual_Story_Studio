//! Development-only storage for uncommitted chapter text in D10 SaveCheckpoint.
use crate::{
    ids,
    manuscripts::{self, Chapter, Work},
    save::{self, Command, Edit, Effect, require_one, sql_error},
};
use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const ENVIRONMENT: &str = "development";
const SCHEMA: &str = "vss.chapter-draft.v1";
const KIND: &str = "checkpoint.stage";
const MAX_REVISION: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;
const INVALID_BUFFER: &str =
    "恢复草稿完整性校验失败，原记录已保留。请备份完整项目目录后再检查恢复记录。";
const CONFLICT: &str = "REVISION_CONFLICT";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Draft {
    pub id: String,
    pub document_id: String,
    pub chapter_id: String,
    pub text: String,
    pub base_revision: i64,
    pub created_at: i64,
    pub hash: String,
    pub can_restore: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Buffer<T> {
    schema: T,
    project_id: T,
    work_id: T,
    document_id: T,
    chapter_id: T,
    block_id: T,
    actor_id: T,
    base_revision: i64,
    base_block_revision: i64,
    base_text_hash: T,
    text: T,
}

impl Buffer<String> {
    fn matches_base(&self, work: &Work, chapter: &Chapter) -> bool {
        self.base_revision == work.revision
            && self.chapter_id == chapter.id
            && self.block_id == chapter.block_id
            && self.base_block_revision == chapter.block_revision
            && self.base_text_hash == digest(&chapter.text)
    }
}

struct Checkpoint {
    id: String,
    hash: String,
    created_at: i64,
    buffer: Buffer<String>,
}

fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

// Use the existing scoped uniqueness constraint to give each chapter one active
// slot. Terminal transitions release the slot. Command receipts track each UUID.
fn active_key(chapter: &str) -> String {
    format!("{KIND}:{chapter}")
}

fn available(
    db: &Connection,
    project: &str,
    work: &Work,
    key: Option<&str>,
) -> Result<Vec<Checkpoint>, String> {
    const SELECT: &str =
        "SELECT c.id, c.buffer_hash, c.base_revision, c.updated_at, c.buffer_json,
                c.payload_schema_version, c.idempotency_key,
                (s.document_id IS c.entity_id AND s.variant_id IS NULL AND s.status='closed') IS TRUE
         FROM save_checkpoints c
         LEFT JOIN edit_sessions s
           ON s.id=c.session_id AND s.project_id=c.project_id
              AND s.environment_id=c.environment_id
         WHERE c.environment_id=?1 AND c.project_id=?2 AND c.entity_type='document'
           AND c.entity_id=?3 AND c.status='available'";
    let scope = if key.is_some() {
        "AND c.idempotency_key=?4"
    } else {
        "ORDER BY c.updated_at DESC, c.id"
    };
    let mut query = db
        .prepare_cached(&format!("{SELECT} {scope}"))
        .map_err(sql_error)?;
    let mut rows = match key {
        Some(key) => query.query(params![ENVIRONMENT, project, work.document_id, key]),
        None => query.query(params![ENVIRONMENT, project, work.document_id]),
    }
    .map_err(sql_error)?;
    let mut checkpoints = Vec::new();
    while let Some(row) = rows.next().map_err(sql_error)? {
        let id: String = row.get(0).map_err(sql_error)?;
        let hash: String = row.get(1).map_err(sql_error)?;
        let base_revision: i64 = row.get(2).map_err(sql_error)?;
        let created_at = row.get(3).map_err(sql_error)?;
        let raw: Option<String> = row.get(4).map_err(sql_error)?;
        let payload_schema: i64 = row.get(5).map_err(sql_error)?;
        let stored_key: Option<String> = row.get(6).map_err(sql_error)?;
        let session_matches: bool = row.get(7).map_err(sql_error)?;
        let raw = raw.ok_or(INVALID_BUFFER)?;
        if payload_schema != 1
            || !session_matches
            || !ids::valid_id(&id)
            || !raw.starts_with('{')
            || hash != digest(&raw)
        {
            return Err(INVALID_BUFFER.into());
        }
        let buffer: Buffer<String> = serde_json::from_str(&raw).map_err(|_| INVALID_BUFFER)?;
        if buffer.schema != SCHEMA
            || buffer.project_id != project
            || buffer.work_id != work.id
            || buffer.document_id != work.document_id
            || !ids::valid_id(&buffer.chapter_id)
            || !work
                .chapters
                .iter()
                .any(|chapter| chapter.id == buffer.chapter_id)
            || !ids::valid_id(&buffer.block_id)
            || !ids::valid_id(&buffer.actor_id)
            || buffer.base_revision != base_revision
            || !(1..=MAX_REVISION).contains(&base_revision)
            || !(1..=base_revision).contains(&buffer.base_block_revision)
            || !valid_hash(&buffer.base_text_hash)
            || stored_key.as_deref() != Some(active_key(&buffer.chapter_id).as_str())
        {
            return Err(INVALID_BUFFER.into());
        }
        checkpoints.push(Checkpoint {
            id,
            hash,
            created_at,
            buffer,
        });
    }
    Ok(checkpoints)
}

fn expire(
    tx: &Transaction<'_>,
    project: &str,
    previous: &Checkpoint,
    now: i64,
    reason: &str,
) -> Result<(), String> {
    let buffer = &previous.buffer;
    let summary = json!({
        "schema": "vss.chapter-draft-summary.v1",
        "reason": reason,
        "project_id": project,
        "work_id": buffer.work_id,
        "document_id": buffer.document_id,
        "chapter_id": buffer.chapter_id,
        "block_id": buffer.block_id,
        "actor_id": buffer.actor_id,
        "base_revision": buffer.base_revision,
        "base_block_revision": buffer.base_block_revision,
        "prior_buffer_hash": previous.hash,
    })
    .to_string();
    require_one(tx.execute(
        "UPDATE save_checkpoints
         SET status='expired', buffer_json=?1, buffer_hash=?2,
             updated_at=max(updated_at,?3), idempotency_key=NULL
         WHERE id=?4 AND environment_id=?5 AND project_id=?6
           AND status='available' AND buffer_hash=?7",
        params![
            summary,
            digest(&summary),
            now,
            previous.id,
            ENVIRONMENT,
            project,
            previous.hash
        ],
    ))
}

pub(crate) fn stage(
    db: &mut Connection,
    project: &str,
    actor: &str,
    edit: Edit<'_>,
) -> Result<(), String> {
    let chapter_id = edit.chapter.ok_or("COMMAND_INVALID")?;
    if !ids::valid_id(edit.document)
        || !ids::valid_id(chapter_id)
        || !(1..=MAX_REVISION).contains(&edit.expected)
    {
        return Err("COMMAND_INVALID".into());
    }

    let command = Command::new(
        project,
        actor,
        edit.command,
        KIND,
        json!({
            "document_id": edit.document,
            "chapter_id": chapter_id,
            "base_revision": edit.expected,
            "text_hash": digest(edit.text),
        }),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    if let Some(receipt) = command.replay(&tx)? {
        let valid_checkpoint = match receipt.get("checkpoint_id") {
            Some(Value::Null) => true,
            // An old stage may legitimately be superseded or retired. Its
            // physical checkpoint and original binding must still exist.
            Some(Value::String(id)) => ids::valid_id(id) && tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM save_checkpoints c JOIN edit_sessions s ON s.id=c.session_id
                 AND s.document_id=c.entity_id AND c.environment_id=s.environment_id AND c.project_id=s.project_id
                 WHERE c.id=?1 AND c.environment_id=?2 AND c.project_id=?3 AND c.entity_type='document'
                 AND c.entity_id=?4 AND c.base_revision=?5 AND s.status='closed')",
                params![id,ENVIRONMENT,project,edit.document,edit.expected],|row|row.get::<_,bool>(0)
            ).map_err(sql_error)?,
            _ => false,
        };
        if receipt["document_id"].as_str() != Some(edit.document)
            || receipt["chapter_id"].as_str() != Some(chapter_id)
            || receipt["base_revision"].as_i64() != Some(edit.expected)
            || !valid_checkpoint
        {
            return Err("MIGRATION_SQL_FAILED".into());
        }
        return tx.commit().map_err(sql_error);
    }

    let work = manuscripts::get(&tx, project, edit.document)?;
    let chapter = save::selected(&work, Some(chapter_id))?;
    if work.revision != edit.expected {
        return Err(CONFLICT.into());
    }
    let key = active_key(chapter_id);
    let previous = available(&tx, project, &work, Some(&key))?.pop();
    if let Some(previous) = &previous {
        if previous.buffer.actor_id != actor {
            return Err("COMMAND_PERMISSION_DENIED".into());
        }
        if !previous.buffer.matches_base(&work, chapter) {
            return Err("这份恢复草稿基于不同的磁盘版本，请先处理恢复草稿。".into());
        }
    }

    let now = ids::now_ms().max(work.updated_at).max(chapter.updated_at);
    let changed = edit.text != chapter.text;
    let insert = changed && previous.is_none();
    if insert {
        command.start(&tx, &work, now)?;
    }
    let (checkpoint_id, disposition, hash) = if !changed {
        if let Some(previous) = &previous {
            expire(&tx, project, previous, now, "reverted")?;
            (Some(previous.id.clone()), "expired", None)
        } else {
            (None, "unchanged", None)
        }
    } else {
        let baseline = digest(&chapter.text);
        let raw = serde_json::to_string(&Buffer {
            schema: SCHEMA,
            project_id: project,
            work_id: &work.id,
            document_id: edit.document,
            chapter_id,
            block_id: &chapter.block_id,
            actor_id: actor,
            base_revision: work.revision,
            base_block_revision: chapter.block_revision,
            base_text_hash: &baseline,
            text: edit.text,
        })
        .map_err(|_| "COMMAND_INVALID")?;
        let hash = digest(&raw);
        let id = if let Some(previous) = &previous {
            require_one(tx.execute(
                "UPDATE save_checkpoints
                 SET buffer_json=?1, buffer_hash=?2, updated_at=max(updated_at,?3)
                 WHERE id=?4 AND environment_id=?5 AND project_id=?6
                   AND status='available' AND buffer_hash=?7",
                params![
                    raw,
                    hash,
                    now,
                    previous.id,
                    ENVIRONMENT,
                    project,
                    previous.hash
                ],
            ))?;
            previous.id.clone()
        } else {
            let id = ids::new_id()?;
            require_one(tx.execute(
                "INSERT INTO save_checkpoints
                    (id,environment_id,project_id,session_id,checkpoint_no,entity_type,
                     entity_id,base_revision,buffer_json,buffer_hash,idempotency_key,
                     created_at,updated_at)
                 VALUES (?1,?2,?3,?4,1,'document',?5,?6,?7,?8,?9,?10,?10)",
                params![
                    id,
                    ENVIRONMENT,
                    project,
                    command.session(),
                    work.document_id,
                    work.revision,
                    raw,
                    hash,
                    key,
                    now
                ],
            ))?;
            id
        };
        (Some(id), "available", Some(hash))
    };

    let effect = Effect {
        group: ids::new_id()?,
        result: json!({
            "document_id": work.document_id,
            "chapter_id": chapter_id,
            "checkpoint_id": checkpoint_id,
            "base_revision": work.revision,
        }),
        forward: json!({
            "chapter_id": chapter_id,
            "checkpoint_id": checkpoint_id,
            "base_revision": work.revision,
            "status": disposition,
            "buffer_hash": hash,
        }),
        inverse: json!({
            "chapter_id": chapter_id,
            "checkpoint_id": previous.as_ref().map(|row| &row.id),
            "base_revision": work.revision,
            "buffer_hash": previous.as_ref().map(|row| &row.hash),
        }),
    };
    if insert {
        command.finish(tx, &work, now, effect)
    } else {
        command.commit(tx, &work, now, effect)
    }
}

pub(crate) fn pending(
    db: &Connection,
    project: &str,
    actor: &str,
    work: &Work,
) -> Result<Vec<Draft>, String> {
    let checkpoints = available(db, project, work, None)?;
    checkpoints
        .into_iter()
        .map(|checkpoint| {
            let Checkpoint {
                id,
                hash,
                created_at,
                buffer,
            } = checkpoint;
            if buffer.actor_id != actor {return Err("COMMAND_PERMISSION_DENIED".into());}
            let linked:bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM edit_operations o JOIN command_receipts r
                 ON r.command_id=o.command_id AND r.operation_id=o.id AND r.project_id=o.project_id
                 AND r.environment_id=o.environment_id AND r.transaction_id=o.transaction_id
                 AND r.session_id=o.session_id AND r.operation_group_id=o.operation_group_id
                 JOIN edit_sessions s ON s.id=o.session_id AND s.status='closed' AND s.document_id=o.target_id
                 WHERE o.environment_id=?1 AND o.project_id=?2 AND o.target_type='document' AND o.target_id=?3
                 AND o.operation_type='checkpoint.stage' AND r.command_type=o.operation_type
                 AND json_extract(r.result_json,'$.checkpoint_id')=?4
                 AND json_extract(r.result_json,'$.chapter_id')=?5
                 AND json_extract(o.operation_data_json,'$.buffer_hash')=?6)",
                params![ENVIRONMENT,project,work.document_id,id,buffer.chapter_id,hash],
                |row|row.get(0)).map_err(sql_error)?;
            let can_restore = linked && work.revision < MAX_REVISION
                && save::selected(work, Some(&buffer.chapter_id))
                    .is_ok_and(|chapter| buffer.matches_base(work, chapter));
            Ok(Draft {
                id,
                document_id: work.document_id.clone(),
                chapter_id: buffer.chapter_id,
                text: buffer.text,
                base_revision: buffer.base_revision,
                created_at,
                hash,
                can_restore,
            })
        })
        .collect()
}

// The caller has committed the replacement text to its transaction, and passes
// the pre-write Work as the baseline. An older baseline stays available for
// explicit resolution, including buffers for unaffected chapters.
pub(crate) fn retire(
    tx: &Transaction<'_>,
    project: &str,
    actor: &str,
    work: &Work,
    chapter: &str,
    now: i64,
) -> Result<(), String> {
    let selected = save::selected(work, Some(chapter))?;
    let key = active_key(chapter);
    if let Some(previous) = available(tx, project, work, Some(&key))?.pop()
        && previous.buffer.actor_id == actor
        && previous.buffer.matches_base(work, selected)
    {
        expire(tx, project, &previous, now, "saved")?;
    }
    Ok(())
}

// The draft is selected by pending() in the same transaction as the caller's
// recovery command. Any failed write rolls back this state change as well.
pub(crate) fn resolve(
    tx: &Transaction<'_>,
    project: &str,
    draft: &Draft,
    transaction: &str,
    now: i64,
    recovered: bool,
) -> Result<(), String> {
    if recovered && !draft.can_restore {
        return Err(CONFLICT.into());
    }
    if !ids::valid_id(transaction) {
        return Err("COMMAND_INVALID".into());
    }
    let status = if recovered { "consumed" } else { "discarded" };
    let changes = tx
        .execute(
            "UPDATE save_checkpoints
             SET status=?1, consumed_at=CASE WHEN ?1='consumed' THEN max(updated_at,?2) END,
                 updated_at=max(updated_at,?2), recovery_transaction_id=?3, idempotency_key=NULL
             WHERE id=?4 AND environment_id=?5 AND project_id=?6 AND entity_type='document'
               AND status='available' AND buffer_hash=?7 AND idempotency_key=?8
               AND base_revision=?9",
            params![
                status,
                now,
                recovered.then_some(transaction),
                draft.id,
                ENVIRONMENT,
                project,
                draft.hash,
                active_key(&draft.chapter_id),
                draft.base_revision,
            ],
        )
        .map_err(sql_error)?;
    if changes != 1 {
        return Err(CONFLICT.into());
    }
    Ok(())
}
