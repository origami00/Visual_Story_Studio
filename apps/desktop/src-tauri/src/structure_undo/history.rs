use super::{CONFLICT, Candidate, sql, state::State, transition};
use crate::{ids, manuscripts::Work};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone)]
pub(super) struct Entry {
    pub id: String,
    pub command: String,
    pub kind: String,
    pub group: String,
    pub before: State,
    pub after: State,
    pub action: Value,
    pub chapter: String,
    pub selected: String,
}

pub(super) struct Chain {
    pub latest: Entry,
    pub root: Entry,
}

impl Chain {
    pub fn candidate(&self) -> Candidate {
        let name = match self.root.kind.as_str() {
            "chapter.create" => "新建章节",
            "chapter.rename" => "重命名章节",
            "chapter.move" => "移动章节",
            "chapter.split" => "拆分章节",
            "chapter.merge" => "合并章节",
            "chapter.archive" => "归档章节",
            "chapter.restore" => "恢复章节",
            _ => unreachable!("root was validated"),
        };
        Candidate {
            operation_id: self.latest.id.clone(),
            redo: self.latest.kind == "chapter.undo",
            name: name.into(),
            chapter_id: self.root.chapter.clone(),
        }
    }
}

/// The receipt's resulting document revision, never wall-clock ordering, is
/// authoritative. Two events claiming that revision are an integrity conflict.
pub(super) fn latest(db: &Connection, project: &str, work: &Work) -> Result<Option<Chain>, String> {
    let mut statement = db
        .prepare_cached(
            "SELECT operation_id,command_type,json_extract(result_json,'$.revision')
         FROM command_receipts
         WHERE project_id=?1 AND environment_id='development'
           AND json_extract(result_json,'$.document_id')=?2
           AND json_extract(result_json,'$.revision')>=?3 LIMIT 2",
        )
        .map_err(sql)?;
    let rows = statement
        .query_map(params![project, work.document_id, work.revision], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql)?;
    let Some((operation, kind, revision)) = rows.first() else {
        return Ok(None);
    };
    if rows.len() != 1 || *revision != work.revision {
        return Err(CONFLICT.into());
    }
    if !is_structural(kind) {
        return Ok(None);
    }
    let operation = operation.as_deref().ok_or(CONFLICT)?;
    let latest = load(db, project, &work.document_id, operation)?;
    if latest.after != State::from_work(work)? {
        return Err(CONFLICT.into());
    }
    let mut entries = vec![latest.clone()];
    let mut seen = BTreeSet::from([latest.id.clone()]);
    loop {
        let entry = entries.last().ok_or(CONFLICT)?;
        if !matches!(entry.kind.as_str(), "chapter.undo" | "chapter.redo") {
            break;
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Compensation {
            kind: String,
            operation_id: String,
        }
        let action: Compensation =
            serde_json::from_value(entry.action.clone()).map_err(|_| CONFLICT)?;
        if action.kind != entry.kind.trim_start_matches("chapter.")
            || !ids::valid_id(&action.operation_id)
            || !seen.insert(action.operation_id.clone())
        {
            return Err(CONFLICT.into());
        }
        let previous = load(db, project, &work.document_id, &action.operation_id)?;
        if previous.after != entry.before
            || previous.chapter != entry.chapter
            || (entry.kind == "chapter.redo") != (previous.kind == "chapter.undo")
        {
            return Err(CONFLICT.into());
        }
        entries.push(previous);
    }
    let root = entries.last().ok_or(CONFLICT)?.clone();
    transition::verify_original(db, &root)?;
    for entry in entries.iter().rev().skip(1) {
        transition::verify_compensation(
            db,
            &root,
            &entry.before,
            &entry.after,
            entry.kind == "chapter.undo",
            &entry.group,
            &entry.selected,
        )?;
    }
    Ok(Some(Chain { latest, root }))
}

fn is_structural(kind: &str) -> bool {
    matches!(
        kind,
        "chapter.create"
            | "chapter.rename"
            | "chapter.move"
            | "chapter.split"
            | "chapter.merge"
            | "chapter.archive"
            | "chapter.restore"
            | "chapter.undo"
            | "chapter.redo"
    )
}

pub(super) fn command_kind(
    db: &Connection,
    project: &str,
    command: &str,
) -> Result<Option<&'static str>, String> {
    let kind = db
        .query_row(
            "SELECT command_type FROM command_receipts
         WHERE environment_id='development' AND project_id=?1 AND command_id=?2",
            params![project, command],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(sql)?;
    match kind.as_deref() {
        None => Ok(None),
        Some("chapter.undo") => Ok(Some("chapter.undo")),
        Some("chapter.redo") => Ok(Some("chapter.redo")),
        Some(_) => Err("IDEMPOTENCY_KEY_REUSED".into()),
    }
}

pub(super) fn load(
    db: &Connection,
    project: &str,
    document: &str,
    operation: &str,
) -> Result<Entry, String> {
    let row = db.query_row(
        "SELECT e.command_id,e.operation_type,e.operation_group_id,e.operation_data_json,
                e.inverse_data_json,coalesce(r.result_json,'{}'),e.source,
          coalesce((e.status='applied' AND e.source IN ('user','system') AND e.sequence_no=1
            AND r.environment_id=e.environment_id AND r.project_id=e.project_id
            AND r.command_id=e.command_id AND r.command_type=e.operation_type
            AND r.session_id=e.session_id AND r.transaction_id=e.transaction_id
            AND r.operation_group_id=e.operation_group_id AND r.result_schema_version=1
            AND length(r.request_hash)=64 AND r.request_hash NOT GLOB '*[^0-9a-f]*'
            AND r.completed_at=e.created_at
            AND s.id=e.session_id AND s.project_id=e.project_id AND s.environment_id=e.environment_id
            AND s.document_id=e.target_id AND s.variant_id IS NULL AND s.status='closed'
            AND s.editor_type='novel' AND s.closed_at=e.created_at
            AND (SELECT count(*) FROM edit_operations x WHERE x.session_id=e.session_id)=1
            AND (SELECT count(*) FROM edit_operations x WHERE x.operation_group_id=e.operation_group_id)=1
          ),0)
         FROM edit_operations e
         LEFT JOIN command_receipts r ON r.operation_id=e.id
         LEFT JOIN edit_sessions s ON s.id=e.session_id
         WHERE e.id=?1 AND e.project_id=?2 AND e.environment_id='development'
           AND e.target_type='document' AND e.target_id=?3",
        params![operation, project, document], |row| Ok((
            row.get::<_, Option<String>>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?,
            row.get::<_, String>(3)?, row.get::<_, Option<String>>(4)?, row.get::<_, String>(5)?,
            row.get::<_, String>(6)?, row.get::<_, bool>(7)?,
        )),
    ).optional().map_err(sql)?.ok_or(CONFLICT)?;
    let (command, kind, group, forward, inverse, result, source, bound) = row;
    let command = command.ok_or(CONFLICT)?;
    if !bound
        || !is_structural(&kind)
        || !ids::valid_id(operation)
        || !ids::valid_id(&command)
        || !ids::valid_id(&group)
    {
        return Err(CONFLICT.into());
    }
    let forward: Value = serde_json::from_str(&forward).map_err(|_| CONFLICT)?;
    let inverse: Value = serde_json::from_str(&inverse.ok_or(CONFLICT)?).map_err(|_| CONFLICT)?;
    let result: Value = serde_json::from_str(&result).map_err(|_| CONFLICT)?;
    if source == "system" && !super::seal::cli_provenance(&kind, &forward, &result) {
        return Err(CONFLICT.into());
    }
    let before = State::parse(&inverse)?;
    let after = State::parse(&forward)?;
    let chapter = forward["chapter_id"].as_str().ok_or(CONFLICT)?.to_owned();
    let selected = result["selected_id"].as_str().ok_or(CONFLICT)?.to_owned();
    if !forward["action"].is_object()
        || !ids::valid_id(&chapter)
        || !ids::valid_id(&selected)
        || before.document_id != document
        || after.document_id != document
        || before.revision >= serde_jcs::MAX_SAFE_INTEGER as i64
        || after.revision != before.revision + 1
        || result["document_id"].as_str() != Some(document)
        || result["revision"].as_i64() != Some(after.revision)
        || !after
            .chapters
            .iter()
            .any(|c| c.item_id == selected && !c.archived)
    {
        return Err(CONFLICT.into());
    }
    before.verify_blocks(db)?;
    after.verify_blocks(db)?;
    if let Some(seal) = super::seal::Seal::read(&result, &forward, &inverse, &group)? {
        seal.verify_current(db, &before, &after, &chapter)?;
    } else {
        super::seal::legacy_before(db, project, &before)?;
    }
    Ok(Entry {
        id: operation.into(),
        command,
        kind,
        group,
        before,
        after,
        action: forward["action"].clone(),
        chapter,
        selected,
    })
}
