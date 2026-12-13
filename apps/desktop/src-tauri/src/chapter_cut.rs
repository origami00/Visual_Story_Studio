//! Chapter cuts run in the caller's transaction. Only placements change on existing items.
use crate::chapter_store::{archive, insert_after, insert_block};
use crate::chapters::{ChapterAction, one};
use crate::ids::new_id;
use crate::manuscripts::{Chapter, Work};
use rusqlite::{Transaction, params};

// selectionStart counts UTF-16 units after CRLF and lone CR become LF. Walk the
// original string so neither half needs a line-ending or Unicode conversion.
pub(crate) fn split_text(text: &str, offset: usize) -> Option<(&str, &str)> {
    let mut units = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((byte, ch)) = chars.next() {
        if units >= offset {
            return (units == offset && byte != 0).then(|| text.split_at(byte));
        }
        if ch == '\r' {
            chars.next_if(|&(_, next)| next == '\n');
        }
        units += ch.len_utf16();
    }
    None
}

fn replace_block(
    tx: &Transaction<'_>,
    document: &str,
    chapter: &Chapter,
    text: &str,
    now: i64,
) -> Result<String, String> {
    let block = insert_block(tx, document, text, now)?;
    one(tx.execute(
        "UPDATE document_items SET standalone_content_block_id=?1, updated_at=max(updated_at,?2)
         WHERE id=?3 AND document_id=?4 AND section_id=?5 AND sort_order=0
           AND item_type='standalone_content' AND standalone_content_block_id=?6",
        params![
            block,
            now,
            chapter.id,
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
        "INSERT INTO content_block_relations(id, source_block_id, target_block_id,
                                             relation_type, operation_group_id, created_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
        params![new_id()?, source, target, kind, group, now],
    ))
}

pub fn apply(
    tx: &Transaction<'_>,
    work: &Work,
    id: &str,
    action: &ChapterAction,
    now: i64,
    group: &str,
) -> Result<String, String> {
    let index = work
        .chapters
        .iter()
        .position(|chapter| chapter.id == id)
        .ok_or("TARGET_NOT_FOUND")?;
    let current = &work.chapters[index];
    if current.archived {
        return Err("COMMAND_INVALID".into());
    }
    match action {
        ChapterAction::Split { title, offset } => {
            let (left, right) =
                split_text(&current.text, *offset).ok_or("请把光标放在正文中间的两个字符之间。")?;
            let left_block = replace_block(tx, &work.document_id, current, left, now)?;
            let (right_id, right_block) = insert_after(tx, work, id, title, right, now)?;
            for target in [&left_block, &right_block] {
                relate(tx, group, "split_from", &current.block_id, target, now)?;
            }
            Ok(right_id)
        }
        ChapterAction::Merge => {
            let previous = work.chapters[..index]
                .iter()
                .rfind(|chapter| !chapter.archived)
                .ok_or("当前章节前没有可合并的章节。")?;
            let text = [previous.text.as_str(), current.text.as_str()].concat();
            let merged = replace_block(tx, &work.document_id, previous, &text, now)?;
            for source in [&previous.block_id, &current.block_id] {
                relate(tx, group, "merged_from", source, &merged, now)?;
            }
            archive(tx, work, id, now)?;
            Ok(previous.id.clone())
        }
        _ => Err("COMMAND_INVALID".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::split_text;

    #[test]
    fn textarea_offsets_preserve_mixed_line_endings_and_original_bytes() {
        let text = "甲\r\n𠮷\r🎬\n乙";
        for (offset, left) in [
            (1, "甲"),
            (2, "甲\r\n"),
            (4, "甲\r\n𠮷"),
            (5, "甲\r\n𠮷\r"),
            (7, "甲\r\n𠮷\r🎬"),
            (8, "甲\r\n𠮷\r🎬\n"),
        ] {
            assert_eq!(split_text(text, offset), Some((left, &text[left.len()..])));
        }
        for offset in [3, 6] {
            assert_eq!(split_text(text, offset), None);
        }
    }

    #[test]
    fn consecutive_breaks_and_combining_marks_do_not_change_the_cut() {
        let text = "\r\r\n\ne\u{301}\0 ";
        assert_eq!(split_text(text, 1), Some(("\r", "\r\n\ne\u{301}\0 ")));
        assert_eq!(split_text(text, 2), Some(("\r\r\n", "\ne\u{301}\0 ")));
        assert_eq!(split_text(text, 5), Some(("\r\r\n\ne\u{301}", "\0 ")));
    }

    #[test]
    fn rejects_empty_halves_out_of_range_offsets_and_partial_surrogates() {
        for text in ["", "字", "\r\n", "🎬", "🎬\r\n𠮷"] {
            let end = text.replace("\r\n", "\n").encode_utf16().count();
            for offset in [0, end, end + 1, usize::MAX] {
                assert_eq!(split_text(text, offset), None);
            }
        }
        assert_eq!(split_text("🎬", 1), None);
        assert_eq!(split_text("🎬\r\n𠮷", 4), None);
    }
}
