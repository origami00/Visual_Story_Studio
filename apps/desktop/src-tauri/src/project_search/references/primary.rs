//! 018 predates the two reverse indexes added by 028. Older projects use the
//! existing board/order indexes and report an incomplete result at either cap.
use super::{Edge, Key, Kind, Record, query, read_context, sql_error};
use rusqlite::{Connection, params};

use crate::project_search::media::{BOARD_CAP, CARD_CAP};
const LIVE_WORK: &str = "(b.work_id IS NULL OR EXISTS(SELECT 1 FROM works w WHERE w.id=b.work_id AND w.project_id=b.project_id AND w.archived_at IS NULL AND w.deleted_at IS NULL))";

pub(in crate::project_search) fn indexed_sql(kind: Kind) -> String {
    let from = if kind == Kind::AssetVersion {
        "asset_library_versions v JOIN board_items c INDEXED BY idx_board_items_asset_version ON c.asset_version_id=v.id AND c.asset_id=v.asset_id AND c.project_id=v.project_id"
    } else {
        "story_nodes n JOIN board_items c INDEXED BY idx_board_items_story_node ON c.node_id=n.id AND c.work_id=n.work_id AND c.project_id=?1"
    };
    let scope = if kind == Kind::AssetVersion {
        "v.project_id=?1 AND v.id=?2 AND c.asset_version_id IS NOT NULL"
    } else {
        "n.id=?2 AND n.deleted_at IS NULL AND n.status<>'archived' AND c.node_id IS NOT NULL"
    };
    format!(
        "SELECT c.id,c.id,b.title,NULL FROM {from} JOIN visual_boards b ON b.id=c.board_id AND b.project_id=c.project_id WHERE {scope} AND c.deleted_at IS NULL AND b.status='active' AND {LIVE_WORK} ORDER BY c.id LIMIT 101"
    )
}

pub(super) fn read(
    db: &Connection,
    project: &str,
    key: &Key,
    source: &Record,
    indexed: bool,
    edges: &mut Vec<Edge>,
) -> Result<bool, String> {
    let asset = key.kind == Kind::AssetVersion;
    let label = if asset {
        "使用此主图的故事板卡片"
    } else {
        "固定此节点的故事板卡片"
    };
    if indexed {
        query(
            db,
            project,
            &key.id,
            &indexed_sql(key.kind),
            Kind::BoardCard,
            label,
            edges,
        )?;
        return Ok(false);
    }
    let mut board_stmt=db.prepare_cached(&format!("SELECT b.id,b.title,b.status='active' AND {LIVE_WORK} FROM visual_boards b INDEXED BY idx_boards_scope WHERE b.project_id=?1 ORDER BY b.work_id,b.status,b.rowid LIMIT ?2")).map_err(sql_error)?;
    let mut card_stmt=db.prepare_cached("SELECT id,project_id,asset_id,asset_version_id,work_id,node_id FROM board_items INDEXED BY idx_board_item_order WHERE board_id=?1 AND deleted_at IS NULL ORDER BY z_index LIMIT ?2").map_err(sql_error)?;
    let mut boards = board_stmt
        .query(params![project, BOARD_CAP + 1])
        .map_err(sql_error)?;
    let mut visited_boards = 0;
    let mut visited_cards = 0;
    while let Some(row) = boards.next().map_err(sql_error)? {
        if visited_boards == BOARD_CAP {
            return Ok(true);
        }
        visited_boards += 1;
        if !row.get::<_, bool>(2).map_err(sql_error)? {
            continue;
        }
        let board: String = row.get(0).map_err(sql_error)?;
        let title = read_context(row, 1)?;
        let mut cards = card_stmt
            .query(params![board, CARD_CAP - visited_cards + 1])
            .map_err(sql_error)?;
        while let Some(c) = cards.next().map_err(sql_error)? {
            if visited_cards == CARD_CAP || edges.len() > super::LIMIT * 3 {
                return Ok(true);
            }
            visited_cards += 1;
            let (owner, entity) = if asset { (2, 3) } else { (4, 5) };
            let owner: Option<&str> = c
                .get_ref(owner)
                .map_err(sql_error)?
                .as_str_or_null()
                .map_err(|_| "SEARCH_INVALID")?;
            let entity: Option<&str> = c
                .get_ref(entity)
                .map_err(sql_error)?
                .as_str_or_null()
                .map_err(|_| "SEARCH_INVALID")?;
            let required = if asset {
                source.context.asset_id.as_deref()
            } else {
                source.context.work_id.as_deref()
            };
            if c.get_ref(1)
                .map_err(sql_error)?
                .as_str()
                .map_err(|_| "SEARCH_INVALID")?
                != project
                || required.is_none()
                || owner != required
                || entity != Some(key.id.as_str())
            {
                continue;
            }
            let id: String = c.get(0).map_err(sql_error)?;
            edges.push(Edge {
                work_relation: None,
                id: id.clone(),
                key: Key {
                    kind: Kind::BoardCard,
                    id,
                    occurrence: None,
                },
                relation: label.into(),
                context: title.clone(),
            });
        }
    }
    Ok(false)
}
