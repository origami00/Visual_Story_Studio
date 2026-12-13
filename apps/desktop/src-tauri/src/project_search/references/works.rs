//! D01 relations are authored directed links. Following the reverse direction
//! does not imply that the author recorded a reciprocal link or an inverse type.
use super::{Edge, Key, Kind, MAX_BYTES, WorkRelationEvidence, read_context, sql_error};
use rusqlite::{Connection, params};

pub(super) fn read(
    db: &Connection,
    project: &str,
    work: &str,
    edges: &mut Vec<Edge>,
    bytes: &mut usize,
) -> Result<bool, String> {
    // Search also serves projects predating the optional 025 relation provider.
    let available: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='work_relations')",
            [],
            |r| r.get(0),
        )
        .map_err(sql_error)?;
    if !available {
        return Ok(false);
    }
    for (origin, destination, label) in [
        ("source_work_id", "target_work_id", "作品关系（出向）"),
        ("target_work_id", "source_work_id", "作品关系（入向）"),
    ] {
        // A revision change, even an edit restored to its original spelling,
        // must invalidate a previously displayed path. Full authored context
        // participates in the edge digest before the 160-character excerpt.
        let sql = format!(
            "SELECT r.id,r.source_work_id,r.target_work_id,r.revision,w.id,r.relation_type||' · 第 '||r.revision||' 版'||
                    CASE WHEN r.description='' THEN '' ELSE ' · '||r.description END
             FROM work_relations r JOIN works w ON w.id=r.{destination} AND w.project_id=r.project_id
             WHERE r.project_id=?1 AND r.{origin}=?2 AND r.deleted_at IS NULL
               AND w.archived_at IS NULL AND w.deleted_at IS NULL
             ORDER BY r.relation_type,r.id LIMIT 101"
        );
        let mut stmt = db.prepare_cached(&sql).map_err(sql_error)?;
        let mut rows = stmt.query(params![project, work]).map_err(sql_error)?;
        while let Some(row) = rows.next().map_err(sql_error)? {
            let proof = WorkRelationEvidence {
                id: row.get(0).map_err(sql_error)?,
                source_work_id: row.get(1).map_err(sql_error)?,
                target_work_id: row.get(2).map_err(sql_error)?,
                revision: row.get(3).map_err(sql_error)?,
            };
            let context = read_context(row, 5)?;
            *bytes += context.len()
                + proof.id.len()
                + proof.source_work_id.len()
                + proof.target_work_id.len();
            if *bytes >= MAX_BYTES {
                return Ok(true);
            }
            edges.push(Edge {
                id: proof.id.clone(),
                key: Key {
                    kind: Kind::Work,
                    id: row.get(4).map_err(sql_error)?,
                    occurrence: None,
                },
                relation: label.into(),
                context,
                work_relation: Some(proof),
            });
        }
    }
    Ok(false)
}
