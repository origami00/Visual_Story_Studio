use super::*;
use rusqlite::{OptionalExtension, Row, Transaction};
use serde::de::DeserializeOwned;

const MAX_REFERENCE_IMAGES: usize = 10_000;
const RASTER: &str = "f.mime_type IN ('image/png','image/jpeg','image/gif','image/webp')";

fn decode<T: DeserializeOwned>(row: &Row<'_>, index: usize) -> rusqlite::Result<T> {
    serde_json::from_str(&row.get::<_, String>(index)?).map_err(|_| rusqlite::Error::InvalidQuery)
}
fn rows<T>(
    db: &Connection,
    query: &str,
    args: impl rusqlite::Params,
    map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, String> {
    db.prepare(query)
        .map_err(sql_error)?
        .query_map(args, map)
        .map_err(sql_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| CORRUPT.into())
}

pub(super) fn load(db: &Connection, project: &str, work: &str) -> Result<Graph, String> {
    let revision=db.query_row("SELECT p.board_graph_revision FROM projects p JOIN works w ON w.project_id=p.id
        WHERE p.id=?1 AND w.id=?2 AND p.deleted_at IS NULL AND w.archived_at IS NULL AND w.deleted_at IS NULL",
        params![project,work],|r|r.get(0)).optional().map_err(sql_error)?.ok_or(SCOPE)?;
    let mut boards=rows(db,"SELECT id,work_id,title,board_type,settings_json FROM visual_boards
        WHERE project_id=?1 AND (work_id=?2 OR work_id IS NULL) AND status='active' ORDER BY created_at,id",params![project,work],|r|Ok(Board{
            id:r.get(0)?,work_id:r.get(1)?,title:r.get(2)?,board_type:r.get(3)?,view:decode(r,4)?,cards:vec![],connections:vec![]
        }))?;
    for board in &mut boards {
        board.cards=rows(db,"SELECT id,x,y,width,height,node_id,asset_id,asset_version_id,display_json FROM board_items
            WHERE board_id=? AND deleted_at IS NULL ORDER BY z_index",[&board.id],|r|Ok(Card{
                id:r.get(0)?,x:r.get(1)?,y:r.get(2)?,width:r.get(3)?,height:r.get(4)?,node_id:r.get(5)?,
                asset_id:r.get(6)?,version_id:r.get(7)?,display:decode(r,8)?
            }))?;
        board.connections = rows(
            db,
            "SELECT id,source_item_id,target_item_id,connection_type,label FROM board_connections
            WHERE board_id=? AND deleted_at IS NULL ORDER BY id",
            [&board.id],
            |r| {
                Ok(Edge {
                    id: r.get(0)?,
                    source_id: r.get(1)?,
                    target_id: r.get(2)?,
                    connection_type: r.get(3)?,
                    label: r.get(4)?,
                })
            },
        )?;
        if !board.valid() {
            return Err(CORRUPT.into());
        }
    }
    let nodes=rows(db,"SELECT id,title FROM story_nodes WHERE work_id=? AND deleted_at IS NULL AND status<>'archived'
        ORDER BY title,id",[work],|r|Ok(Node{id:r.get(0)?,title:r.get(1)?}))?;
    let assets=rows(db,&format!("SELECT v.asset_id,v.id,i.title,v.version_no,f.availability_status,v.source_name FROM asset_library_versions v
        JOIN asset_library_items i ON i.asset_id=v.asset_id AND i.project_id=v.project_id
        JOIN assets f ON f.id=v.file_asset_id AND f.project_id=v.project_id
        WHERE v.project_id=? AND f.deleted_at IS NULL AND {RASTER} ORDER BY i.title,v.asset_id,v.version_no DESC"),
        [project],|r|Ok(Image{asset_id:r.get(0)?,version_id:r.get(1)?,title:r.get(2)?,version:r.get(3)?,availability:r.get(4)?,source_name:r.get(5)?}))?;
    Ok(Graph {
        revision,
        boards,
        nodes,
        assets,
        reference_images: Vec::new(),
    })
}

pub(super) fn reference_images(
    db: &Connection,
    project: &str,
    board: &str,
) -> Result<Vec<ReferenceImage>, String> {
    let references = rows(db,&format!("SELECT l.id,c.id,l.asset_id,l.version_id,l.usage_role,l.target_revision,b.revision
        FROM asset_board_item_links l
        JOIN board_items c ON c.id=l.board_item_id AND c.board_id=l.board_id AND c.project_id=l.project_id
        JOIN visual_boards b ON b.id=c.board_id AND b.project_id=c.project_id
        JOIN asset_library_versions v ON v.id=l.version_id AND v.asset_id=l.asset_id AND v.project_id=l.project_id
        JOIN assets f ON f.id=v.file_asset_id AND f.project_id=v.project_id
        WHERE l.project_id=?1 AND l.board_id=?2 AND b.status='active'
        AND l.deleted_at IS NULL AND c.deleted_at IS NULL AND f.deleted_at IS NULL AND {RASTER}
        ORDER BY c.z_index,l.created_at,l.id LIMIT ?3"),
        params![project,board,MAX_REFERENCE_IMAGES as i64 + 1],|r|Ok(ReferenceImage{
            id:r.get(0)?,card_id:r.get(1)?,asset_id:r.get(2)?,version_id:r.get(3)?,
            usage_role:r.get(4)?,linked_revision:r.get(5)?,board_revision:r.get(6)?,
        }))?;
    if references.len() > MAX_REFERENCE_IMAGES {
        return Err("BOARD_REFERENCE_LIMIT".into());
    }
    Ok(references)
}

fn scoped(changed: rusqlite::Result<usize>) -> Result<(), String> {
    if changed.map_err(sql_error)? == 1 {
        Ok(())
    } else {
        Err(SCOPE.into())
    }
}

pub(super) fn replace(
    tx: &Transaction<'_>,
    project: &str,
    b: &Board,
    now: i64,
) -> Result<(), String> {
    scoped(tx.execute("INSERT INTO visual_boards(id,project_id,work_id,title,board_type,settings_json,created_at,updated_at)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?7)
        ON CONFLICT(id) DO UPDATE SET title=excluded.title,board_type=excluded.board_type,settings_json=excluded.settings_json,
        revision=revision+1,updated_at=max(updated_at,excluded.updated_at)
        WHERE project_id=excluded.project_id AND work_id IS excluded.work_id AND status='active'",
        params![b.id,project,b.work_id,b.title,b.board_type,json!(b.view).to_string(),now]))?;
    // Release active order slots before reordering. Rows retain their identity
    // and can be restored by an explicit undo on this board.
    for query in [
        "UPDATE board_connections SET deleted_at=?1 WHERE board_id=?2 AND deleted_at IS NULL",
        "UPDATE board_items SET deleted_at=?1 WHERE board_id=?2 AND deleted_at IS NULL",
    ] {
        tx.execute(query, params![now, b.id]).map_err(sql_error)?;
    }
    for (index, c) in b.cards.iter().enumerate() {
        scoped(tx.execute("INSERT INTO board_items(id,project_id,board_id,work_id,node_id,asset_id,asset_version_id,x,y,width,height,z_index,display_json,created_at,updated_at)
            VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?14)
            ON CONFLICT(id) DO UPDATE SET node_id=excluded.node_id,asset_id=excluded.asset_id,asset_version_id=excluded.asset_version_id,
            x=excluded.x,y=excluded.y,width=excluded.width,height=excluded.height,z_index=excluded.z_index,display_json=excluded.display_json,
            updated_at=max(updated_at,excluded.updated_at),deleted_at=NULL WHERE board_id=excluded.board_id",
            params![c.id,project,b.id,b.work_id,c.node_id,c.asset_id,c.version_id,c.x,c.y,c.width,c.height,index as i64,json!(c.display).to_string(),now]))?;
    }
    for e in &b.connections {
        scoped(tx.execute("INSERT INTO board_connections(id,board_id,source_item_id,target_item_id,connection_type,label,created_at,updated_at)
            VALUES(?1,?2,?3,?4,?5,?6,?7,?7) ON CONFLICT(id) DO UPDATE SET source_item_id=excluded.source_item_id,
            target_item_id=excluded.target_item_id,connection_type=excluded.connection_type,label=excluded.label,
            updated_at=max(updated_at,excluded.updated_at),deleted_at=NULL WHERE board_id=excluded.board_id",
            params![e.id,b.id,e.source_id,e.target_id,e.connection_type,e.label,now]))?;
    }
    Ok(())
}
