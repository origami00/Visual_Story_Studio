//! Reuse current native validators; never infer an old body from live references.
use super::*;
use crate::screenplay;
const NODE: &str = "vss.node_screenplay_snapshot.v1";
pub(super) fn preflight_source(
    db: &Connection,
    project: &str,
    target: &Target,
) -> Result<(), String> {
    let (_, id, work) = subject(target);
    if ![project, id, work].iter().all(|s| ids::valid_id(s)) {
        return Err(INVALID.into());
    }
    let (editor,items,bytes):(String,i64,i64)=match target{
  Target::Variant{..}=>db.query_row("SELECT v.editor_type,(SELECT count(*) FROM content_variant_items WHERE variant_id=v.id),COALESCE((SELECT sum(length(CAST(b.content_json AS BLOB))) FROM content_variant_items i JOIN content_blocks b ON b.id=i.content_block_id WHERE i.variant_id=v.id),0) FROM content_variants v JOIN story_nodes n ON n.id=v.node_id JOIN works w ON w.id=n.work_id WHERE v.id=?1 AND w.id=?2 AND w.project_id=?3",params![id,work,project],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))),
  _=>db.query_row("SELECT d.editor_type,(SELECT count(*) FROM document_items WHERE document_id=d.id),CASE WHEN d.editor_type='assembly' THEN 0 ELSE COALESCE((SELECT sum(length(CAST(b.content_json AS BLOB))) FROM document_items i LEFT JOIN content_variant_items vi ON vi.id=i.content_variant_item_id JOIN content_blocks b ON b.id=COALESCE(i.standalone_content_block_id,vi.content_block_id) WHERE i.document_id=d.id),0) END FROM documents d JOIN works w ON w.id=d.work_id WHERE d.id=?1 AND w.id=?2 AND w.project_id=?3",params![id,work,project],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))
 }.map_err(sql_error)?;
    let expected = match target {
        Target::Novel { .. } | Target::Variant { .. } => "novel",
        Target::Screenplay { .. } => "screenplay",
        Target::Assembly { .. } => "assembly",
    };
    if editor != expected {
        return Err("HISTORY_PACK_UNSUPPORTED".into());
    }
    if !(0..=20_000).contains(&items) || bytes < 0 || bytes as usize > MAX_RAW {
        return Err(BUDGET.into());
    }
    if matches!(target, Target::Assembly { .. }) {
        let(count,total):(i64,i64)=db.query_row("SELECT count(*),COALESCE(sum(length(CAST(snapshot_json AS BLOB))),0) FROM revisions WHERE project_id=?1 AND subject_type='document' AND subject_id=?2",params![project,id],|r|Ok((r.get(0)?,r.get(1)?))).map_err(sql_error)?;
        if count > 256 || total as usize > MAX_RAW {
            return Err(BUDGET.into());
        }
    }
    Ok(())
}
pub(super) fn node_owner(
    value: &serde_json::Value,
) -> Result<Option<screenplay::node::Link>, String> {
    if value["schema"] != NODE {
        return Ok(None);
    }
    let links = value["nodeLinks"].as_array().ok_or(INVALID)?;
    if links.len() != 1 {
        return Err(INVALID.into());
    }
    let owner: screenplay::node::Link =
        serde_json::from_value(links[0].clone()).map_err(|_| INVALID)?;
    if [
        &owner.link_id,
        &owner.document_id,
        &owner.node_id,
        &owner.variant_id,
        &owner.source_variant_id,
        &owner.source_block_id,
    ]
    .iter()
    .any(|s| !ids::valid_id(s))
        || !(1..=serde_jcs::MAX_SAFE_INTEGER as i64).contains(&owner.source_revision)
        || !(1..=serde_jcs::MAX_SAFE_INTEGER as i64).contains(&owner.source_block_revision)
        || !matches!(
            owner.relation_type.as_str(),
            "derived_from" | "alternative_to"
        )
    {
        return Err(INVALID.into());
    }
    Ok(Some(owner))
}
pub(super) fn validate_script_snapshot(
    p: &Package,
    row: &Evidence,
    v: &Version,
    value: &serde_json::Value,
) -> Result<(), String> {
    let (_, document, work) = subject(&p.request.target);
    let snapshot: screenplay::Snapshot =
        serde_json::from_value(value["document"].clone()).map_err(|_| INVALID)?;
    if snapshot.kind != "screenplay"
        || snapshot.project_id != p.request.project_id
        || snapshot.work_id != work
        || snapshot.document_id != document
        || !(1..=serde_jcs::MAX_SAFE_INTEGER as i64).contains(&snapshot.revision)
        || value["sections"] != serde_json::json!([])
    {
        return Err(INVALID.into());
    }
    screenplay::validate(&snapshot.lines)?;
    let items = value["items"].as_array().ok_or(INVALID)?;
    if items.len() != snapshot.lines.len() {
        return Err(INVALID.into());
    }
    let mut ids = BTreeSet::new();
    if let Some(owner) = node_owner(value)? {
        if p.schema == "vss.history-pack.v1"
            || owner.document_id != document
            || value["variantRevision"]
                .as_i64()
                .is_none_or(|n| !(1..=serde_jcs::MAX_SAFE_INTEGER as i64).contains(&n))
        {
            return Err(INVALID.into());
        }
        for (index, item) in items.iter().enumerate() {
            for key in ["documentItemId", "variantItemId", "blockId"] {
                let id = item[key].as_str().ok_or(INVALID)?;
                if !crate::ids::valid_id(id) || !ids.insert(id) {
                    return Err(INVALID.into());
                }
            }
            if item["sortOrder"] != index {
                return Err(INVALID.into());
            }
        }
        let transaction = p.text(row, "transaction_id")?;
        let secondary = p
            .rows
            .iter()
            .find(|r| {
                r.table == "edit_operations"
                    && p.text(r, "operation_type").ok() == Some("screenplay.variant_content")
                    && p.text(r, "transaction_id").ok() == Some(transaction)
                    && p.text(r, "target_id").ok() == Some(owner.variant_id.as_str())
            })
            .ok_or(INVALID)?;
        let data = limits::value(p.text(secondary, "operation_data_json")?)?;
        let referenced = data["aggregateRevisionId"].as_str().ok_or(INVALID)?;
        if p.text(secondary, "target_type")? != "content_variant"
            || p.optional(secondary, "command_id")?.is_some()
            || p.integer(secondary, "sequence_no")? <= 1
            || data["schema"] != NODE
            || data["documentId"] != document
            || data["variantId"] != owner.variant_id
            || !p.versions.iter().any(|r| r.id == referenced)
            || !p.rows.iter().any(|r| {
                r.table == "revisions"
                    && p.text(r, "id").ok() == Some(referenced)
                    && p.text(r, "transaction_id").ok() == Some(transaction)
            })
        {
            return Err(INVALID.into());
        }
        if !p.rows.iter().any(|r| {
            r.table == "variant_relations"
                && p.text(r, "source_variant_id").ok() == Some(owner.source_variant_id.as_str())
                && p.text(r, "target_variant_id").ok() == Some(owner.variant_id.as_str())
                && p.text(r, "relation_type").ok() == Some(owner.relation_type.as_str())
        }) {
            return Err(INVALID.into());
        }
        let primary = p
            .rows
            .iter()
            .find(|r| {
                r.table == "command_receipts"
                    && p.text(r, "transaction_id").ok() == Some(transaction)
            })
            .ok_or(INVALID)?;
        for field in ["session_id", "operation_group_id"] {
            if p.text(secondary, field)? != p.text(primary, field)? {
                return Err(INVALID.into());
            }
        }
    } else {
        if value["schema"] != "vss.screenplay_snapshot.v1"
            || value["nodeLinks"] != serde_json::json!([])
        {
            return Err(INVALID.into());
        }
        let mut placements = BTreeSet::new();
        let mut blocks = BTreeSet::new();
        for (index, (item, line)) in items.iter().zip(&snapshot.lines).enumerate() {
            let placement = item["id"].as_str().ok_or(INVALID)?;
            let block = item["standaloneContentBlockId"].as_str().ok_or(INVALID)?;
            if !crate::ids::valid_id(placement)
                || !placements.insert(placement)
                || !crate::ids::valid_id(block)
                || !blocks.insert(block)
            {
                return Err(INVALID.into());
            }
            if item["documentId"] != document
                || item["sortOrder"] != index
                || item["itemType"] != "standalone_content"
                || item["originDocumentId"] != document
                || item["ownerDocumentId"] != document
                || item["blockRevision"] != 1
                || item["blockType"] != format!("vss.screenplay.{}.v1", line.kind)
            {
                return Err(INVALID.into());
            }
        }
    }
    if !v.selected {
        return Err(INVALID.into());
    }
    Ok(())
}
pub(super) fn allowed_relation(p: &Package, row: &Evidence) -> Result<bool, String> {
    let a = p.text(row, "source_variant_id")?;
    let b = p.text(row, "target_variant_id")?;
    if !ids::valid_id(a) || !ids::valid_id(b) || a == b {
        return Ok(false);
    }
    if let Target::Variant { variant_id, .. } = &p.request.target {
        return Ok(a == variant_id || b == variant_id);
    }
    if !matches!(p.request.target, Target::Screenplay { .. }) {
        return Ok(false);
    }
    for revision in p.rows.iter().filter(|r| r.table == "revisions") {
        if let Some(owner) = node_owner(&limits::value(p.text(revision, "snapshot_json")?)?)?
            && a == owner.source_variant_id
            && b == owner.variant_id
            && p.text(row, "relation_type")? == owner.relation_type
        {
            return Ok(true);
        }
    }
    Ok(false)
}
pub(super) fn scope_notes(target: &Target) -> Vec<String> {
    match target{
 Target::Assembly{..}=>vec!["此版本仅封存编排、链接与来源 ID，没有封存当时的来源正文；正文投影不可用。".into()],
 Target::Novel{..}=>vec!["此检查点没有完整批注快照。包中仅保留创建事务原有的批注操作证据，不能作为完整历史批注视图。".into()],
 Target::Screenplay{..}=>vec!["节点剧本按快照保留谱系；未记录的源正文特定版本摘要不作推断。".into()],Target::Variant{..}=>vec![]}
}
