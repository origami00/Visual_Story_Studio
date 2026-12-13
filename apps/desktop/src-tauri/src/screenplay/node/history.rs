//! One sealed document aggregate contains the node link and the exact
//! variant placements. Old text is immutable. A second D10 operation refers
//! to the aggregate, instead of introducing a writable duplicate draft.
use super::*;

const SCHEMA: &str = "vss.node_screenplay_snapshot.v1";
const BAD: &str = "HISTORY_INVALID";

pub(in crate::screenplay) fn capture(
    db: &Connection,
    snapshot: &Snapshot,
    owner: &Link,
) -> Result<String, String> {
    let (lines, items) = placements(db, owner)?;
    if snapshot.lines != lines || snapshot.document_id != owner.document_id {
        return Err(BAD.into());
    }
    let revision: i64 = db
        .query_row(
            "SELECT revision FROM content_variants WHERE id=?1",
            [&owner.variant_id],
            |r| r.get(0),
        )
        .map_err(sql_error)?;
    serde_json::to_string(&json!({"schema":SCHEMA,"document":snapshot,"items":items,
        "nodeLinks":[owner],"variantRevision":revision,"sections":[]}))
    .map_err(|_| BAD.into())
}

pub(crate) fn record_change(
    tx: &Transaction<'_>,
    document: &str,
    transaction: &str,
) -> Result<(), String> {
    // Save checkpoints and unrelated document-scoped edits do not mutate
    // the owned variant. The primary receipt is the only replay authority.
    let Some((revision_id, revision_number, variant_id)) = tx
        .query_row(
            "SELECT r.id,r.revision_number,l.content_variant_id FROM documents d
        JOIN document_node_links l ON l.document_id=d.id
        JOIN revisions r ON r.subject_id=d.id AND r.subject_type='document'
          AND r.transaction_id=?2 AND r.environment_id='development'
        WHERE d.id=?1 AND d.settings_json=?3 AND r.revision_kind<>'pre_restore'
        ORDER BY r.revision_number DESC LIMIT 1",
            params![document, transaction, SETTINGS],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()
        .map_err(sql_error)?
    else {
        return Ok(());
    };
    let forward = json!({"schema":SCHEMA,"documentId":document,"aggregateRevisionId":revision_id,
        "variantId":variant_id})
    .to_string();
    let inverse = if revision_number == 1 {
        json!({"variantId":variant_id,"archive":true})
    } else {
        let parent: String = tx
            .query_row(
                "SELECT parent_revision_id FROM revisions WHERE id=?1",
                [&revision_id],
                |r| r.get(0),
            )
            .map_err(sql_error)?;
        json!({"schema":SCHEMA,"documentId":document,"aggregateRevisionId":parent,"variantId":variant_id})
    };
    require_one(tx.execute("INSERT INTO edit_operations
        (id,environment_id,project_id,session_id,transaction_id,operation_group_id,sequence_no,
         target_type,target_id,operation_type,operation_data_json,inverse_data_json,source,created_at)
        SELECT ?1,o.environment_id,o.project_id,o.session_id,o.transaction_id,o.operation_group_id,
          (SELECT max(sequence_no)+1 FROM edit_operations WHERE session_id=o.session_id),
          'content_variant',?2,'screenplay.variant_content',?3,?4,o.source,o.created_at
        FROM edit_operations o WHERE o.transaction_id=?5 AND o.target_type='document'
          AND o.target_id=?6 AND o.sequence_no=1 AND o.command_id IS NOT NULL",
        params![ids::new_id()?,variant_id,forward,inverse.to_string(),transaction,document]))
}

pub(crate) fn verify_snapshot(
    db: &Connection,
    owner: &Link,
    snapshot: &Snapshot,
    value: &Value,
    transaction: &str,
) -> Result<(), String> {
    let revision = value["variantRevision"].as_i64().ok_or(BAD)?;
    if value["schema"] != SCHEMA
        || value["nodeLinks"] != json!([owner])
        || !(1..=MAX).contains(&revision)
    {
        return Err(BAD.into());
    }
    let bound:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM edit_operations o
       JOIN edit_operations a ON a.session_id=o.session_id AND a.transaction_id=o.transaction_id
        AND a.project_id=o.project_id AND a.operation_group_id=o.operation_group_id
        AND a.environment_id=o.environment_id AND a.sequence_no=1
       JOIN content_variants v ON v.id=o.target_id
       JOIN command_receipts r ON r.operation_id=a.id AND r.command_id=a.command_id
        AND r.session_id=a.session_id AND r.operation_group_id=a.operation_group_id
        AND r.transaction_id=a.transaction_id AND r.project_id=a.project_id AND r.environment_id=a.environment_id
       JOIN revisions rev ON rev.id=json_extract(o.operation_data_json,'$.aggregateRevisionId')
        AND rev.subject_id=a.target_id AND rev.subject_type='document' AND rev.transaction_id=o.transaction_id
        AND rev.project_id=o.project_id AND rev.environment_id=o.environment_id
       WHERE o.transaction_id=?1 AND o.target_type='content_variant' AND o.target_id=?2
        AND a.target_type='document' AND a.target_id=?3 AND o.project_id=?4
        AND o.environment_id='development' AND o.operation_type='screenplay.variant_content'
        AND o.sequence_no>1 AND o.command_id IS NULL AND v.revision>=?5
        AND json_extract(o.operation_data_json,'$.documentId')=?3
        AND json_extract(o.operation_data_json,'$.variantId')=?2
        AND json_extract(o.operation_data_json,'$.schema')=?6)",
        params![transaction,owner.variant_id,owner.document_id,snapshot.project_id,revision,SCHEMA],|r|r.get(0)).map_err(sql_error)?;
    if !bound {
        return Err(BAD.into());
    }
    let items: Vec<Item> = serde_json::from_value(value["items"].clone()).map_err(|_| BAD)?;
    if items.len() != snapshot.lines.len() {
        return Err(BAD.into());
    }
    let mut distinct = HashSet::new();
    let mut q=db.prepare_cached(
        "SELECT EXISTS(SELECT 1 FROM content_blocks b JOIN content_block_types t ON t.type_key=b.block_type
        WHERE b.id=?1 AND b.owner_variant_id=?2 AND b.origin_variant_id=?2 AND b.metadata_json=?3
         AND b.block_type=?4 AND b.content_json=?5 AND b.revision=1 AND b.deleted_at IS NULL
         AND t.category='text' AND t.is_container=0 AND t.schema_version=1 AND t.schema_json IS NULL)"
    ).map_err(sql_error)?;
    for (index, (item, line)) in items.iter().zip(&snapshot.lines).enumerate() {
        if item.sort_order != index as i64
            || [
                &item.document_item_id,
                &item.variant_item_id,
                &item.block_id,
            ]
            .iter()
            .any(|id| !ids::valid_id(id) || !distinct.insert(*id))
        {
            return Err(BAD.into());
        }
        let found: bool = q
            .query_row(
                params![
                    item.block_id,
                    owner.variant_id,
                    SETTINGS,
                    block_type(&line.kind),
                    serde_json::to_string(line).map_err(|_| BAD)?
                ],
                |r| r.get(0),
            )
            .map_err(sql_error)?;
        if !found {
            return Err(BAD.into());
        }
    }
    Ok(())
}
