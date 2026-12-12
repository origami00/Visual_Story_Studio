//! Preserve the exact byte interval across verified, lossless chapter cuts.
//! The old block remains available in D03. A range spanning a split has no
//! single successor and needs an explicit new selection by the author.
use super::{
    Anchor, INVALID,
    anchor::{display, raw_at},
};
use crate::{
    manuscripts::{Chapter, Work},
    save::sql_error,
};
use rusqlite::{Connection, params};
use serde::Deserialize;

#[derive(Deserialize)]
struct Body {
    text: String,
}

pub(super) fn follow(
    db: &Connection,
    work: &Work,
    anchor: &Anchor,
    group: &str,
) -> Result<Option<Anchor>, String> {
    let mut q = db
        .prepare_cached(
            "SELECT relation_type,target_block_id FROM content_block_relations
         WHERE source_block_id=?1 AND operation_group_id=?2
           AND relation_type IN ('split_from','merged_from')",
        )
        .map_err(sql_error)?;
    let edges = q
        .query_map(params![anchor.block, group], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(sql_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_error)?;
    if edges.is_empty() {
        return Ok(None);
    }
    let raw:String=db.query_row(
        "SELECT content_json FROM content_blocks WHERE id=?1 AND owner_document_id=?2 AND revision=?3
            AND block_type='vss.plain_text.v1' AND deleted_at IS NULL",
        params![anchor.block,work.document_id,anchor.block_revision], |r|r.get(0)
    ).map_err(sql_error)?;
    let Body { text } = serde_json::from_str(&raw).map_err(|_| INVALID)?;
    let old = Chapter {
        id: anchor.chapter.clone(),
        title: String::new(),
        text,
        archived: false,
        updated_at: 0,
        block_id: anchor.block.clone(),
        block_revision: anchor.block_revision,
        section_id: None,
    };
    if !anchor.matches(&old) {
        return Ok(None);
    }
    let targets: Vec<_> = work
        .chapters
        .iter()
        .filter(|c| !c.archived && edges.iter().any(|(_, id)| *id == c.block_id))
        .collect();
    let start = raw_at(&old.text, anchor.position.start).ok_or(INVALID)?;
    let end = raw_at(&old.text, anchor.position.end).ok_or(INVALID)?;
    let (next, byte) = match targets.as_slice() {
        [left, right]
            if left.id == old.id
                && edges.len() == 2
                && edges.iter().all(|(kind, _)| kind == "split_from")
                && old.text.strip_prefix(&left.text) == Some(&right.text) =>
        {
            let cut = left.text.len();
            if end <= cut {
                (*left, start)
            } else if start >= cut {
                (*right, start - cut)
            } else {
                return Ok(None);
            }
        }
        [merged] if edges.len() == 1 && edges[0].0 == "merged_from" => {
            if merged.id == old.id && merged.text.starts_with(&old.text) {
                (*merged, start)
            } else if merged.id != old.id && merged.text.ends_with(&old.text) {
                (*merged, merged.text.len() - old.text.len() + start)
            } else {
                return Ok(None);
            }
        }
        _ => return Ok(None),
    };
    let units = display(&next.text[..byte]).encode_utf16().count();
    Ok(anchor.at(next, units))
}
