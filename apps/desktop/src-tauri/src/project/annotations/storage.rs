use super::{INVALID, Kind, Record, Status, anchor::Anchor};
use crate::{
    ids,
    manuscripts::Work,
    save::{require_one, sql_error},
};
use rusqlite::{Connection, Transaction, params};
use serde_json::json;

const NOTE: &str = "vss.note.v1";
const BOOKMARK: &str = "vss.bookmark.v1";

pub(super) fn read(
    db: &Connection,
    project: &str,
    doc: &str,
    id: Option<&str>,
    changed_group: Option<&str>,
) -> Result<Vec<Record>, String> {
    let mut q = db.prepare_cached(
        "SELECT c.id,c.author_id,c.comment_type,c.body,c.status,c.revision,c.created_at,c.updated_at,
                a.anchor_type,a.document_item_id,a.content_block_id,a.block_revision,
                a.anchor_data_json,a.context_snapshot_json,a.status
         FROM comments c JOIN content_anchors a ON a.comment_id=c.id AND a.document_id=c.document_id
         WHERE c.project_id=?1 AND c.target_entity_type='document' AND c.target_entity_id=?2
           AND c.source='user' AND a.anchor_type IN ('vss.note.v1','vss.bookmark.v1')
           AND (?3 IS NULL OR c.id=?3)
           AND (?4 IS NULL OR (a.status='active' AND (
               EXISTS(SELECT 1 FROM content_blocks b WHERE b.id=a.content_block_id
                   AND b.revision <> a.block_revision)
               OR EXISTS(SELECT 1 FROM document_items i WHERE i.id=a.document_item_id
                   AND i.standalone_content_block_id IS NOT a.content_block_id)
               OR EXISTS(SELECT 1 FROM content_block_relations r WHERE r.source_block_id=a.content_block_id
                   AND r.operation_group_id=?4 AND r.relation_type='merged_from')
           )))
         ORDER BY c.updated_at DESC, c.id"
    ).map_err(sql_error)?;
    let mut rows = q
        .query(params![project, doc, id, changed_group])
        .map_err(sql_error)?;
    let mut records = Vec::new();
    while let Some(r) = rows.next().map_err(sql_error)? {
        let string = |i: usize| r.get::<_, String>(i).map_err(sql_error);
        let code = string(2)?;
        let kind = if code == "custom" && string(8)? == BOOKMARK {
            Kind::Bookmark
        } else {
            let kind = serde_json::from_value(json!(code)).map_err(|_| INVALID)?;
            if string(8)? != NOTE || kind == Kind::Bookmark {
                return Err(INVALID.into());
            }
            kind
        };
        let status: Status = serde_json::from_value(json!(string(4)?)).map_err(|_| INVALID)?;
        records.push(Record {
            id: string(0)?,
            author: string(1)?,
            kind,
            body: string(3)?,
            status,
            version: r.get(5).map_err(sql_error)?,
            created: r.get(6).map_err(sql_error)?,
            updated: r.get(7).map_err(sql_error)?,
            anchor: Anchor {
                chapter: string(9)?,
                block: string(10)?,
                block_revision: r.get(11).map_err(sql_error)?,
                position: serde_json::from_str(&string(12)?).map_err(|_| INVALID)?,
                context: serde_json::from_str(&string(13)?).map_err(|_| INVALID)?,
                orphaned: match string(14)?.as_str() {
                    "orphaned" => true,
                    "active" => false,
                    _ => return Err(INVALID.into()),
                },
            },
        });
    }
    Ok(records)
}

pub(super) fn write(
    tx: &Transaction<'_>,
    project: &str,
    work: &Work,
    row: &Record,
    create: bool,
) -> Result<(), String> {
    let kind = json!(row.kind);
    let status = json!(row.status);
    let status = status.as_str().ok_or(INVALID)?;
    let a = &row.anchor;
    let position = json!(a.position).to_string();
    let context = json!(a.context).to_string();
    let state = if a.orphaned { "orphaned" } else { "active" };
    if create {
        let bookmark = row.kind == Kind::Bookmark;
        let category = if bookmark {
            "custom"
        } else {
            kind.as_str().ok_or(INVALID)?
        };
        require_one(tx.execute(
            "INSERT INTO comments(id,project_id,work_id,target_entity_type,target_entity_id,
                comment_type,body,status,source,author_id,revision,created_at,updated_at)
             VALUES(?1,?2,?3,'document',?4,?5,?6,?7,'user',?8,1,?9,?9)",
            params![
                row.id,
                project,
                work.id,
                work.document_id,
                category,
                row.body,
                status,
                row.author,
                row.created
            ],
        ))?;
        require_one(tx.execute(
            "INSERT INTO content_anchors(id,comment_id,content_block_id,document_id,document_item_id,
                block_revision,anchor_type,anchor_data_json,context_snapshot_json,status,created_at,updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11)",
            params![ids::new_id()?,row.id,a.block,work.document_id,a.chapter,a.block_revision,
                if bookmark {BOOKMARK} else {NOTE},position,context,state,row.updated]
        ))
    } else {
        require_one(tx.execute(
            "UPDATE comments SET body=?1,status=?2,revision=revision+1,updated_at=?3
             WHERE id=?4 AND revision=?5 AND project_id=?6 AND work_id=?7 AND document_id=?8 AND author_id=?9",
            params![row.body,status,row.updated,row.id,row.version-1,project,work.id,work.document_id,row.author]
        ))?;
        require_one(tx.execute(
            "UPDATE content_anchors SET content_block_id=?1,document_item_id=?2,block_revision=?3,
                anchor_data_json=?4,context_snapshot_json=?5,status=?6,updated_at=?7
             WHERE comment_id=?8 AND document_id=?9 AND anchor_type IN ('vss.note.v1','vss.bookmark.v1')",
            params![a.block,a.chapter,a.block_revision,position,context,state,row.updated,row.id,work.document_id]
        ))
    }
}
