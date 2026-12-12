//! Project the existing operation log into a chapter timeline without copying
//! the work per edit. The document revision, not a title or clock, orders edits.
//! A preview reverses only deltas of this placement. At a split/merge boundary
//! it follows the retained block, never the text of a different chapter.
use super::{HistoryEntry, INVALID, NOT_FOUND};
use crate::{
    ids,
    manuscripts::Work,
    save::sql_error,
    structure_undo::state::{self, Placement, State},
};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

const EVENTS: &str = "SELECT o.id,o.operation_type,o.created_at,
            json_extract(r.result_json,'$.revision') AS rev,
            json_extract(r.result_json,'$.chapter_id'),
            json_extract(r.result_json,'$.selected_id')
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
}

impl Delta {
    fn check(&self, position: &Placement, chars: usize, body: Option<&str>) -> Result<(), String> {
        // Batch one had no chapter key. Its only legal target is the sole
        // unsectioned standalone item before the first structural event.
        match (&self.chapter_id, &self.block_id) {
            (Some(item), Some(block))
                if item == &position.item_id && block == &position.block_id =>
            {
                ()
            }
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
    ) -> Result<(), String> {
        self.entries.push(HistoryEntry {
            id: format!("op:{id}"),
            kind: kind.into(),
            name: name.into(),
            note: String::new(),
            chapter_title: state.chapter(&self.chapter)?.title.clone(),
            source: "user".into(),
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
    ) -> Result<(), String> {
        if current.block_id != before.block_id {
            self.verify_boundary()?;
            self.expected_hash = None;
            // The block is no longer placed. Require an actual lineage edge,
            // including for the extra source placement of an undone merge.
            let retained:bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM content_block_relations r
                   JOIN content_blocks b ON b.id=r.target_block_id AND b.owner_document_id=?1
                   WHERE r.source_block_id=?2 AND r.relation_type IN ('merged_from','split_from'))
                   AND NOT EXISTS(SELECT 1 FROM document_items WHERE standalone_content_block_id=?2)",
                params![document,before.block_id], |row|row.get(0)
            ).map_err(sql_error)?;
            if !retained {
                return Err(INVALID.into());
            }
            let body = state::text(db, document, before)?;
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

fn walk(
    db: &Connection,
    project: &str,
    work: &Work,
    chapter: &str,
    target: Option<&str>,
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
        text: target.map(|_| item.text.clone()),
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
        let requested = target == Some(id.as_str());
        let (forward, inverse): (String, String) = payload
            .query_row([&id], |item| Ok((item.get(0)?, item.get(1)?)))
            .map_err(sql_error)?;
        if matches!(
            kind.as_str(),
            "document.save" | "chapter.save" | "history.restore" | "draft.recover"
        ) {
            let a: Delta = decode(&forward)?;
            let b: Delta = decode(&inverse)?;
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
            if visible && target.is_none() {
                let title = if a.delete_bytes >= 512 && a.insert.is_empty() {
                    "大段删除"
                } else if a.delete_bytes >= 512 {
                    "大段改写"
                } else if a.insert.len() >= 512 {
                    "大段新增"
                } else {
                    "正文编辑"
                };
                cursor.record(&id, "automatic", title, &state, now)?;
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
            let a: Value = decode(&forward)?;
            let b: Value = decode(&inverse)?;
            let affected = a["chapter_id"].as_str().ok_or(INVALID)?;
            if State::parse(&a)? != state
                || !ids::valid_id(affected)
                || a["action"]["kind"].as_str() != kind.strip_prefix("chapter.")
                || state.chapter(selected.as_deref().ok_or(INVALID)?)?.archived
            {
                return Err(INVALID.into());
            }
            let prior = State::parse(&b)?;
            if prior.document_id != work.document_id || prior.revision + 1 != revision {
                return Err(INVALID.into());
            }
            let current = state.chapter(chapter)?;
            let old = prior.chapters.iter().find(|c| c.item_id == chapter);
            let involved = affected == chapter
                || old.is_none_or(|c| {
                    c.block_id != current.block_id
                        || c.title != current.title
                        || c.archived != current.archived
                });
            if involved && target.is_none() {
                cursor.record(&id, "structure", title, &state, now)?;
            }
            if requested {
                cursor.verify_boundary()?;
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
            cursor.prior_block(db, &work.document_id, current, old)?;
            state = prior;
        }
    }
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
    Ok(walk(db, project, work, chapter, None)?.entries)
}

pub(super) fn preview(
    db: &Connection,
    project: &str,
    work: &Work,
    chapter: &str,
    id: &str,
) -> Result<String, String> {
    if !ids::valid_id(id) {
        return Err(NOT_FOUND.into());
    }
    walk(db, project, work, chapter, Some(id))?
        .text
        .ok_or_else(|| NOT_FOUND.into())
}
