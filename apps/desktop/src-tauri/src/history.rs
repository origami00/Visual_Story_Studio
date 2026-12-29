//! D10 presentation and write commands. Revisions are immutable checkpoints;
//! individual saves remain compact reversible EditOperations.
pub(crate) mod events;
mod restore;
pub(crate) mod stars;

use crate::{
    ids,
    manuscripts::{self, Chapter, Work},
    save::{self, Command, Effect, sql_error},
    snapshots::{self, Capture},
};
#[cfg(test)]
pub(crate) use restore::ResolveMode;
pub(crate) use restore::{ResolveDraft, Restore, resolve_draft, restore_version};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::Serialize;
use serde_json::{Value, json};

const INVALID: &str = "HISTORY_INVALID";
const CONFLICT: &str = "REVISION_CONFLICT";
const NOT_FOUND: &str = "HISTORY_NOT_FOUND";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HistoryEntry {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub note: String,
    pub chapter_title: String,
    pub source: String,
    pub created_at: i64,
    pub revision: i64,
    pub chars: usize,
}

#[derive(Debug, Serialize)]
pub(crate) struct HistoryRow {
    #[serde(flatten)]
    pub entry: HistoryEntry,
    #[serde(rename = "markNo")]
    pub mark_no: i64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub edits: Vec<HistoryEntry>,
}

pub(crate) fn list(
    db: &Connection,
    project: &str,
    document: &str,
    chapter: &str,
) -> Result<Vec<HistoryRow>, String> {
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let work = manuscripts::get(&tx, project, document)?;
    let mut items = snapshots::list(&tx, project, &work, chapter)?;
    let saved: std::collections::HashSet<_> = items
        .iter()
        .filter(|item| item.kind == "automatic")
        .map(|item| item.revision)
        .collect();
    // A materialised automatic checkpoint and its underlying delta represent
    // one state. Keep distinct manual marks, even on an unchanged manuscript.
    items.extend(
        events::list(&tx, project, &work, chapter)?
            .into_iter()
            .filter(|item| {
                item.kind != "automatic"
                    || item.source == "system"
                    || !saved.contains(&item.revision)
            }),
    );
    let marks = stars::states(&tx, project, document, chapter)?;
    tx.commit().map_err(sql_error)?;
    items.sort_by_key(|entry| std::cmp::Reverse((entry.created_at, entry.revision)));
    let mut rows = group(items);
    for row in &mut rows {
        if row.entry.kind == "manual" {
            row.mark_no = marks.get(&row.entry.id).copied().unwrap_or(0);
        }
    }
    Ok(rows)
}

fn group(entries: Vec<HistoryEntry>) -> Vec<HistoryRow> {
    let mut rows: Vec<HistoryRow> = Vec::new();
    // Group adjacent small edits only. Each timestamp and recoverable delta is
    // still accessible under the row. Major edits, snapshots and context
    // switches always start a new group, even within the same millisecond.
    for entry in entries {
        let small = |e: &HistoryEntry| {
            e.kind == "automatic" && e.name == "正文编辑" && e.id.starts_with("op:")
        };
        if let Some(row) = rows.last_mut()
            && small(&entry)
            && small(&row.entry)
        {
            let prior = row.edits.last().unwrap_or(&row.entry);
            if prior.revision == entry.revision + 1
                && prior.created_at.saturating_sub(entry.created_at) <= 90_000
                && row.entry.created_at.saturating_sub(entry.created_at) <= 300_000
            {
                row.edits.push(entry);
                continue;
            }
        }
        rows.push(HistoryRow {
            entry,
            mark_no: 0,
            edits: vec![],
        });
    }
    rows
}

pub(crate) fn preview(
    db: &Connection,
    project: &str,
    actor: &str,
    document: &str,
    chapter: &str,
    id: &str,
) -> Result<String, String> {
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let work = manuscripts::get(&tx, project, document)?;
    let body = read(&tx, project, actor, &work, chapter, id)?;
    tx.commit().map_err(sql_error)?;
    Ok(body)
}

fn read(
    db: &Connection,
    project: &str,
    actor: &str,
    work: &Work,
    chapter: &str,
    id: &str,
) -> Result<String, String> {
    if let Some(operation) = id.strip_prefix("op:") {
        events::preview(db, project, actor, work, chapter, operation)
    } else {
        snapshots::preview(db, project, work, chapter, id)
    }
}

pub(crate) struct Named<'a> {
    pub document: &'a str,
    pub chapter: &'a str,
    pub expected: i64,
    pub name: &'a str,
    pub note: &'a str,
    pub command: &'a str,
}

pub(crate) fn name_version(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: Named<'_>,
) -> Result<String, String> {
    let Named {
        document,
        chapter,
        expected,
        name,
        note,
        command,
    } = request;
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > 80
        || name.chars().any(char::is_control)
        || note.chars().count() > 1000
        || note
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err("版本名称须为 1 至 80 个字符，备注最多 1000 个字符。".into());
    }
    let cmd = Command::new(
        project,
        actor,
        command,
        "history.name",
        json!({
            "document_id":document, "chapter_id":chapter, "expected_revision":expected,
            "name":name, "note":note,
        }),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let work = manuscripts::get(&tx, project, document)?;
    if let Some(reply) = cmd.replay(&tx)? {
        let id = reply["snapshot_id"].as_str().ok_or(INVALID)?;
        if reply["document_id"] != document
            || reply["chapter_id"] != chapter
            || reply["base_revision"] != expected
        {
            return Err(INVALID.into());
        }
        snapshots::preview(&tx, project, &work, chapter, id)?;
        tx.commit().map_err(sql_error)?;
        return Ok(id.into());
    }
    let selected = save::selected(&work, Some(chapter))?;
    if work.revision != expected {
        return Err(CONFLICT.into());
    }
    let now = ids::now_ms().max(work.updated_at).max(selected.updated_at);
    let id = snapshots::append(
        &tx,
        project,
        &work,
        cmd.transaction(),
        now,
        Capture {
            chapter,
            kind: "manual",
            category: "manual",
            name,
            note,
            origin: None,
        },
    )?;
    cmd.commit(tx, &work, now, Effect {
        result: json!({"document_id":document, "chapter_id":chapter, "base_revision":expected, "snapshot_id":id}),
        forward: json!({"chapter_id":chapter,"snapshot_id":id}),
        // Naming a version has no inverse body mutation. Never remove a checkpoint.
        inverse: json!({"preserve_snapshot":true}),
        group: ids::new_id()?,
    })?;
    Ok(id)
}

// Work imports start at revision one, without a per-chapter save delta. Bind
// the initial text to its exact placement and block. A later split can retain
// the placement but its new block is not the imported draft.
fn imported_block(
    tx: &Transaction<'_>,
    project: &str,
    work: &Work,
    chapter: &Chapter,
) -> Result<bool, String> {
    tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM edit_operations o
           JOIN command_receipts r ON r.operation_id=o.id AND r.command_id=o.command_id
             AND r.session_id=o.session_id AND r.transaction_id=o.transaction_id
             AND r.operation_group_id=o.operation_group_id AND r.command_type=o.operation_type
             AND r.environment_id=o.environment_id AND r.project_id=o.project_id
           JOIN edit_sessions s ON s.id=o.session_id AND s.document_id=?3
             AND s.project_id=o.project_id AND s.environment_id=o.environment_id
             AND s.editor_type='novel' AND s.status='closed' AND s.variant_id IS NULL
           WHERE o.environment_id='development' AND o.project_id=?1
             AND o.operation_type='work.import' AND o.sequence_no=1
             AND o.target_type='work' AND o.target_id=?2
             AND json_extract(r.result_json,'$.work_id')=?2
             AND json_extract(r.result_json,'$.document_id')=?3
             AND json_extract(o.operation_data_json,'$.initial_blocks.' || ?4)=?5)",
        params![
            project,
            work.id,
            work.document_id,
            chapter.id,
            chapter.block_id
        ],
        |row| row.get(0),
    )
    .map_err(sql_error)
}

/// Automatic snapshots bound long editing runs and protect substantial rewrites.
/// The ordinary save itself has already written the new block within this tx.
/// Only a checkpoint needs the full aggregate, and only its target body is copied.
pub(crate) fn on_save(
    tx: &Transaction<'_>,
    project: &str,
    before: &Work,
    chapter: &Chapter,
    transaction: &str,
    now: i64,
    forward: &Value,
) -> Result<(), String> {
    let removed = forward["delete_bytes"].as_u64().ok_or(INVALID)? as usize;
    let inserted = forward["insert"].as_str().ok_or(INVALID)?.len();
    // The first compact insertion into a blank section already contains its
    // complete body in the reversible operation. Avoid serializing every
    // section of a large work just to store that same short line twice.
    let small_section = before.chapters.len() > 1 && inserted < 1024;
    // In an import even an empty section may be a deliberate placeholder.
    let imported = before.sectioned
        && chapter.block_revision == 1
        && imported_block(tx, project, before, chapter)?;
    if small_section && chapter.text.is_empty() && chapter.block_revision == 1 && !imported {
        return Ok(());
    }
    let last = tx
        .query_row(
            "SELECT json_extract(operation_summary,'$.documentRevision'), created_at
         FROM revisions WHERE subject_type='document' AND subject_id=?1
           AND project_id=?2 AND environment_id='development'
           AND CASE WHEN json_valid(operation_summary) THEN
             json_extract(operation_summary,'$.schema')='vss.chapter_history.v1'
             AND json_extract(operation_summary,'$.chapterId')=?3 END
         ORDER BY revision_number DESC LIMIT 1",
            params![before.document_id, project, chapter.id],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )
        .optional()
        .map_err(sql_error)?;
    let major = removed >= 512
        || (removed > 0
            && removed >= chapter.text.len().div_ceil(2)
            && (removed >= 24 || inserted == 0 || removed == chapter.text.len()));
    let (kind, name, after) = match last {
        Some((r, _)) if r > before.revision => return Err(INVALID.into()),
        Some((r, _)) if major && r < before.revision => ("milestone", "改写前", false),
        Some((r, t)) if before.revision - r >= 48 || now.saturating_sub(t) >= 900_000 => {
            ("milestone", "自动检查点", true)
        }
        Some(_) => return Ok(()),
        // Copy the original only when this chapter is first changed. Capturing
        // every aggregate at import would repeat the whole directory N times.
        None if imported => ("initial", "导入初稿", false),
        None if small_section && !major && chapter.block_revision < 16 => return Ok(()),
        None if !chapter.text.is_empty() => ("initial", "首次修改前", false),
        None => ("initial", "首次保存", true),
    };
    let saved;
    let work = if after {
        saved = manuscripts::get(tx, project, &before.document_id)?;
        &saved
    } else {
        before
    };
    snapshots::append(
        tx,
        project,
        work,
        transaction,
        now,
        Capture {
            chapter: &chapter.id,
            kind,
            category: "automatic",
            name,
            note: "",
            origin: None,
        },
    )?;
    Ok(())
}
