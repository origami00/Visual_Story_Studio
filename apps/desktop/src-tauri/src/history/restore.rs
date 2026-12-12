use super::{CONFLICT, INVALID, NOT_FOUND, read};
use crate::{
    checkpoints, ids,
    manuscripts::{self, Work},
    save::{self, Command, Effect, sql_error},
    snapshots::{self, Capture},
};
use rusqlite::{Connection, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ResolveMode {
    Recover,
    Disk,
    Copy,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ResolveDraft {
    pub document_id: String,
    pub chapter_id: String,
    pub expected_revision: i64,
    pub checkpoint_id: String,
    pub hash: String,
    pub action: ResolveMode,
    pub command_id: String,
}

pub(crate) struct Restore<'a> {
    pub document: &'a str,
    pub chapter: &'a str,
    pub expected: i64,
    pub id: &'a str,
    pub preview: &'a str,
    pub command: &'a str,
}

fn current(work: &Work, expected: i64) -> Result<(), String> {
    if work.revision != expected || !(1..serde_jcs::MAX_SAFE_INTEGER as i64).contains(&expected) {
        return Err(CONFLICT.into());
    }
    Ok(())
}

fn replay_body(
    tx: &Transaction<'_>,
    project: &str,
    work: &Work,
    chapter: &str,
    expected: i64,
    origin: &str,
    reply: &Value,
) -> Result<String, String> {
    if !(1..serde_jcs::MAX_SAFE_INTEGER as i64).contains(&expected) || work.revision < expected + 1
    {
        return Err(CONFLICT.into());
    }
    if reply["revision"] != expected + 1
        || reply["document_id"] != work.document_id
        || reply["chapter_id"] != chapter
        || reply["source_id"] != origin
    {
        return Err(INVALID.into());
    }
    let post = reply["post_restore"].as_str().ok_or(INVALID)?;
    let pre = reply["pre_restore"].as_str().ok_or(INVALID)?;
    snapshots::preview(tx, project, work, chapter, pre)?;
    let restored = snapshots::preview(tx, project, work, chapter, post)?;
    if work.revision == expected + 1 && restored != save::selected(work, Some(chapter))?.text {
        return Err(CONFLICT.into());
    }
    Ok(restored)
}

/// Never replay the rest of the Document aggregate. The verified historical
/// body is applied to one live placement; the current structure stays in place.
fn apply(
    tx: Transaction<'_>,
    cmd: Command<'_>,
    project: &str,
    before: &Work,
    chapter: &str,
    origin: &str,
    text: &str,
) -> Result<Work, String> {
    let item = save::selected(before, Some(chapter))?;
    let now = ids::now_ms().max(before.updated_at).max(item.updated_at);
    let from_draft = origin.starts_with("draft:");
    let pre = snapshots::append(
        &tx,
        project,
        before,
        cmd.transaction(),
        now,
        Capture {
            chapter,
            kind: "pre_restore",
            category: "pre_restore",
            name: "恢复前的正文",
            note: "",
            origin: Some(origin),
        },
    )?;
    let (mut forward, inverse) = save::changes(item, text);
    let revision = manuscripts::set_text(&tx, before, item, text, now)?;
    let after = manuscripts::get(&tx, project, &before.document_id)?;
    let updated = save::selected(&after, Some(chapter))?;
    if after.id != before.id
        || revision != before.revision + 1
        || after.revision != revision
        || updated.text != text
        || updated.block_id != item.block_id
        || updated.section_id != item.section_id
    {
        return Err(CONFLICT.into());
    }
    let post = snapshots::append(
        &tx,
        project,
        &after,
        cmd.transaction(),
        now,
        Capture {
            chapter,
            kind: "post_restore",
            category: "post_restore",
            name: if from_draft {
                "已找回未保存草稿"
            } else {
                "已恢复历史正文"
            },
            note: "",
            origin: Some(origin),
        },
    )?;
    forward["source_id"] = json!(origin);
    cmd.commit(
        tx,
        &after,
        now,
        Effect {
            group: ids::new_id()?,
            forward,
            inverse,
            result: json!({"document_id":after.document_id,"chapter_id":chapter,"revision":revision,
                      "source_id":origin,"pre_restore":pre,"post_restore":post}),
        },
    )?;
    Ok(after)
}

pub(crate) fn restore_version(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: Restore<'_>,
) -> Result<Work, String> {
    let Restore {
        document,
        chapter,
        expected,
        id,
        preview,
        command,
    } = request;
    let cmd = Command::new(
        project,
        actor,
        command,
        "history.restore",
        json!({
            "document_id":document,"chapter_id":chapter,"expected_revision":expected,
            "source_id":id,"preview_sha256":format!("{:x}",Sha256::digest(preview.as_bytes())),
        }),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let before = manuscripts::get(&tx, project, document)?;
    if let Some(reply) = cmd.replay(&tx)? {
        // A delayed duplicate verifies the original result but returns the live
        // document, never replaying an obsolete editor buffer over newer text.
        if replay_body(&tx, project, &before, chapter, expected, id, &reply)? != preview {
            return Err(CONFLICT.into());
        }
        tx.commit().map_err(sql_error)?;
        return Ok(before);
    }
    current(&before, expected)?;
    save::selected(&before, Some(chapter))?;
    if !checkpoints::pending(&tx, project, actor, &before)?.is_empty() {
        return Err("请先处理这部作品的未保存草稿。".into());
    }
    // UI text is a confirmation, never a source of authority.
    let text = read(&tx, project, actor, &before, chapter, id)?;
    if text != preview {
        return Err(CONFLICT.into());
    }
    apply(tx, cmd, project, &before, chapter, id, &text)
}

pub(crate) fn resolve_draft(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: &ResolveDraft,
) -> Result<Work, String> {
    let chapter = &request.chapter_id;
    let expected = request.expected_revision;
    let recover = request.action == ResolveMode::Recover;
    let kind = match request.action {
        ResolveMode::Recover => "draft.recover",
        ResolveMode::Disk => "draft.disk",
        ResolveMode::Copy => "draft.copy",
    };
    let cmd = Command::new(
        project,
        actor,
        &request.command_id,
        kind,
        json!({
            "document_id":request.document_id,"chapter_id":chapter,"expected_revision":expected,
            "checkpoint_id":request.checkpoint_id,"buffer_hash":request.hash,
        }),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let work = manuscripts::get(&tx, project, &request.document_id)?;
    let origin = format!("draft:{}", request.checkpoint_id);
    if let Some(reply) = cmd.replay(&tx)? {
        if recover {
            replay_body(&tx, project, &work, chapter, expected, &origin, &reply)?;
        } else if work.revision != expected
            || reply["base_revision"] != expected
            || reply["chapter_id"] != *chapter
            || reply["checkpoint_id"] != request.checkpoint_id
            || reply["document_id"] != work.document_id
        {
            return Err(CONFLICT.into());
        }
        tx.commit().map_err(sql_error)?;
        return Ok(work);
    }
    if work.revision != expected {
        return Err(CONFLICT.into());
    }
    let draft = checkpoints::pending(&tx, project, actor, &work)?
        .into_iter()
        .find(|d| {
            d.id == request.checkpoint_id && d.chapter_id == *chapter && d.hash == request.hash
        })
        .ok_or(NOT_FOUND)?;
    let now = ids::now_ms().max(work.updated_at);
    checkpoints::resolve(&tx, project, &draft, cmd.transaction(), now, recover)?;
    if recover {
        current(&work, expected)?;
        return apply(tx, cmd, project, &work, chapter, &origin, &draft.text);
    }
    cmd.commit(tx,&work,now,Effect{
        result:json!({"document_id":work.document_id,"chapter_id":chapter,"base_revision":expected,"checkpoint_id":draft.id}),
        forward:json!({"chapter_id":chapter,"checkpoint_id":draft.id,"choice":request.action,"buffer_hash":draft.hash}),
        inverse:json!({"preserve_checkpoint":true}), group:ids::new_id()?,
    })?;
    Ok(work)
}
