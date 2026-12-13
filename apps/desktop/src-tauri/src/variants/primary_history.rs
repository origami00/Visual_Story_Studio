//! A primary switch changes two variants. Bind the second revision to its
//! own operation in the same command group. Earlier clients captured both
//! revisions but stored only the forward and inverse of the switch.
use super::*;

const BAD: &str = "HISTORY_INVALID";

fn seal(id: &str, hash: &str, previous: &str, revision: i64) -> Value {
    json!({"id":id,"hash":hash,"variantId":previous,"revision":revision})
}

pub(super) fn receipt(
    tx: &Transaction<'_>,
    transaction: &str,
    previous: &Variant,
) -> Result<Value, String> {
    let (id, hash): (String, String) = tx
        .query_row(
            "SELECT id,snapshot_hash FROM revisions
         WHERE environment_id='development' AND project_id=?1 AND transaction_id=?2
         AND subject_type='content_variant' AND subject_id=?3 AND revision_kind='manual'",
            params![previous.project_id, transaction, previous.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(sql_error)?;
    Ok(seal(
        &id,
        &hash,
        &previous.id,
        previous.revision.checked_add(1).ok_or(BAD)?,
    ))
}

fn changes(stamp: &Value, promoted: &str) -> Result<(String, String), String> {
    let revision = stamp["revision"].as_i64().filter(|v| *v > 1).ok_or(BAD)?;
    Ok((
        json!({"primary":false,"replacedBy":promoted,"evidence":stamp}).to_string(),
        json!({"primary":true,"revision":revision-1}).to_string(),
    ))
}

// Called between the insertion of sequence 1 and the session closing.
// The previous variant shares its command's group but never its command ID.
pub(crate) fn record_demotion(
    tx: &Transaction<'_>,
    operation: &str,
    promoted: &str,
    result: &Value,
) -> Result<(), String> {
    let Some(stamp) = result.get("demotion") else {
        return Ok(());
    };
    let previous = stamp["variantId"].as_str().ok_or(BAD)?;
    let (forward, inverse) = changes(stamp, promoted)?;
    require_one(tx.execute(
        "INSERT INTO edit_operations(id,environment_id,project_id,session_id,transaction_id,
         operation_group_id,sequence_no,target_type,target_id,operation_type,operation_data_json,
         inverse_data_json,source,command_id,created_at)
         SELECT ?1,environment_id,project_id,session_id,transaction_id,operation_group_id,
         2,'content_variant',?2,'variant.demote',?3,?4,source,NULL,created_at
         FROM edit_operations WHERE id=?5 AND target_type='content_variant'
         AND operation_type='variant.primary' AND target_id=?6 AND sequence_no=1",
        params![
            ids::new_id()?,
            previous,
            forward,
            inverse,
            operation,
            promoted
        ],
    ))
}

pub(super) fn verify(
    db: &Connection,
    project: &str,
    work: &str,
    previous: &str,
    transaction: &str,
    expected_version_id: Option<&str>,
) -> Result<(), String> {
    // There must be exactly one promoted version and one demoted version.
    // Do not treat sharing a transaction UUID alone as proof of a revision.
    let mut stmt = db
        .prepare(
            "SELECT r.result_json,o.operation_data_json,o.inverse_data_json,
                a.id,a.snapshot_json,a.snapshot_hash,b.snapshot_json,b.snapshot_hash,
                o.target_id,s.id,o.operation_group_id,o.created_at,n.id
         FROM command_receipts r
         JOIN edit_operations o ON o.id=r.operation_id AND o.command_id=r.command_id
          AND o.project_id=r.project_id AND o.environment_id=r.environment_id
          AND o.operation_type=r.command_type AND o.transaction_id=r.transaction_id
          AND o.operation_group_id=r.operation_group_id AND o.session_id=r.session_id
         JOIN edit_sessions s ON s.id=r.session_id AND s.project_id=r.project_id
          AND s.environment_id=r.environment_id AND s.variant_id=o.target_id
         JOIN content_variants v ON v.id=o.target_id AND v.editor_type=s.editor_type
         JOIN content_variants old ON old.id=?4 AND old.node_id=v.node_id
         JOIN story_nodes n ON n.id=v.node_id JOIN works w ON w.id=n.work_id
         JOIN revisions a ON a.transaction_id=o.transaction_id AND a.subject_id=old.id
          AND a.subject_type='content_variant' AND a.environment_id=o.environment_id
          AND a.project_id=r.project_id AND a.revision_kind='manual' AND a.created_at=o.created_at
         JOIN revisions b ON b.transaction_id=o.transaction_id AND b.subject_id=v.id
          AND b.subject_type='content_variant' AND b.environment_id=o.environment_id
          AND b.project_id=r.project_id AND b.revision_kind='manual' AND b.created_at=o.created_at
         WHERE r.environment_id='development' AND r.project_id=?1 AND w.id=?2 AND w.project_id=?1
          AND r.transaction_id=?3 AND r.command_type='variant.primary' AND r.result_schema_version=1
          AND r.completed_at=o.created_at AND s.status='closed' AND s.document_id IS NULL
          AND s.editor_type='novel' AND old.editor_type='novel' AND v.id<>old.id
          AND o.target_type='content_variant' AND o.sequence_no=1 AND o.status='applied'
          AND o.source='user' AND a.integrity_status='verified' AND b.integrity_status='verified'
          AND a.snapshot_schema_version=1 AND b.snapshot_schema_version=1
          AND a.snapshot_scope='aggregate' AND b.snapshot_scope='aggregate'
          AND (SELECT COUNT(*) FROM revisions x WHERE x.environment_id=r.environment_id
            AND x.project_id=r.project_id AND x.transaction_id=r.transaction_id)=2
         LIMIT 2",
        )
        .map_err(sql_error)?;
    let mut rows = stmt
        .query(params![project, work, transaction, previous])
        .map_err(sql_error)?;
    let row = rows.next().map_err(sql_error)?.ok_or(BAD)?;
    let text = |i: usize| row.get::<_, String>(i).map_err(sql_error);
    let parse = |s: &str| serde_json::from_str::<Value>(s).map_err(|_| BAD.to_string());
    let result = parse(&text(0)?)?;
    let forward = parse(&text(1)?)?;
    let inverse = parse(&text(2)?)?;
    let version_id = text(3)?;
    let left = text(4)?;
    let hash = text(5)?;
    let right = text(6)?;
    let promoted = text(8)?;
    let session = text(9)?;
    let group = text(10)?;
    let now: i64 = row.get(11).map_err(sql_error)?;
    let node_id = text(12)?;
    if expected_version_id.is_some_and(|id| id != version_id)
        || hash != format!("{:x}", Sha256::digest(left.as_bytes()))
        || text(7)? != format!("{:x}", Sha256::digest(right.as_bytes()))
        || ![
            version_id.as_str(),
            promoted.as_str(),
            session.as_str(),
            group.as_str(),
            transaction,
        ]
        .into_iter()
        .all(ids::valid_id)
        || rows.next().map_err(sql_error)?.is_some()
    {
        return Err(BAD.into());
    }
    let a = parse(&left)?;
    let b = parse(&right)?;
    let mut old: Variant = serde_json::from_value(inverse["primary"].clone()).map_err(|_| BAD)?;
    let next: Variant = serde_json::from_value(forward["primary"].clone()).map_err(|_| BAD)?;
    if !old.is_primary
        || old.id != previous
        || !next.is_primary
        || next.id != promoted
        || old.node_id != node_id
        || next.node_id != node_id
        || old.node_revision.checked_add(1) != Some(next.node_revision)
        || old.project_id != project
        || next.project_id != project
        || old.work_id != work
        || next.work_id != work
        || a["schema"] != "vss.variant_snapshot.v1"
        || b["schema"] != "vss.variant_snapshot.v1"
        || forward != json!({"primary":next})
        || inverse != json!({"primary":old})
        || b["variant"] != json!(next)
    {
        return Err(BAD.into());
    }
    old.is_primary = false;
    old.revision = old.revision.checked_add(1).ok_or(BAD)?;
    if a["variant"] != json!(old) {
        return Err(BAD.into());
    }
    let mut exact = json!({"variant_id":promoted,"revision":next.revision});
    let count: i64 = db
        .query_row(
            "SELECT count(*) FROM edit_operations WHERE session_id=?1",
            [&session],
            |r| r.get(0),
        )
        .map_err(sql_error)?;
    if result.get("demotion").is_some() {
        let stamp = seal(&version_id, &hash, previous, old.revision);
        let (forward, inverse) = changes(&stamp, &promoted)?;
        let linked:bool=db.query_row(
            "SELECT EXISTS(SELECT 1 FROM edit_operations WHERE environment_id='development'
             AND project_id=?1 AND session_id=?2 AND transaction_id=?3 AND operation_group_id=?4
             AND sequence_no=2 AND target_type='content_variant' AND target_id=?5
             AND operation_type='variant.demote' AND command_id IS NULL AND created_at=?6
             AND status='applied' AND source='user' AND operation_data_json=?7 AND inverse_data_json=?8)",
            params![project,session,transaction,group,previous,now,forward,inverse],|r|r.get(0)
        ).map_err(sql_error)?;
        if count != 2 || !linked {
            return Err(BAD.into());
        }
        exact["demotion"] = stamp;
    } else if count != 1 {
        return Err(BAD.into());
    }
    if result != exact {
        return Err(BAD.into());
    }
    Ok(())
}
