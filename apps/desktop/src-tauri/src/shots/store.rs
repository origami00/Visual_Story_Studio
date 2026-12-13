use super::*;
use rusqlite::{OptionalExtension, Row, Transaction};
fn rows<T>(
    db: &Connection,
    q: &str,
    args: impl rusqlite::Params,
    map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, String> {
    db.prepare(q)
        .map_err(sql_error)?
        .query_map(args, map)
        .map_err(sql_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| "SHOT_DATA_INVALID".into())
}

pub(super) fn load(db: &Connection, project: &str, work: &str) -> Result<Graph, String> {
    let (revision,work_title)=db.query_row("SELECT w.shot_list_revision,w.name FROM works w JOIN projects p ON p.id=w.project_id WHERE
        w.id=? AND p.id=? AND p.deleted_at IS NULL AND w.archived_at IS NULL AND w.deleted_at IS NULL",params![work,project],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(sql_error)?.ok_or(SCOPE)?;
    let mut shots=rows(db,"SELECT id,title,source_type,node_id,source_board_id,source_item_id,duration_ms,production_status,brief_json
        FROM production_shots WHERE work_id=? AND deleted_at IS NULL ORDER BY sort_order",[work],|r|Ok(Shot{
            id:r.get(0)?,title:r.get(1)?,source_type:r.get(2)?,node_id:r.get(3)?,source_board_id:r.get(4)?,source_item_id:r.get(5)?,duration_ms:r.get(6)?,
            production_status:r.get(7)?,brief:serde_json::from_str(&r.get::<_,String>(8)?).map_err(|_|rusqlite::Error::InvalidQuery)?,pins:vec![]
        }))?;
    for s in &mut shots {
        s.pins = rows(
            db,
            "SELECT asset_id,version_id,usage_role FROM shot_asset_pins WHERE shot_id=? ORDER BY sort_order",
            [&s.id],
            |r| {
                Ok(Pin {
                    asset_id: r.get(0)?,
                    version_id: r.get(1)?,
                    usage_role: r.get(2)?,
                })
            },
        )?;
        if !s.valid() {
            return Err("SHOT_DATA_INVALID".into());
        }
    }
    let nodes = rows(
        db,
        "SELECT id,title FROM story_nodes WHERE work_id=? AND deleted_at IS NULL AND status<>'archived' ORDER BY title,id",
        [work],
        |r| {
            Ok(Node {
                id: r.get(0)?,
                title: r.get(1)?,
            })
        },
    )?;
    let mut sources=rows(db,"SELECT b.id,b.title,b.board_type,b.revision,c.id,json_extract(c.display_json,'$.title'),json_extract(c.display_json,'$.description'),
        c.node_id,c.asset_id,c.asset_version_id,(b.status='active' AND c.deleted_at IS NULL AND json_extract(c.display_json,'$.kind')='shot') AS selectable
        FROM visual_boards b JOIN board_items c ON c.board_id=b.id AND c.project_id=b.project_id
        WHERE b.project_id=?1 AND (b.work_id IS NULL OR b.work_id=?2) AND
        (selectable OR c.id IN (SELECT source_item_id FROM production_shots WHERE work_id=?2 AND deleted_at IS NULL AND source_item_id IS NOT NULL))
        ORDER BY b.title,b.id,c.z_index",params![project,work],|r|Ok(Source{
            board_id:r.get(0)?,board_title:r.get(1)?,board_type:r.get(2)?,board_revision:r.get(3)?,item_id:r.get(4)?,title:r.get(5)?,description:r.get(6)?,node_id:r.get(7)?,asset_id:r.get(8)?,version_id:r.get(9)?,active:r.get(10)?,fingerprint:String::new()
        }))?;
    for source in &mut sources {
        source.fingerprint = source_review::fingerprint(source);
    }
    let assets=rows(db,"SELECT v.asset_id,v.id,i.title,v.version_no,f.mime_type,f.availability_status FROM asset_library_versions v
        JOIN asset_library_items i ON i.asset_id=v.asset_id AND i.project_id=v.project_id JOIN assets f ON f.id=v.file_asset_id AND f.project_id=v.project_id
        WHERE v.project_id=? AND f.deleted_at IS NULL ORDER BY i.title,i.asset_id,v.version_no DESC",[project],|r|Ok(Version{
            asset_id:r.get(0)?,version_id:r.get(1)?,title:r.get(2)?,version:r.get(3)?,mime_type:r.get(4)?,availability:r.get(5)?
        }))?;
    Ok(Graph {
        revision,
        work_title,
        shots,
        nodes,
        sources,
        assets,
        review_evidence: Vec::new(),
    })
}

pub(super) fn load_with_reviews(
    db: &Connection,
    project: &str,
    work: &str,
) -> Result<Graph, String> {
    let mut graph = load(db, project, work)?;
    fill_reviews(db, project, work, &mut graph)?;
    Ok(graph)
}

pub(super) fn fill_reviews(
    db: &Connection,
    project: &str,
    work: &str,
    graph: &mut Graph,
) -> Result<(), String> {
    let approved: Vec<_> = graph
        .shots
        .iter()
        .filter(|shot| shot.production_status == "approved")
        .collect();
    graph.review_evidence =
        review_evidence::for_shots(db, project, work, &approved, graph.revision)?;
    Ok(())
}

pub(super) fn put(
    tx: &Transaction<'_>,
    project: &str,
    work: &str,
    s: &Shot,
    now: i64,
) -> Result<(), String> {
    let n=tx.execute("INSERT INTO production_shots(id,project_id,work_id,title,source_type,node_id,source_board_id,source_item_id,duration_ms,production_status,brief_json,sort_order,created_at,updated_at)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,(SELECT coalesce(max(sort_order)+1,0) FROM production_shots WHERE work_id=?3 AND deleted_at IS NULL),?12,?12)
        ON CONFLICT(id) DO UPDATE SET title=excluded.title,source_type=excluded.source_type,node_id=excluded.node_id,source_board_id=excluded.source_board_id,
        source_item_id=excluded.source_item_id,duration_ms=excluded.duration_ms,production_status=excluded.production_status,brief_json=excluded.brief_json,
        updated_at=max(updated_at,excluded.updated_at) WHERE project_id=excluded.project_id AND work_id=excluded.work_id AND deleted_at IS NULL",
        params![s.id,project,work,s.title,s.source_type,s.node_id,s.source_board_id,s.source_item_id,s.duration_ms,s.production_status,json!(s.brief).to_string(),now]).map_err(sql_error)?;
    if n != 1 {
        return Err(SCOPE.into());
    }
    tx.execute("DELETE FROM shot_asset_pins WHERE shot_id=?", [&s.id])
        .map_err(sql_error)?;
    for (i, p) in s.pins.iter().enumerate() {
        require_one(tx.execute("INSERT INTO shot_asset_pins(shot_id,project_id,asset_id,version_id,usage_role,sort_order) VALUES(?,?,?,?,?,?)",
            params![s.id,project,p.asset_id,p.version_id,p.usage_role,i as i64]))?;
    }
    Ok(())
}
pub(super) fn reorder(tx: &Transaction<'_>, work: &str, order: &[&String]) -> Result<(), String> {
    let offset:i64=tx.query_row("SELECT coalesce(max(sort_order)+1,0) FROM production_shots WHERE work_id=? AND deleted_at IS NULL",[work],|r|r.get(0)).map_err(sql_error)?;
    tx.execute("UPDATE production_shots SET sort_order=sort_order+? WHERE work_id=? AND deleted_at IS NULL",params![offset,work]).map_err(sql_error)?;
    for (i, id) in order.iter().enumerate() {
        require_one(tx.execute("UPDATE production_shots SET sort_order=? WHERE id=? AND work_id=? AND deleted_at IS NULL",params![i as i64,id,work]))?
    }
    Ok(())
}
