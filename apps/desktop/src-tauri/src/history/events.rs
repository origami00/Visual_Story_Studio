//! Project the existing operation log into a chapter timeline without copying
//! the work per edit. The document revision, not a title or clock, orders edits.
//! A preview reverses only deltas of this placement. At a split/merge boundary
//! it follows the retained block, never the text of a different chapter.
use super::{HistoryEntry, INVALID, NOT_FOUND};
use crate::business_api::batch::{AppliedBatch, EditSpan, present_span};
use crate::{
    ids,
    manuscripts::Work,
    save::sql_error,
    structure_undo::{
        seal::Seal,
        state::{self, Placement, State},
    },
};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

const EVENTS: &str = "SELECT o.id,o.operation_type,o.created_at,
            json_extract(r.result_json,'$.revision') AS rev,
            json_extract(r.result_json,'$.chapter_id'),
            json_extract(r.result_json,'$.selected_id'), o.operation_group_id, r.result_json, o.source, o.command_id, o.transaction_id, r.request_hash,
            json_extract(r.result_json,'$.post_restore')
     FROM edit_operations o
     JOIN command_receipts r ON r.project_id=o.project_id AND r.environment_id=o.environment_id
        AND r.command_id=o.command_id AND r.operation_id=o.id AND r.command_type=o.operation_type
        AND r.operation_group_id=o.operation_group_id AND r.transaction_id=o.transaction_id
        AND r.session_id=o.session_id AND r.completed_at=o.created_at AND r.result_schema_version=1
     JOIN edit_sessions s ON s.id=o.session_id AND s.project_id=o.project_id
        AND s.environment_id=o.environment_id AND s.document_id=o.target_id AND s.status='closed'
        AND s.variant_id IS NULL AND s.editor_type='novel'
     WHERE o.environment_id='development' AND o.project_id=?1
       AND o.target_type='document' AND o.target_id=?2 AND o.sequence_no=1
       AND json_extract(r.result_json,'$.document_id')=?2 AND rev IS NOT NULL
     ORDER BY rev DESC";

#[derive(Deserialize)]
struct Delta {
    offset_bytes: usize,
    delete_bytes: usize,
    insert: String,
    chapter_id: Option<String>,
    block_id: Option<String>,
    block_revision: Option<i64>,
    sha256: Option<String>,
    chars: Option<usize>,
    batch: Option<Value>,
    #[serde(rename = "editSpan", default, deserialize_with = "present_span")]
    span: Option<EditSpan>,
}

impl Delta {
    fn check(&self, position: &Placement, chars: usize, body: Option<&str>) -> Result<(), String> {
        // Batch one had no chapter key. Its only legal target is the sole
        // unsectioned standalone item before the first structural event.
        match (&self.chapter_id, &self.block_id) {
            (Some(item), Some(block))
                if item == &position.item_id && block == &position.block_id => {}
            (None, None) if position.section_id.is_none() => (),
            _ => return Err(INVALID.into()),
        }
        match (&self.sha256, self.block_revision, self.chars) {
            (None, None, None) => Ok(()), // v1/v2 byte splices
            (Some(hash), Some(rev), Some(count))
                if rev == position.block_revision
                    && chars == count
                    && hash.len() == 64
                    && body
                        .is_none_or(|s| format!("{:x}", Sha256::digest(s.as_bytes())) == *hash) =>
            {
                Ok(())
            }
            _ => Err(INVALID.into()),
        }
    }
}

struct Cursor {
    chapter: String,
    chars: usize,
    // The last inverse hash must equal this edit's forward hash. Hash the
    // actual chapter at the ends of each segment, not once per keystroke.
    expected_hash: Option<String>,
    // Listing only needs counts. Allocate and mutate a String for a preview.
    text: Option<String>,
    entries: Vec<HistoryEntry>,
}

impl Cursor {
    fn verify_boundary(&self) -> Result<(), String> {
        if let (Some(hash), Some(body)) = (&self.expected_hash, &self.text)
            && format!("{:x}", Sha256::digest(body.as_bytes())) != *hash
        {
            return Err(INVALID.into());
        }
        Ok(())
    }
    fn record(
        &mut self,
        id: &str,
        kind: &str,
        name: &str,
        state: &State,
        now: i64,
        source: &str,
    ) -> Result<(), String> {
        self.entries.push(HistoryEntry {
            id: format!("op:{id}"),
            kind: kind.into(),
            name: name.into(),
            note: String::new(),
            chapter_title: state.chapter(&self.chapter)?.title.clone(),
            source: source.into(),
            created_at: now,
            revision: state.revision,
            chars: self.chars,
        });
        Ok(())
    }

    fn undo_text(
        &mut self,
        chapter: &mut Placement,
        a: &Delta,
        b: &Delta,
        target: bool,
    ) -> Result<(), String> {
        if chapter.archived
            || chapter.block_revision <= 1
            || a.offset_bytes != b.offset_bytes
            || a.insert.len() != b.delete_bytes
            || a.delete_bytes != b.insert.len()
        {
            return Err(INVALID.into());
        }
        if self.chapter != chapter.item_id {
            chapter.block_revision -= 1;
            return Ok(());
        }
        if a.sha256.is_some() != b.sha256.is_some() {
            return Err(INVALID.into());
        }
        if let Some(hash) = &self.expected_hash {
            if let Some(next) = &a.sha256 {
                if next != hash {
                    return Err(INVALID.into());
                }
            } else {
                self.verify_boundary()?;
            }
        }
        a.check(
            chapter,
            self.chars,
            self.text
                .as_deref()
                .filter(|_| target || self.expected_hash.is_none()),
        )?;
        self.expected_hash = b.sha256.clone();
        let start = b.offset_bytes;
        let end = start.checked_add(b.delete_bytes).ok_or(INVALID)?;
        if let Some(text) = &mut self.text {
            if text.get(start..end) != Some(a.insert.as_str()) {
                return Err(INVALID.into());
            }
            if !target {
                text.replace_range(start..end, &b.insert);
            }
        }
        self.chars = self
            .chars
            .checked_sub(a.insert.chars().count())
            .and_then(|n| n.checked_add(b.insert.chars().count()))
            .ok_or(INVALID)?;
        chapter.block_revision -= 1;
        b.check(chapter, self.chars, None)
    }

    fn prior_block(
        &mut self,
        db: &Connection,
        document: &str,
        current: &Placement,
        before: &Placement,
        group: &str,
        seal: Option<&Seal>,
    ) -> Result<(), String> {
        if current.block_id != before.block_id {
            self.verify_boundary()?;
            self.expected_hash = None;
            // The block is no longer placed. Require an actual lineage edge,
            // including for the extra source placement of an undone merge.
            let retained:bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM content_block_relations r
                   JOIN content_blocks b ON b.id=r.target_block_id AND b.owner_document_id=?1
                   WHERE r.target_block_id=?3 AND r.operation_group_id=?4
                   AND r.relation_type IN ('merged_from','split_from')
                   AND (r.source_block_id=?2 OR (r.relation_type='split_from' AND EXISTS(
                     SELECT 1 FROM content_block_relations m
                     JOIN content_blocks parent ON parent.id=m.target_block_id AND parent.owner_document_id=?1
                     WHERE m.source_block_id=?2 AND m.target_block_id=r.source_block_id
                     AND m.relation_type='merged_from'))))
                   AND NOT EXISTS(SELECT 1 FROM document_items WHERE standalone_content_block_id=?2)",
                params![document,before.block_id,current.block_id,group], |row|row.get(0)
            ).map_err(sql_error)?;
            if !retained {
                return Err(INVALID.into());
            }
            let body = state::text(db, document, before)?;
            if let Some(proof) = seal {
                proof.verify_body(&before.block_id, &body)?;
            }
            self.chars = body.chars().count();
            if self.text.is_some() {
                self.text = Some(body);
            }
        } else if current.block_revision != before.block_revision {
            return Err(INVALID.into());
        }
        Ok(())
    }
}

fn structural_name(kind: &str) -> Result<&'static str, String> {
    Ok(match kind {
        "chapter.create" => "新建章节",
        "chapter.rename" => "重命名章节",
        "chapter.move" => "移动章节",
        "chapter.split" => "拆分章节",
        "chapter.merge" => "合并章节",
        "chapter.archive" => "移入回收站",
        "chapter.restore" => "从回收站恢复",
        "chapter.undo" => "撤销章节操作",
        "chapter.redo" => "重做章节操作",
        _ => return Err(INVALID.into()),
    })
}

fn decode<T: serde::de::DeserializeOwned>(raw: &str) -> Result<T, String> {
    if !raw.trim_start().starts_with('{') {
        return Err(INVALID.into());
    }
    serde_json::from_str(raw).map_err(|_| INVALID.into())
}

struct Preview<'a> {
    operation: &'a str,
    actor: &'a str,
}

// A legacy structural action can precede our per-operation seal. When it
// presents a previously edited block, prove the body against the most recent
// save receipt for that placement, not just the shape of the retained block.
fn legacy_text(
    db: &Connection,
    project: &str,
    actor: &str,
    state: &State,
    chapter: &str,
    text: &str,
    current_save: Option<&rusqlite::Row<'_>>,
) -> Result<(), String> {
    if state.chapter(chapter)?.block_revision == 1 {
        return Ok(());
    }
    // At an ordinary save the strictly contiguous EVENTS cursor already
    // joined the exact receipt for this document revision. Looking up the
    // latest save again sorts the whole receipt history for every edit.
    // Reuse only its immutable metadata, never a prior verification verdict.
    // Structural boundaries and restores still discover/prove their retained
    // body through the original lookup and protected checkpoint path.
    let (kind, command, digest, revision, post): (String, String, String, i64, Option<String>) =
        if let Some(row) = current_save {
            (
                row.get(1).map_err(|_| INVALID)?,
                row.get(9).map_err(|_| INVALID)?,
                row.get(11).map_err(|_| INVALID)?,
                row.get(3).map_err(|_| INVALID)?,
                row.get(12).map_err(|_| INVALID)?,
            )
        } else {
            db.query_row(
        "SELECT r.command_type,r.command_id,r.request_hash,json_extract(result_json,'$.revision') AS rev,
           json_extract(result_json,'$.post_restore') FROM command_receipts r
           WHERE r.environment_id='development' AND r.project_id=?1
           AND json_extract(result_json,'$.document_id')=?2 AND rev<=?3
           AND (r.command_type='document.save' OR (r.command_type IN ('chapter.save','history.restore','draft.recover')
             AND json_extract(result_json,'$.chapter_id')=?4))
           ORDER BY rev DESC LIMIT 1",
        params![project,state.document_id,state.revision,chapter],
        |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))
    ).map_err(|_|INVALID)?
        };
    if revision <= 1 {
        return Err(INVALID.into());
    }
    if let Some(id) = post {
        let work = crate::manuscripts::get(db, project, &state.document_id)?;
        if crate::snapshots::preview(db, project, &work, chapter, &id)? != text {
            return Err(INVALID.into());
        }
        return Ok(());
    }
    crate::save::Edit {
        document: &state.document_id,
        chapter: (kind != "document.save").then_some(chapter),
        expected: revision - 1,
        text,
        command: &command,
    }
    .verify_digest(project, actor, &digest)
}

fn valid_reversal(trace: &Value) -> bool {
    match (
        trace.get("reverts_batch_id"),
        trace.get("reverts_selection_fingerprint"),
    ) {
        (None, None) => true,
        (Some(Value::String(id)), Some(Value::String(hash))) => {
            ids::valid_id(id)
                && trace["batch_id"].as_str() != Some(id)
                && hash.len() == 64
                && hash
                    .bytes()
                    .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
        }
        _ => false,
    }
}

fn walk(
    db: &Connection,
    project: &str,
    work: &Work,
    chapter: &str,
    target: Option<Preview<'_>>,
    verify: Option<&str>,
    shared: Option<&crate::writing_activity::payloads::Payloads<'_>>,
) -> Result<Cursor, String> {
    let item = work
        .chapters
        .iter()
        .find(|c| c.id == chapter)
        .ok_or(NOT_FOUND)?;
    let mut cursor = Cursor {
        chapter: chapter.into(),
        expected_hash: None,
        chars: item.text.chars().count(),
        text: (target.is_some() || verify.is_some()).then(|| item.text.clone()),
        entries: Vec::new(),
    };
    let mut state = State::from_work(work)?;
    // Sort the compact receipt metadata first. Payloads can be hundreds of
    // KiB; do not materialize every structural JSON blob for a recent preview.
    let mut payload = db
        .prepare_cached(
            "SELECT operation_data_json, inverse_data_json FROM edit_operations WHERE id=?1",
        )
        .map_err(sql_error)?;
    let mut statement = db.prepare_cached(EVENTS).map_err(sql_error)?;
    let mut rows = statement
        .query(params![project, work.document_id])
        .map_err(sql_error)?;
    while let Some(row) = rows.next().map_err(sql_error)? {
        let id: String = row.get(0).map_err(sql_error)?;
        let kind: String = row.get(1).map_err(sql_error)?;
        let now: i64 = row.get(2).map_err(sql_error)?;
        let revision: i64 = row.get(3).map_err(sql_error)?;
        let addressed: Option<String> = row.get(4).map_err(sql_error)?;
        let selected: Option<String> = row.get(5).map_err(sql_error)?;
        if revision != state.revision || revision <= 1 || !ids::valid_id(&id) || now < 0 {
            return Err(INVALID.into());
        }
        let requested = target.as_ref().is_some_and(|q| q.operation == id);
        let local;
        let cached;
        let (forward, inverse) = if let Some(shared) = shared {
            cached = shared.read(db, project, &work.document_id, &id)?;
            cached.as_ref()
        } else {
            local = payload
                .query_row([&id], |item| {
                    Ok((item.get::<_, String>(0)?, item.get::<_, String>(1)?))
                })
                .map_err(sql_error)?;
            &local
        };
        if kind == "document.rename" {
            let a: Value = decode(forward)?;
            let b: Value = decode(inverse)?;
            if addressed.is_some()
                || selected.is_some()
                || a["origin"].as_str() != Some("desktop_cli")
                || b["origin"].as_str() != Some("desktop_cli")
                || !a["actor_id"].as_str().is_some_and(ids::valid_id)
                || a["actor_id"] != b["actor_id"]
                || a["legacy_block_id"] != b["legacy_block_id"]
                || a["title"].as_str().is_none()
                || b["title"].as_str().is_none()
                || a["revision"].as_i64() != Some(revision)
                || b["revision"].as_i64() != Some(revision - 1)
            {
                return Err(INVALID.into());
            }
            if requested {
                return Err(NOT_FOUND.into());
            }
            match state.chapters.as_mut_slice() {
                [chapter] if chapter.section_id.is_none() => {
                    if a["legacy_block_id"].as_str() != Some(chapter.block_id.as_str())
                        || chapter.block_revision != state.revision
                    {
                        return Err(INVALID.into());
                    }
                    chapter.block_revision -= 1;
                }
                _ if a["legacy_block_id"].is_null() => (),
                _ => return Err(INVALID.into()),
            }
            state.revision -= 1;
            continue;
        }
        if matches!(
            kind.as_str(),
            "document.save"
                | "chapter.save"
                | "history.restore"
                | "draft.recover"
                | "history.merge"
        ) {
            let a: Delta = decode(forward)?;
            let b: Delta = decode(inverse)?;
            let batch_record = match (&a.batch, &b.batch) {
                (None, None) if a.span.is_none() && b.span.is_none() => None,
                (Some(positive), Some(negative)) => {
                    let sealed: Value = decode(&row.get::<_, String>(7).map_err(sql_error)?)?;
                    let linked = match (&a.span, &b.span, sealed.get("editSpan")) {
                        (None, None, None) => true,
                        (Some(span), Some(reverse), Some(proof)) => {
                            span.valid()
                                && span.inverse() == *reverse
                                && serde_json::json!(span) == *proof
                        }
                        _ => false,
                    };
                    if !linked
                        || sealed["command_id"] != row.get::<_, String>(9).map_err(sql_error)?
                        || a.sha256.as_deref() != sealed["after_sha256"].as_str()
                        || b.sha256.as_deref() != sealed["before_sha256"].as_str()
                        || a.sha256.is_none()
                        || b.sha256.is_none()
                        || a.chapter_id != addressed
                        || b.chapter_id != addressed
                    {
                        return Err(INVALID.into());
                    }
                    let (a, b) = (positive, negative);
                    if a != b
                        || *a != sealed["batch"]
                        || kind != "chapter.save"
                        || row.get::<_, String>(8).map_err(sql_error)? != "system"
                        || a["origin"].as_str() != Some("desktop_cli")
                        || !valid_reversal(a)
                        || !a["actor_id"].as_str().is_some_and(ids::valid_id)
                        || !a["batch_id"].as_str().is_some_and(ids::valid_id)
                        || !a["plan_fingerprint"]
                            .as_str()
                            .is_some_and(|hash| hash.len() == 64)
                        || !a["selection_fingerprint"]
                            .as_str()
                            .is_some_and(|hash| hash.len() == 64)
                    {
                        return Err(INVALID.into());
                    }
                    Some(sealed)
                }
                _ => return Err(INVALID.into()),
            };
            let is_batch = batch_record.is_some();
            let at = match addressed.as_deref() {
                None if kind == "document.save"
                    && state.chapters.len() == 1
                    && state.chapters[0].section_id.is_none() =>
                {
                    0
                }
                Some(id) if kind != "document.save" => state.position(id)?,
                _ => return Err(INVALID.into()),
            };
            let relevant = state.chapters[at].item_id == chapter;
            // Restores are already represented by immutable pre/post checkpoints.
            let visible = relevant && kind.ends_with(".save");
            if visible && target.is_none() && verify.is_none() {
                let title = if is_batch
                    && a.batch
                        .as_ref()
                        .is_some_and(|t| t.get("reverts_batch_id").is_some())
                {
                    "Codex 批量撤销"
                } else if is_batch {
                    "Codex 批量修改"
                } else if a.delete_bytes >= 512 && a.insert.is_empty() {
                    "大段删除"
                } else if a.delete_bytes >= 512 {
                    "大段改写"
                } else if a.insert.len() >= 512 {
                    "大段新增"
                } else {
                    "正文编辑"
                };
                cursor.record(
                    &id,
                    "automatic",
                    title,
                    &state,
                    now,
                    if is_batch { "system" } else { "user" },
                )?;
            }
            if let Some(sealed) = &batch_record {
                if relevant && let Some(body) = cursor.text.as_deref() {
                    if let Some(expected) = verify.or_else(|| target.as_ref().map(|q| q.actor))
                        && sealed["batch"]["actor_id"] != expected
                    {
                        return Err(INVALID.into());
                    }
                    if let Some(span) = &a.span {
                        let transaction: String = row.get(10).map_err(sql_error)?;
                        let digest: String = row.get(11).map_err(sql_error)?;
                        span.verify(
                            db,
                            AppliedBatch {
                                project,
                                transaction: &transaction,
                                digest: &digest,
                                sealed,
                                after: body,
                                delta: (a.offset_bytes, &b.insert, &a.insert),
                            },
                        )?;
                    } else if format!("{:x}", Sha256::digest(body.as_bytes()))
                        != sealed["after_sha256"]
                    {
                        // Pre-span CLI history retains sealed before/after hashes.
                        return Err(INVALID.into());
                    }
                }
            } else if (requested && visible && a.sha256.is_none()) || (verify.is_some() && relevant)
            {
                legacy_text(
                    db,
                    project,
                    verify
                        .or_else(|| target.as_ref().map(|q| q.actor))
                        .ok_or(INVALID)?,
                    &state,
                    chapter,
                    cursor.text.as_deref().ok_or(INVALID)?,
                    visible.then_some(row),
                )?;
            }
            if verify.is_some() && relevant {
                // Mutable deltas must describe the canonical minimal splice.
                // Otherwise widening both directions over unchanged text would
                // preserve every body digest but falsely inflate writing totals.
                if let (Some(first_a), Some(first_b)) =
                    (a.insert.chars().next(), b.insert.chars().next())
                    && (first_a == first_b
                        || a.insert.chars().next_back() == b.insert.chars().next_back())
                {
                    return Err(INVALID.into());
                }
            }
            cursor.undo_text(&mut state.chapters[at], &a, &b, requested)?;
            if requested {
                return if visible {
                    Ok(cursor)
                } else {
                    Err(NOT_FOUND.into())
                };
            }
            state.revision -= 1;
        } else {
            let title = structural_name(&kind)?;
            let a: Value = decode(forward)?;
            let b: Value = decode(inverse)?;
            let affected = a["chapter_id"].as_str().ok_or(INVALID)?;
            if State::parse(&a)? != state
                || !ids::valid_id(affected)
                || a["action"]["kind"].as_str() != kind.strip_prefix("chapter.")
                || state.chapter(selected.as_deref().ok_or(INVALID)?)?.archived
            {
                return Err(INVALID.into());
            }
            let prior = State::parse(&b)?;
            let group: String = row.get(6).map_err(sql_error)?;
            if prior.document_id != work.document_id || prior.revision + 1 != revision {
                return Err(INVALID.into());
            }
            let mut display_source = "user";
            if a.get("cli").is_some() {
                let source: String = row.get(8).map_err(sql_error)?;
                let raw: String = row.get(7).map_err(sql_error)?;
                if source != "system"
                    || !crate::structure_undo::seal::cli_provenance(&kind, &a, &decode(&raw)?)
                {
                    return Err(INVALID.into());
                }
                display_source = "system";
            }
            let current = state.chapter(chapter)?;
            let old = prior.chapters.iter().find(|c| c.item_id == chapter);
            let involved = affected == chapter
                || old.is_none_or(|c| {
                    c.block_id != current.block_id
                        || c.title != current.title
                        || c.archived != current.archived
                });
            if involved && target.is_none() && verify.is_none() {
                cursor.record(&id, "structure", title, &state, now, display_source)?;
            }
            let seal = if requested || old.is_some_and(|p| p.block_id != current.block_id) {
                let raw: String = row.get(7).map_err(sql_error)?;
                Seal::read(&decode(&raw)?, &a, &b, &group)?
            } else {
                None
            };
            if requested {
                cursor.verify_boundary()?;
                if involved && let Some(proof) = seal.as_ref() {
                    proof.verify_body(&current.block_id, cursor.text.as_deref().ok_or(INVALID)?)?;
                } else if involved {
                    legacy_text(
                        db,
                        project,
                        target.as_ref().ok_or(INVALID)?.actor,
                        &state,
                        chapter,
                        cursor.text.as_deref().ok_or(INVALID)?,
                        None,
                    )?;
                }
                return if involved {
                    Ok(cursor)
                } else {
                    Err(NOT_FOUND.into())
                };
            }
            let Some(old) = old else {
                // Nothing can precede the creation of this stable placement.
                if !matches!(kind.as_str(), "chapter.create" | "chapter.split")
                    || selected.as_deref() != Some(chapter)
                {
                    return Err(INVALID.into());
                }
                return if target.is_none() {
                    Ok(cursor)
                } else {
                    Err(NOT_FOUND.into())
                };
            };
            cursor.prior_block(db, &work.document_id, current, old, &group, seal.as_ref())?;
            state = prior;
        }
    }
    cursor.verify_boundary()?;
    if state.revision != 1 {
        return Err(INVALID.into());
    }
    if target.is_some() {
        return Err(NOT_FOUND.into());
    }
    Ok(cursor)
}

pub(super) fn list(
    db: &Connection,
    project: &str,
    work: &Work,
    chapter: &str,
) -> Result<Vec<HistoryEntry>, String> {
    Ok(walk(db, project, work, chapter, None, None, None)?.entries)
}

pub(super) fn preview(
    db: &Connection,
    project: &str,
    actor: &str,
    work: &Work,
    chapter: &str,
    id: &str,
) -> Result<String, String> {
    if !ids::valid_id(id) {
        return Err(NOT_FOUND.into());
    }
    walk(
        db,
        project,
        work,
        chapter,
        Some(Preview {
            operation: id,
            actor,
        }),
        None,
        None,
    )?
    .text
    .ok_or_else(|| NOT_FOUND.into())
}

// Statistics never trust renderer-supplied text or mutable delta sizes alone.
// Reverse each retained placement from its live body and bind every save state
// to the immutable command digest (restores to their verified checkpoints).
pub(crate) fn activity(
    db: &Connection,
    project: &str,
    actor: &str,
    work: &Work,
    query: &crate::writing_activity::ActivityQuery,
) -> Result<Vec<crate::writing_activity::VerifiedOperation>, String> {
    // Native report() already owns its read transaction. Keep direct internal
    // callers on one snapshot too, without nesting or ending the caller's one.
    let snapshot = db
        .is_autocommit()
        .then(|| db.unchecked_transaction())
        .transpose()
        .map_err(sql_error)?;
    let db = snapshot.as_deref().unwrap_or(db);
    let shared = crate::writing_activity::payloads::Payloads::new(db, project, &work.document_id)?;
    for chapter in &work.chapters {
        walk(
            db,
            project,
            work,
            &chapter.id,
            None,
            Some(actor),
            Some(&shared),
        )?;
    }
    let mut statement = db.prepare_cached(EVENTS).map_err(sql_error)?;
    let mut rows = statement
        .query(params![project, work.document_id])
        .map_err(sql_error)?;
    let mut expected = work.revision;
    let mut operations = Vec::new();
    while let Some(row) = rows.next().map_err(sql_error)? {
        let revision: i64 = row.get(3).map_err(sql_error)?;
        if revision != expected || revision <= 1 {
            return Err(INVALID.into());
        }
        expected -= 1;
        let kind: String = row.get(1).map_err(sql_error)?;
        if !matches!(kind.as_str(), "chapter.save" | "document.save") {
            continue;
        }
        let completed_at: i64 = row.get(2).map_err(sql_error)?;
        if !(completed_at >= query.day_start && completed_at < query.day_end)
            && !query
                .session_start_revision
                .is_some_and(|start| revision > start)
        {
            continue;
        }
        let id: String = row.get(0).map_err(sql_error)?;
        let command_id: String = row.get(9).map_err(sql_error)?;
        let source: String = row.get(8).map_err(sql_error)?;
        let raw = shared.read(db, project, &work.document_id, &id)?;
        let (forward, inverse) = raw.as_ref();
        if !ids::valid_id(&command_id) || completed_at < 0 {
            return Err(INVALID.into());
        }
        let result: Value = decode(&row.get::<_, String>(7).map_err(sql_error)?)?;
        // The walk above verified the transaction, payloads and canonical
        // deltas. Neither a CLI operation nor its inverse is human typing.
        if source == "system"
            && kind == "chapter.save"
            && result["batch"]["origin"] == "desktop_cli"
            && result["batch"]["actor_id"] == actor
            && result["command_id"] == command_id
            && decode::<Delta>(forward)?.batch.as_ref() == result.get("batch")
        {
            continue;
        }
        if source != "user" || result.get("batch").is_some() {
            return Err(INVALID.into());
        }
        let batch_id = match result.get("batch_id") {
            None | Some(Value::Null) => None,
            Some(Value::String(id)) if ids::valid_id(id) => Some(id.clone()),
            _ => return Err(INVALID.into()),
        };
        let a: Delta = decode(forward)?;
        let b: Delta = decode(inverse)?;
        operations.push(crate::writing_activity::VerifiedOperation {
            command_id,
            command_type: kind,
            source,
            batch_id,
            revision,
            completed_at,
            inserted: crate::writing_activity::characters(&a.insert),
            removed: crate::writing_activity::characters(&b.insert),
        });
    }
    if expected != 1 {
        return Err(INVALID.into());
    }
    Ok(operations)
}

#[cfg(test)]
mod activity_tests {
    use super::*;
    use crate::{manuscripts::Chapter, save, writing_activity::ActivityQuery};
    use serde_json::json;

    fn fixture() -> (Connection, String, String, Work, ActivityQuery) {
        let db = Connection::open_in_memory().unwrap();
        // A deliberately minimal independent fixture for receipt projection;
        // this is not a replacement project schema or migration.
        db.execute_batch("CREATE TABLE edit_operations(id TEXT,operation_type TEXT,created_at INTEGER,operation_group_id TEXT,project_id TEXT,environment_id TEXT,command_id TEXT,transaction_id TEXT,session_id TEXT,target_type TEXT,target_id TEXT,sequence_no INTEGER,source TEXT,operation_data_json TEXT,inverse_data_json TEXT);
          CREATE TABLE command_receipts(project_id TEXT,environment_id TEXT,command_id TEXT,operation_id TEXT,command_type TEXT,operation_group_id TEXT,transaction_id TEXT,session_id TEXT,completed_at INTEGER,result_schema_version INTEGER,result_json TEXT,request_hash TEXT);
          CREATE TABLE edit_sessions(id TEXT,project_id TEXT,environment_id TEXT,document_id TEXT,status TEXT,variant_id TEXT,editor_type TEXT);").unwrap();
        let project = ids::new_id().unwrap();
        let actor = ids::new_id().unwrap();
        let work = Work {
            id: ids::new_id().unwrap(),
            document_id: ids::new_id().unwrap(),
            title: "合成作品".into(),
            sectioned: false,
            revision: 1,
            updated_at: 1,
            chapters: vec![Chapter {
                id: ids::new_id().unwrap(),
                title: "第一章".into(),
                text: String::new(),
                archived: false,
                updated_at: 1,
                section_id: None,
                block_id: ids::new_id().unwrap(),
                block_revision: 1,
            }],
        };
        let query = ActivityQuery {
            project_id: project.clone(),
            work_id: work.id.clone(),
            document_id: work.document_id.clone(),
            expected_revision: 1,
            session_start_revision: Some(1),
            day_start: 0,
            day_end: 10000,
        };
        (db, project, actor, work, query)
    }
    fn append(
        db: &Connection,
        project: &str,
        actor: &str,
        work: &mut Work,
        text: &str,
        batch: bool,
    ) {
        let command = ids::new_id().unwrap();
        let op = ids::new_id().unwrap();
        let group = ids::new_id().unwrap();
        let transaction = ids::new_id().unwrap();
        let session = ids::new_id().unwrap();
        let chapter = &work.chapters[0];
        let (forward, inverse) = save::changes(chapter, text);
        let envelope = json!({"schema_version":1,"environment_id":"development","project_id":project,
          "command_id":command,"command_type":"chapter.save","payload":{"document_id":work.document_id,"expected_revision":work.revision,"text":text,"chapter_id":chapter.id},"actor":{"id":actor,"source":"user"}});
        let digest = format!(
            "{:x}",
            Sha256::digest(serde_jcs::to_vec(&envelope).unwrap())
        );
        let mut result = json!({"document_id":work.document_id,"chapter_id":chapter.id,"revision":work.revision+1});
        if batch {
            result["batch_id"] = json!(ids::new_id().unwrap());
        }
        db.execute(
            "INSERT INTO edit_sessions VALUES(?1,?2,'development',?3,'closed',NULL,'novel')",
            params![session, project, work.document_id],
        )
        .unwrap();
        db.execute("INSERT INTO edit_operations VALUES(?1,'chapter.save',100,?2,?3,'development',?4,?5,?6,'document',?7,1,'user',?8,?9)",params![op,group,project,command,transaction,session,work.document_id,forward.to_string(),inverse.to_string()]).unwrap();
        db.execute("INSERT INTO command_receipts VALUES(?1,'development',?2,?3,'chapter.save',?4,?5,?6,100,1,?7,?8)",params![project,command,op,group,transaction,session,result.to_string(),digest]).unwrap();
        work.revision += 1;
        work.chapters[0].block_revision += 1;
        work.chapters[0].text = text.into();
    }
    #[test]
    fn verified_empty_history_is_zero_and_saved_unicode_deltas_have_exact_sizes() {
        let (db, project, actor, mut work, mut query) = fixture();
        assert!(
            activity(&db, &project, &actor, &work, &query)
                .unwrap()
                .is_empty()
        );
        append(&db, &project, &actor, &mut work, "甲 \n𠮷", false);
        append(&db, &project, &actor, &mut work, "甲 \n新😀", true);
        query.expected_revision = work.revision;
        let result = activity(&db, &project, &actor, &work, &query).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!((result[0].inserted, result[0].removed), (2, 1));
        assert!(result[0].batch_id.is_some());
        assert_eq!((result[1].inserted, result[1].removed), (2, 0));
        query.day_start = 1000;
        query.session_start_revision = Some(3);
        assert!(
            activity(&db, &project, &actor, &work, &query)
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn mutable_delta_tampering_and_missing_receipt_are_unknown_never_zero() {
        let (db, project, actor, mut work, mut query) = fixture();
        append(&db, &project, &actor, &mut work, "甲 \n𠮷", false);
        append(&db, &project, &actor, &mut work, "甲 \n新😀", false);
        query.expected_revision = work.revision;
        let raw: String = db
            .query_row(
                "SELECT inverse_data_json FROM edit_operations ORDER BY rowid DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let mut forged: Value = serde_json::from_str(&raw).unwrap();
        forged["insert"] = json!("田");
        forged["sha256"] = json!(format!("{:x}", Sha256::digest("甲 \n田".as_bytes())));
        db.execute(
            "UPDATE edit_operations SET inverse_data_json=?1 WHERE rowid=2",
            [forged.to_string()],
        )
        .unwrap();
        assert!(activity(&db, &project, &actor, &work, &query).is_err());
        db.execute(
            "UPDATE edit_operations SET inverse_data_json=?1 WHERE rowid=2",
            [raw],
        )
        .unwrap();
        db.execute("DELETE FROM command_receipts WHERE rowid=1", [])
            .unwrap();
        assert!(activity(&db, &project, &actor, &work, &query).is_err());
    }
    #[test]
    fn widening_a_valid_splice_cannot_inflate_saved_writing_totals() {
        let (db, project, actor, mut work, mut query) = fixture();
        let before = "甲 \n𠮷";
        let after = "甲 \n新😀";
        append(&db, &project, &actor, &mut work, before, false);
        append(&db, &project, &actor, &mut work, after, false);
        query.expected_revision = work.revision;
        let (a, b): (String, String) = db
            .query_row(
                "SELECT operation_data_json,inverse_data_json FROM edit_operations WHERE rowid=2",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let mut a: Value = serde_json::from_str(&a).unwrap();
        let mut b: Value = serde_json::from_str(&b).unwrap();
        a["offset_bytes"] = json!(0);
        a["delete_bytes"] = json!(before.len());
        a["insert"] = json!(after);
        b["offset_bytes"] = json!(0);
        b["delete_bytes"] = json!(after.len());
        b["insert"] = json!(before);
        db.execute(
            "UPDATE edit_operations SET operation_data_json=?1,inverse_data_json=?2 WHERE rowid=2",
            params![a.to_string(), b.to_string()],
        )
        .unwrap();
        assert!(activity(&db, &project, &actor, &work, &query).is_err());
    }
}
