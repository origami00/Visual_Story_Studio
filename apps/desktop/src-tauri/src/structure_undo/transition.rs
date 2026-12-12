use super::{
    CONFLICT,
    history::Entry,
    one, sql,
    state::{Placement, State, text},
};
use crate::{chapter_store, chapters::ChapterAction, ids, manuscripts::Work};
use rusqlite::{Connection, Transaction, params};

type Relation = (String, String, String);

fn relation(kind: &str, source: &str, target: &str) -> Relation {
    (kind.into(), source.into(), target.into())
}

fn verify_relations(
    db: &Connection,
    group: &str,
    mut expected: Vec<Relation>,
) -> Result<(), String> {
    let mut statement = db
        .prepare_cached(
            "SELECT relation_type,source_block_id,target_block_id FROM content_block_relations
         WHERE operation_group_id=?1",
        )
        .map_err(sql)?;
    let mut actual = statement
        .query_map([group], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<Relation>>>()
        .map_err(sql)?;
    expected.sort();
    actual.sort();
    if actual != expected {
        return Err(CONFLICT.into());
    }
    Ok(())
}

fn new_block(
    db: &Connection,
    before: &State,
    actual: &Placement,
    wanted: &str,
) -> Result<(), String> {
    if actual.block_revision != 1
        || before
            .chapters
            .iter()
            .any(|c| c.block_id == actual.block_id)
        || text(db, &before.document_id, actual)? != wanted
    {
        return Err(CONFLICT.into());
    }
    Ok(())
}

fn use_block(target: &mut Placement, source: &Placement) {
    target.block_id.clone_from(&source.block_id);
    target.block_revision = source.block_revision;
}

fn previous(state: &State, index: usize) -> Result<usize, String> {
    state.chapters[..index]
        .iter()
        .rposition(|c| !c.archived)
        .ok_or_else(|| CONFLICT.into())
}

fn next_selected(state: &State, index: usize) -> Result<String, String> {
    state.chapters[index + 1..]
        .iter()
        .chain(state.chapters[..index].iter().rev())
        .find(|c| !c.archived)
        .map(|c| c.item_id.clone())
        .ok_or_else(|| CONFLICT.into())
}

fn split_at(text: &str, offset: usize) -> Result<(&str, &str), String> {
    let mut units = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((byte, ch)) = chars.next() {
        if units >= offset {
            return if units == offset && byte != 0 {
                Ok(text.split_at(byte))
            } else {
                Err(CONFLICT.into())
            };
        }
        if ch == '\r' {
            chars.next_if(|&(_, next)| next == '\n');
        }
        units += ch.len_utf16();
    }
    Err(CONFLICT.into())
}

/// Recompute the original edit from its inverse and action, including all
/// unchanged placements. History JSON alone is never an instruction to write.
pub(super) fn verify_original(db: &Connection, entry: &Entry) -> Result<(), String> {
    let action: ChapterAction =
        serde_json::from_value(entry.action.clone()).map_err(|_| CONFLICT)?;
    let before = &entry.before;
    let after = &entry.after;
    let index = before.position(&entry.chapter)?;
    let source = &before.chapters[index];
    let mut expected = before.clone();
    expected.revision = after.revision;
    // First structural commands permanently promote a legacy placement.
    if expected.chapters[0].section_id.is_none() {
        let section = after
            .chapter(&expected.chapters[0].item_id)?
            .section_id
            .clone()
            .ok_or(CONFLICT)?;
        expected.chapters[0].section_id = Some(section);
    }
    let mut relations = Vec::new();
    let mut selected = entry.chapter.clone();
    let kind = match action {
        ChapterAction::Create { title } | ChapterAction::Split { title, .. } => {
            if source.archived || after.chapters.len() != before.chapters.len() + 1 {
                return Err(CONFLICT.into());
            }
            let added = after.chapters.get(index + 1).ok_or(CONFLICT)?.clone();
            if before
                .chapters
                .iter()
                .any(|c| c.item_id == added.item_id || c.section_id == added.section_id)
                || added.section_id.is_none()
                || added.archived
                || added.title != ids::title(&title).map_err(|_| CONFLICT)?
            {
                return Err(CONFLICT.into());
            }
            match &entry.action["kind"].as_str() {
                Some("create") => {
                    new_block(db, before, &added, "")?;
                }
                Some("split") => {
                    let offset = entry.action["offset"]
                        .as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .ok_or(CONFLICT)?;
                    let original = text(db, &before.document_id, source)?;
                    let (left, right) = split_at(&original, offset)?;
                    let left_actual = after.chapter(&source.item_id)?;
                    new_block(db, before, left_actual, left)?;
                    new_block(db, before, &added, right)?;
                    use_block(&mut expected.chapters[index], left_actual);
                    for target in [&left_actual.block_id, &added.block_id] {
                        relations.push(relation("split_from", &source.block_id, target));
                    }
                }
                _ => return Err(CONFLICT.into()),
            }
            selected.clone_from(&added.item_id);
            expected.chapters.insert(index + 1, added);
            if entry.action["kind"] == "create" {
                "chapter.create"
            } else {
                "chapter.split"
            }
        }
        ChapterAction::Rename { title } => {
            let title = ids::title(&title).map_err(|_| CONFLICT)?;
            if source.archived || source.title == title {
                return Err(CONFLICT.into());
            }
            expected.chapters[index].title = title;
            "chapter.rename"
        }
        ChapterAction::Move { index: to } => {
            if source.archived {
                return Err(CONFLICT.into());
            }
            let active: Vec<usize> = before
                .chapters
                .iter()
                .enumerate()
                .filter_map(|(i, c)| (!c.archived).then_some(i))
                .collect();
            let from = active.iter().position(|i| *i == index).ok_or(CONFLICT)?;
            if to >= active.len() || from == to {
                return Err(CONFLICT.into());
            }
            let mut moving: Vec<Placement> = active
                .iter()
                .map(|i| expected.chapters[*i].clone())
                .collect();
            let chapter = moving.remove(from);
            moving.insert(to, chapter);
            for (slot, chapter) in active.iter().zip(moving) {
                expected.chapters[*slot] = chapter;
            }
            "chapter.move"
        }
        ChapterAction::Archive => {
            if source.archived {
                return Err(CONFLICT.into());
            }
            selected = next_selected(before, index)?;
            expected.chapters[index].archived = true;
            "chapter.archive"
        }
        ChapterAction::Restore => {
            if !source.archived {
                return Err(CONFLICT.into());
            }
            expected.chapters[index].archived = false;
            "chapter.restore"
        }
        ChapterAction::Merge => {
            if source.archived {
                return Err(CONFLICT.into());
            }
            let left = previous(before, index)?;
            let left_before = &before.chapters[left];
            let merged = after.chapter(&left_before.item_id)?;
            let wanted = [
                text(db, &before.document_id, left_before)?,
                text(db, &before.document_id, source)?,
            ]
            .concat();
            new_block(db, before, merged, &wanted)?;
            use_block(&mut expected.chapters[left], merged);
            expected.chapters[index].archived = true;
            selected.clone_from(&left_before.item_id);
            for source in [&left_before.block_id, &source.block_id] {
                relations.push(relation("merged_from", source, &merged.block_id));
            }
            "chapter.merge"
        }
    };
    expected.renumber();
    if kind != entry.kind || expected != *after || selected != entry.selected {
        return Err(CONFLICT.into());
    }
    verify_relations(db, &entry.group, relations)
}

/// Retain the new section/item when undoing create/split. Its original slot is
/// kept in the trash; restoring the command reuses exactly the same identity.
fn goal(root: &Entry, undo: bool, revision: i64) -> Result<State, String> {
    let mut target = if undo && root.before.chapters.len() == root.after.chapters.len() {
        root.before.clone()
    } else {
        root.after.clone()
    };
    if undo {
        for chapter in &mut target.chapters {
            if let Ok(old) = root.before.chapter(&chapter.item_id) {
                chapter.title.clone_from(&old.title);
                chapter.archived = old.archived;
                use_block(chapter, old);
            } else {
                chapter.archived = true;
            }
            // Promotion is intentionally not an inverse migration.
            chapter
                .section_id
                .clone_from(&root.after.chapter(&chapter.item_id)?.section_id);
        }
    }
    target.revision = revision;
    target.renumber();
    Ok(target)
}

fn cut_items(root: &Entry) -> Result<Option<(String, String)>, String> {
    match root.kind.as_str() {
        "chapter.split" => {
            let right = root
                .after
                .chapters
                .iter()
                .find(|c| root.before.chapter(&c.item_id).is_err())
                .ok_or(CONFLICT)?;
            Ok(Some((root.chapter.clone(), right.item_id.clone())))
        }
        "chapter.merge" => {
            let index = root.before.position(&root.chapter)?;
            let left = previous(&root.before, index)?;
            Ok(Some((
                root.before.chapters[left].item_id.clone(),
                root.chapter.clone(),
            )))
        }
        _ => Ok(None),
    }
}

fn select(root: &Entry, target: &State, undo: bool) -> Result<String, String> {
    let preferred = if undo { &root.chapter } else { &root.selected };
    if let Some(chapter) = target
        .chapters
        .iter()
        .find(|c| c.item_id == *preferred && !c.archived)
    {
        return Ok(chapter.item_id.clone());
    }
    next_selected(target, target.position(preferred)?)
}

pub(super) fn verify_compensation(
    db: &Connection,
    root: &Entry,
    before: &State,
    after: &State,
    undo: bool,
    group: &str,
    selected: &str,
) -> Result<(), String> {
    if before.document_id != root.before.document_id
        || after.document_id != before.document_id
        || after.revision != before.revision + 1
    {
        return Err(CONFLICT.into());
    }
    let mut expected = goal(root, undo, after.revision)?;
    // All unaffected blocks must remain exactly those in the immediately prior
    // event, rather than being rebound to any convenient older block.
    for chapter in &mut expected.chapters {
        use_block(chapter, before.chapter(&chapter.item_id)?);
    }
    let mut relations = Vec::new();
    if let Some((left_id, right_id)) = cut_items(root)? {
        let splitting = (root.kind == "chapter.split") != undo;
        let left_before = before.chapter(&left_id)?;
        let right_before = before.chapter(&right_id)?;
        let left_after = after.chapter(&left_id)?;
        let right_after = after.chapter(&right_id)?;
        if splitting {
            let split_state = if root.kind == "chapter.split" {
                &root.after
            } else {
                &root.before
            };
            let left_text = text(db, &before.document_id, split_state.chapter(&left_id)?)?;
            let right_text = text(db, &before.document_id, split_state.chapter(&right_id)?)?;
            if text(db, &before.document_id, left_before)?
                != [left_text.as_str(), right_text.as_str()].concat()
            {
                return Err(CONFLICT.into());
            }
            new_block(db, before, left_after, &left_text)?;
            new_block(db, before, right_after, &right_text)?;
            for target in [&left_after.block_id, &right_after.block_id] {
                relations.push(relation("split_from", &left_before.block_id, target));
            }
            let index = expected.position(&right_id)?;
            use_block(&mut expected.chapters[index], right_after);
        } else {
            let joined = [
                text(db, &before.document_id, left_before)?,
                text(db, &before.document_id, right_before)?,
            ]
            .concat();
            new_block(db, before, left_after, &joined)?;
            for source in [&left_before.block_id, &right_before.block_id] {
                relations.push(relation("merged_from", source, &left_after.block_id));
            }
        }
        let index = expected.position(&left_id)?;
        use_block(&mut expected.chapters[index], left_after);
    }
    if expected != *after || select(root, &expected, undo)? != selected {
        return Err(CONFLICT.into());
    }
    verify_relations(db, group, relations)
}

pub(super) fn write(
    tx: &Transaction<'_>,
    work: &Work,
    root: &Entry,
    undo: bool,
    group: &str,
    now: i64,
) -> Result<String, String> {
    let before = State::from_work(work)?;
    let target = goal(root, undo, before.revision + 1)?;
    if target.chapters.len() != before.chapters.len() {
        return Err(CONFLICT.into());
    }
    // Park all sections outside the live range first, so unique ordering never
    // observes a collision during a swap or multi-section move.
    let position = |index: usize| i64::try_from(index).map_err(|_| CONFLICT);
    let offset = position(before.chapters.len())?;
    let parked = |index: usize| position(index)?.checked_add(offset).ok_or(CONFLICT);
    for (index, chapter) in before.chapters.iter().enumerate() {
        one(tx.execute(
            "UPDATE document_sections SET sort_order=?1,updated_at=max(updated_at,?2)
             WHERE id=?3 AND document_id=?4 AND parent_section_id IS NULL AND sort_order=?5",
            params![
                parked(index)?,
                now,
                chapter.section_id,
                before.document_id,
                position(index)?
            ],
        ))?;
    }
    for (index, chapter) in target.chapters.iter().enumerate() {
        let old = before.chapter(&chapter.item_id)?;
        if old.section_id != chapter.section_id || chapter.section_id.is_none() {
            return Err(CONFLICT.into());
        }
        let metadata = if chapter.archived {
            r#"{"vssChapter":1,"archived":true}"#
        } else {
            r#"{"vssChapter":1,"archived":false}"#
        };
        one(tx.execute(
            "UPDATE document_sections SET sort_order=?1,title=?2,metadata_json=?3,updated_at=max(updated_at,?4)
             WHERE id=?5 AND document_id=?6 AND parent_section_id IS NULL AND sort_order=?7",
            params![position(index)?,chapter.title,metadata,now,chapter.section_id,before.document_id,
                parked(old.sort_order)?],
        ))?;
    }
    if let Some((left_id, right_id)) = cut_items(root)? {
        let splitting = (root.kind == "chapter.split") != undo;
        let left = before.chapter(&left_id)?;
        let right = before.chapter(&right_id)?;
        if splitting {
            let split_state = if root.kind == "chapter.split" {
                &root.after
            } else {
                &root.before
            };
            for (id, old) in [(&left_id, left), (&right_id, right)] {
                let wanted = text(tx, &before.document_id, split_state.chapter(id)?)?;
                let block = replace(tx, &before.document_id, old, &wanted, now)?;
                relate(tx, group, "split_from", &left.block_id, &block, now)?;
            }
        } else {
            let joined = [
                text(tx, &before.document_id, left)?,
                text(tx, &before.document_id, right)?,
            ]
            .concat();
            let block = replace(tx, &before.document_id, left, &joined, now)?;
            for source in [&left.block_id, &right.block_id] {
                relate(tx, group, "merged_from", source, &block, now)?;
            }
        }
    }
    select(root, &target, undo)
}

fn replace(
    tx: &Transaction<'_>,
    document: &str,
    chapter: &Placement,
    text: &str,
    now: i64,
) -> Result<String, String> {
    let block = chapter_store::insert_block(tx, document, text, now)?;
    one(tx.execute(
        "UPDATE document_items SET standalone_content_block_id=?1,updated_at=max(updated_at,?2)
         WHERE id=?3 AND document_id=?4 AND section_id=?5 AND sort_order=0
           AND item_type='standalone_content' AND standalone_content_block_id=?6",
        params![
            block,
            now,
            chapter.item_id,
            document,
            chapter.section_id,
            chapter.block_id
        ],
    ))?;
    Ok(block)
}

fn relate(
    tx: &Transaction<'_>,
    group: &str,
    kind: &str,
    source: &str,
    target: &str,
    now: i64,
) -> Result<(), String> {
    one(tx.execute(
        "INSERT INTO content_block_relations(id,source_block_id,target_block_id,relation_type,operation_group_id,created_at)
         VALUES(?1,?2,?3,?4,?5,?6)", params![ids::new_id()?,source,target,kind,group,now],
    ))
}
