//! Chapter structure writes inside the command's transaction. The caller verifies
//! the document revision and records history after the whole edit succeeds.
use crate::{
    chapters::{ChapterAction, one, sql},
    ids,
    manuscripts::{Chapter, Work},
};
use rusqlite::{Transaction, params};

const ACTIVE: &str = r#"{"vssChapter":1,"archived":false}"#;
const ARCHIVED: &str = r#"{"vssChapter":1,"archived":true}"#;
const INVALID: &str = "COMMAND_INVALID";
const CONFLICT: &str = "REVISION_CONFLICT";

fn position(work: &Work, id: &str, archived: bool) -> Result<usize, String> {
    let index = work
        .chapters
        .iter()
        .position(|chapter| chapter.id == id)
        .ok_or("TARGET_NOT_FOUND")?;
    if work.chapters[index].archived != archived {
        return Err(INVALID.into());
    }
    Ok(index)
}

fn section(chapter: &Chapter) -> Result<&str, String> {
    chapter.section_id.as_deref().ok_or_else(|| CONFLICT.into())
}

fn add_section(
    tx: &Transaction<'_>,
    document: &str,
    title: &str,
    order: usize,
    now: i64,
) -> Result<String, String> {
    let id = ids::new_id()?;
    let order = i64::try_from(order).map_err(|_| INVALID)?;
    one(tx.execute(
        "INSERT INTO document_sections
            (id,document_id,title,sort_order,metadata_json,created_at,updated_at)
         VALUES(?1,?2,?3,?4,?5,?6,?6)",
        params![id, document, title, order, ACTIVE, now],
    ))?;
    Ok(id)
}

/// Keep the original item, block and text intact when giving a legacy draft
/// its first section. Opening or editing the body alone never calls this.
pub fn materialize(tx: &Transaction<'_>, work: &Work, now: i64) -> Result<(), String> {
    let chapter = match work.chapters.as_slice() {
        [only] if only.section_id.is_none() && !only.archived => only,
        [_, ..] if work.chapters.iter().all(|c| c.section_id.is_some()) => return Ok(()),
        _ => return Err(CONFLICT.into()),
    };
    let first = add_section(tx, &work.document_id, &chapter.title, 0, now)?;
    one(tx.execute(
        "UPDATE document_items SET section_id=?1,updated_at=max(updated_at,?2)
         WHERE id=?3 AND document_id=?4 AND section_id IS NULL AND sort_order=0
           AND item_type='standalone_content' AND standalone_content_block_id=?5",
        params![first, now, chapter.id, work.document_id, chapter.block_id],
    ))
}

fn relocate(
    tx: &Transaction<'_>,
    work: &Work,
    chapter: &Chapter,
    from: usize,
    to: usize,
    now: i64,
) -> Result<(), String> {
    let mut statement = tx
        .prepare_cached(
            "UPDATE document_sections SET sort_order=?1,updated_at=max(updated_at,?2)
             WHERE document_id=?3 AND id=?4 AND parent_section_id IS NULL AND sort_order=?5",
        )
        .map_err(sql)?;
    let from = i64::try_from(from).map_err(|_| INVALID)?;
    let to = i64::try_from(to).map_err(|_| INVALID)?;
    one(statement.execute(params![to, now, work.document_id, section(chapter)?, from]))
}

pub(crate) fn insert_block(
    tx: &Transaction<'_>,
    document: &str,
    text: &str,
    now: i64,
) -> Result<String, String> {
    #[derive(serde::Serialize)]
    struct Body<'a> {
        text: &'a str,
    }
    let block = ids::new_id()?;
    let body = serde_json::to_string(&Body { text }).map_err(|_| "正文编码失败。")?;
    one(tx.execute(
        "INSERT INTO content_blocks
            (id,origin_document_id,owner_document_id,block_type,content_json,created_at,updated_at)
         VALUES(?1,?2,?2,'vss.plain_text.v1',?3,?4,?4)",
        params![block, document, body, now],
    ))?;
    Ok(block)
}

pub fn insert_after(
    tx: &Transaction<'_>,
    work: &Work,
    id: &str,
    title: &str,
    text: &str,
    now: i64,
) -> Result<(String, String), String> {
    let at = position(work, id, false)? + 1;
    let title = ids::title(title).map_err(|_| INVALID)?;
    // The unique index includes archived sections. Shift from the end so each
    // destination is free before writing its new occupant.
    for from in (at..work.chapters.len()).rev() {
        relocate(tx, work, &work.chapters[from], from, from + 1, now)?;
    }
    insert_section(tx, &work.document_id, at, &title, text, now)
}

/// Insert at a free position with an already validated title. New imports
/// populate an empty document in order, without shifting or rereading it.
pub(crate) fn insert_section(
    tx: &Transaction<'_>,
    document: &str,
    at: usize,
    title: &str,
    text: &str,
    now: i64,
) -> Result<(String, String), String> {
    let section = add_section(tx, document, title, at, now)?;
    let block = insert_block(tx, document, text, now)?;
    let item = ids::new_id()?;
    one(tx.execute(
        "INSERT INTO document_items
            (id,document_id,section_id,item_type,standalone_content_block_id,created_at,updated_at)
         VALUES(?1,?2,?3,'standalone_content',?4,?5,?5)",
        params![item, document, section, block, now],
    ))?;
    Ok((item, block))
}

fn move_chapter(
    tx: &Transaction<'_>,
    work: &Work,
    id: &str,
    index: usize,
    now: i64,
) -> Result<(), String> {
    let source = position(work, id, false)?;
    let active: Vec<_> = work
        .chapters
        .iter()
        .enumerate()
        .filter_map(|(slot, chapter)| (!chapter.archived).then_some(slot))
        .collect();
    let mut gap = active
        .iter()
        .position(|&slot| slot == source)
        .ok_or(INVALID)?;
    if index >= active.len() || index == gap {
        return Err(INVALID.into());
    }

    // Sections occupy exactly 0..len. Park the moving section just beyond
    // that range, then fill the gap one active slot at a time, skipping trash.
    let temporary = work.chapters.len();
    let moving = &work.chapters[source];
    relocate(tx, work, moving, source, temporary, now)?;
    while gap != index {
        let next = if gap < index { gap + 1 } else { gap - 1 };
        let from = active[next];
        relocate(tx, work, &work.chapters[from], from, active[gap], now)?;
        gap = next;
    }
    relocate(tx, work, moving, temporary, active[index], now)
}

fn mark(
    tx: &Transaction<'_>,
    work: &Work,
    index: usize,
    metadata: &str,
    now: i64,
) -> Result<(), String> {
    one(tx.execute(
        "UPDATE document_sections SET metadata_json=?1,updated_at=max(updated_at,?2)
         WHERE document_id=?3 AND id=?4 AND parent_section_id IS NULL",
        params![
            metadata,
            now,
            work.document_id,
            section(&work.chapters[index])?
        ],
    ))
}

pub fn archive(tx: &Transaction<'_>, work: &Work, id: &str, now: i64) -> Result<String, String> {
    let index = position(work, id, false)?;
    let next = work.chapters[index + 1..]
        .iter()
        .chain(work.chapters[..index].iter().rev())
        .find(|chapter| !chapter.archived)
        .ok_or(INVALID)?;
    mark(tx, work, index, ARCHIVED, now)?;
    Ok(next.id.clone())
}

pub fn apply(
    tx: &Transaction<'_>,
    work: &Work,
    id: &str,
    action: &ChapterAction,
    now: i64,
) -> Result<String, String> {
    match action {
        ChapterAction::Create { title } => {
            return insert_after(tx, work, id, title, "", now).map(|(item, _)| item);
        }
        ChapterAction::Rename { title } => {
            let chapter = &work.chapters[position(work, id, false)?];
            let title = ids::title(title).map_err(|_| INVALID)?;
            if chapter.title == title {
                return Err(INVALID.into());
            }
            one(tx.execute(
                "UPDATE document_sections SET title=?1,updated_at=max(updated_at,?2)
                 WHERE document_id=?3 AND id=?4 AND parent_section_id IS NULL",
                params![title, now, work.document_id, section(chapter)?],
            ))?;
        }
        ChapterAction::Move { index } => move_chapter(tx, work, id, *index, now)?,
        ChapterAction::Archive => return archive(tx, work, id, now),
        ChapterAction::Restore => mark(tx, work, position(work, id, true)?, ACTIVE, now)?,
        ChapterAction::Split { .. } | ChapterAction::Merge => return Err(INVALID.into()),
    }
    Ok(id.to_owned())
}
