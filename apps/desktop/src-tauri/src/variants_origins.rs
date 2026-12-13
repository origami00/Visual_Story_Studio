//! Optional, backward-compatible evidence in existing immutable D03/D10 receipts.
//! No body is duplicated in the seal. Missing evidence never blocks a derivation.
use super::*;
use std::collections::{HashMap, HashSet, VecDeque};
const INVALID_ORIGIN: &str = "VARIANT_ORIGIN_INVALID";
const BUDGET: &str = "VARIANT_ORIGIN_BUDGET";
const RECORD_BYTES: usize = 64 * 1024 * 1024;
const TEXT_BYTES: usize = 12 * 1024 * 1024;
const RELATIONS: &[&str] = &["derived_from", "copied_from", "translated_from"];
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Point {
    history_id: String,
    number: i64,
    parent_revision_id: Option<String>,
    transaction_id: String,
    kind: String,
    snapshot_hash: String,
    text_hash: String,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Seal {
    schema: String,
    actor_id: String,
    request: Create,
    source: Point,
    target: Point,
    variant_relation_id: String,
    block_relation_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    variant_id: String,
    #[serde(default)]
    origin: Option<Seal>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Operation {
    created: Variant,
    #[serde(default)]
    origin: Option<Seal>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Snapshot {
    schema: String,
    variant: Variant,
    item: Item,
    block: Block,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Item {
    id: String,
    variant_id: String,
    content_block_id: String,
    sort_order: i64,
    parent_item_id: Option<String>,
    inclusion_mode: String,
    display_settings: Empty,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Block {
    id: String,
    origin_variant_id: String,
    owner_variant_id: String,
    revision: i64,
    block_type: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub project_id: String,
    pub work_id: String,
    pub node_id: String,
    pub current_variant_id: String,
    pub expected_revision: i64,
    pub expected_block_revision: i64,
    pub source_variant_id: String,
    pub derived_variant_id: String,
    pub relation_type: String,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Verified {
    source: Version,
    current: Variant,
    derived_variant_id: String,
    derived_name: String,
    relation_type: String,
    command_id: String,
    source_snapshot_hash: String,
    source_text_hash: String,
    initial_history_id: String,
    current_history_id: String,
}
#[derive(Debug, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Inspection {
    Verified { proof: Box<Verified> },
    Unavailable { reason: &'static str },
}
fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}
fn strict<T: serde::de::DeserializeOwned>(raw: &str) -> Result<T, String> {
    if raw.len() > RECORD_BYTES {
        return Err(BUDGET.into());
    }
    serde_json::from_str(raw).map_err(|_| INVALID_ORIGIN.into())
}
fn same_state(a: &Variant, b: &Variant) -> bool {
    // Node revision also changes when another draft is created. It is not the
    // source document's revision and must not manufacture a missing checkpoint.
    a.id == b.id
        && a.node_id == b.node_id
        && a.work_id == b.work_id
        && a.project_id == b.project_id
        && a.name == b.name
        && a.revision == b.revision
        && a.block_id == b.block_id
        && a.block_revision == b.block_revision
        && a.owner_variant_id == b.owner_variant_id
        && a.reference == b.reference
        && a.is_primary == b.is_primary
        && a.text == b.text
}
fn point(
    db: &Connection,
    project: &str,
    work: &str,
    variant: &str,
    id: &str,
    linked: bool,
) -> Result<(Point, Snapshot), String> {
    let (number,parent,transaction,kind,raw,hash):(i64,Option<String>,String,String,String,String)=db.query_row(
      "SELECT revision_number,parent_revision_id,transaction_id,revision_kind,snapshot_json,snapshot_hash FROM revisions WHERE id=?1 AND environment_id='development' AND project_id=?2 AND subject_type='content_variant' AND subject_id=?3 AND snapshot_scope='aggregate' AND snapshot_schema_version=1 AND integrity_status='verified'",
      params![id,project,variant],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).map_err(sql_error)?;
    if raw.len() > RECORD_BYTES {
        return Err(BUDGET.into());
    }
    if !ids::valid_id(id) || !ids::valid_id(&transaction) || number < 1 || hash != digest(&raw) {
        return Err(INVALID_ORIGIN.into());
    }
    let snapshot: Snapshot = strict(&raw)?;
    let v = &snapshot.variant;
    if snapshot.schema != "vss.variant_snapshot.v1"
        || v.id != variant
        || v.project_id != project
        || v.work_id != work
        || snapshot.item.variant_id != variant
        || snapshot.item.content_block_id != v.block_id
        || !ids::valid_id(&snapshot.item.id)
        || snapshot.item.sort_order != 0
        || snapshot.item.parent_item_id.is_some()
        || snapshot.item.inclusion_mode != if v.reference { "reference" } else { "owned" }
        || snapshot.block.id != v.block_id
        || snapshot.block.owner_variant_id != v.owner_variant_id
        || snapshot.block.revision != v.block_revision
        || snapshot.block.block_type != BLOCK
        || !ids::valid_id(&snapshot.block.origin_variant_id)
    {
        return Err(INVALID_ORIGIN.into());
    }
    let _ = &snapshot.item.display_settings;
    if number == 1 {
        if parent.is_some() || kind != "initial" {
            return Err(INVALID_ORIGIN.into());
        }
    } else {
        let valid:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM revisions WHERE id=?1 AND environment_id='development' AND project_id=?2 AND subject_type='content_variant' AND subject_id=?3 AND revision_number=?4)",params![parent,project,variant,number-1],|r|r.get(0)).map_err(sql_error)?;
        if !valid {
            return Err(INVALID_ORIGIN.into());
        }
    }
    if linked {
        // Reuse the same trusted history reader as advanced merge, including
        // real content_variant session/document/transaction binding.
        let checked = history_version(db, project, work, variant, id)?;
        if checked.snapshot != snapshot.variant {
            return Err(INVALID_ORIGIN.into());
        }
    }
    Ok((
        Point {
            history_id: id.into(),
            number,
            parent_revision_id: parent,
            transaction_id: transaction,
            kind,
            snapshot_hash: hash,
            text_hash: digest(&v.text),
        },
        snapshot,
    ))
}
pub(super) fn source_point(db: &Connection, v: &Variant) -> Result<Point, String> {
    let id:String=db.query_row("SELECT id FROM revisions WHERE environment_id='development' AND project_id=?1 AND subject_type='content_variant' AND subject_id=?2 ORDER BY revision_number DESC LIMIT 1",params![v.project_id,v.id],|r|r.get(0)).map_err(sql_error)?;
    let (point, snapshot) = point(db, &v.project_id, &v.work_id, &v.id, &id, true)?;
    if !same_state(v, &snapshot.variant) {
        return Err(INVALID_ORIGIN.into());
    }
    Ok(point)
}
pub(super) fn seal(
    db: &Connection,
    actor: &str,
    request: &Create,
    source: Option<Point>,
    target: &Variant,
    transaction: &str,
    relations: Option<(&str, &str)>,
) -> Option<Seal> {
    if request.mode != "copy" {
        return None;
    }
    let source = source?;
    let (variant_relation_id, block_relation_id) = relations?;
    let id:String=db.query_row("SELECT id FROM revisions WHERE environment_id='development' AND project_id=?1 AND subject_type='content_variant' AND subject_id=?2 AND transaction_id=?3 AND revision_kind='initial' AND revision_number=1",params![target.project_id,target.id,transaction],|r|r.get(0)).ok()?;
    let (target_point, snapshot) = point(
        db,
        &target.project_id,
        &target.work_id,
        &target.id,
        &id,
        false,
    )
    .ok()?;
    if snapshot.variant != *target || source.text_hash != target_point.text_hash {
        return None;
    }
    Some(Seal {
        schema: "vss.variant_origin.v1".into(),
        actor_id: actor.into(),
        request: request.clone(),
        source,
        target: target_point,
        variant_relation_id: variant_relation_id.into(),
        block_relation_id: block_relation_id.into(),
    })
}
fn reachable(db: &Connection, work: &str, source: &str, target: &str) -> Result<bool, String> {
    let mut query=db.prepare("SELECT r.source_variant_id,r.target_variant_id FROM variant_relations r JOIN content_variants a ON a.id=r.source_variant_id JOIN story_nodes n ON n.id=a.node_id JOIN content_variants b ON b.id=r.target_variant_id JOIN story_nodes m ON m.id=b.node_id WHERE n.work_id=?1 AND m.work_id=?1 AND r.relation_type IN('derived_from','copied_from','translated_from') LIMIT 8193").map_err(sql_error)?;
    let rows = query
        .query_map([work], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(sql_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_error)?;
    if rows.len() > 8192 {
        return Err(BUDGET.into());
    }
    let mut children: HashMap<String, Vec<String>> = HashMap::new();
    for (a, b) in rows {
        children.entry(a).or_default().push(b)
    }
    let mut seen = HashSet::new();
    let mut pending = VecDeque::from([source.to_owned()]);
    while let Some(id) = pending.pop_front() {
        if !seen.insert(id.clone()) {
            continue;
        }
        if seen.len() > 2048 {
            return Err(BUDGET.into());
        }
        if id == target {
            return Ok(true);
        }
        if let Some(next) = children.get(&id) {
            pending.extend(next.iter().cloned())
        }
    }
    Ok(false)
}
fn verified(
    db: &Connection,
    project: &str,
    request: &Request,
    current: Variant,
) -> Result<Inspection, String> {
    let derived = get(db, project, &request.work_id, &request.derived_variant_id)?;
    let source = get(db, project, &request.work_id, &request.source_variant_id)?;
    if source.text.len() > TEXT_BYTES || current.text.len() > TEXT_BYTES {
        return Err(BUDGET.into());
    }
    if !reachable(db, &request.work_id, &derived.id, &current.id)? {
        return Err(INVALID_ORIGIN.into());
    }
    let relation:String=db.query_row("SELECT id FROM variant_relations WHERE source_variant_id=?1 AND target_variant_id=?2 AND relation_type=?3",params![source.id,derived.id,request.relation_type],|r|r.get(0)).map_err(sql_error)?;
    let mut query=db.prepare("SELECT r.result_json,o.operation_data_json,r.command_id,r.transaction_id,r.operation_group_id FROM command_receipts r JOIN edit_operations o ON o.id=r.operation_id AND o.environment_id=r.environment_id AND o.project_id=r.project_id WHERE r.environment_id='development' AND r.project_id=?1 AND r.command_type='variant.create' AND o.target_type='content_variant' AND o.target_id=?2 LIMIT 2").map_err(sql_error)?;
    let records = query
        .query_map(params![project, derived.id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })
        .map_err(sql_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_error)?;
    if records.len() != 1 {
        return Err(INVALID_ORIGIN.into());
    }
    let (raw, operation, command_id, transaction, group) = &records[0];
    let reply: Receipt = strict(raw)?;
    let Some(seal) = reply.origin else {
        return Ok(Inspection::Unavailable {
            reason: "missingEvidence",
        });
    };
    let operation: Operation = strict(operation)?;
    if reply.variant_id != derived.id
        || operation.origin.as_ref() != Some(&seal)
        || seal.schema != "vss.variant_origin.v1"
        || seal.variant_relation_id != relation
        || seal.request.project_id != project
        || seal.request.work_id != request.work_id
        || seal.request.node_id != derived.node_id
        || seal.request.source_variant_id.as_deref() != Some(&source.id)
        || seal.request.mode != "copy"
        || seal.request.relation_type.as_deref() != Some(&request.relation_type)
        || seal.request.command_id != *command_id
    {
        return Err(INVALID_ORIGIN.into());
    }
    // Preserve and reuse original request digest + sealed replay checks. New
    // evidence is not a way to bypass old receipt/session/document validation.
    Command::new(
        project,
        &seal.actor_id,
        command_id,
        "variant.create",
        json!(seal.request),
    )?
    .replay(db)?
    .ok_or(INVALID_ORIGIN)?;
    let (source_point, source_snapshot) = point(
        db,
        project,
        &request.work_id,
        &source.id,
        &seal.source.history_id,
        true,
    )?;
    let (target_point, target_snapshot) = point(
        db,
        project,
        &request.work_id,
        &derived.id,
        &seal.target.history_id,
        true,
    )?;
    if source_point != seal.source
        || target_point != seal.target
        || target_point.number != 1
        || target_point.transaction_id != *transaction
        || source_snapshot.variant.node_id != source.node_id
        || target_snapshot.variant.node_id != derived.node_id
        || source_snapshot.variant.revision
            != seal
                .request
                .expected_source_revision
                .ok_or(INVALID_ORIGIN)?
        || source_snapshot.variant.block_revision
            != seal
                .request
                .expected_source_block_revision
                .ok_or(INVALID_ORIGIN)?
        || operation.created != target_snapshot.variant
        || target_snapshot.variant.revision != 1
        || target_snapshot.variant.block_revision != 1
        || target_snapshot.variant.reference
        || target_snapshot.variant.owner_variant_id != derived.id
        || target_snapshot.variant.node_revision
            != seal
                .request
                .expected_node_revision
                .checked_add(1)
                .ok_or(INVALID_ORIGIN)?
        || source_point.text_hash != target_point.text_hash
        || source_snapshot.variant.text != target_snapshot.variant.text
    {
        return Err(INVALID_ORIGIN.into());
    }
    let block_link:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM content_block_relations WHERE id=?1 AND source_block_id=?2 AND target_block_id=?3 AND relation_type='copied_from' AND operation_group_id=?4)",params![seal.block_relation_id,source_snapshot.block.id,target_snapshot.block.id,group],|r|r.get(0)).map_err(sql_error)?;
    if !block_link {
        return Err(INVALID_ORIGIN.into());
    }
    for snapshot in [&source_snapshot, &target_snapshot] {
        let physical:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM content_blocks b JOIN content_variants v ON v.id=b.owner_variant_id JOIN story_nodes n ON n.id=v.node_id JOIN works w ON w.id=n.work_id WHERE b.id=?1 AND b.origin_variant_id=?2 AND b.owner_variant_id=?3 AND b.block_type=?4 AND n.work_id=?5 AND w.project_id=?6)",params![snapshot.block.id,snapshot.block.origin_variant_id,snapshot.block.owner_variant_id,BLOCK,request.work_id,project],|r|r.get(0)).map_err(sql_error)?;
        if !physical {
            return Err(INVALID_ORIGIN.into());
        }
    }
    let current_point = self::source_point(db, &current)?;
    if source_snapshot
        .variant
        .text
        .len()
        .saturating_add(current.text.len())
        > TEXT_BYTES
    {
        return Err(BUDGET.into());
    }
    Ok(Inspection::Verified {
        proof: Box::new(Verified {
            source: Version {
                id: source_point.history_id,
                number: source_point.number,
                kind: source_point.kind,
                snapshot: source_snapshot.variant,
            },
            current,
            derived_variant_id: derived.id,
            derived_name: derived.name,
            relation_type: request.relation_type.clone(),
            command_id: command_id.clone(),
            source_snapshot_hash: source_point.snapshot_hash,
            source_text_hash: source_point.text_hash,
            initial_history_id: target_point.history_id,
            current_history_id: current_point.history_id,
        }),
    })
}
pub(crate) fn inspect(
    db: &Connection,
    project: &str,
    request: &Request,
) -> Result<Inspection, String> {
    if request.project_id != project
        || !RELATIONS.contains(&request.relation_type.as_str())
        || [
            &request.work_id,
            &request.node_id,
            &request.current_variant_id,
            &request.source_variant_id,
            &request.derived_variant_id,
        ]
        .iter()
        .any(|id| !ids::valid_id(id))
    {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    let current = get(db, project, &request.work_id, &request.current_variant_id)?;
    if current.node_id != request.node_id
        || current.revision != request.expected_revision
        || current.block_revision != request.expected_block_revision
    {
        return Err(CONFLICT.into());
    }
    match verified(db, project, request, current) {
        Ok(value) => Ok(value),
        Err(error) => Ok(Inspection::Unavailable {
            reason: if error == BUDGET {
                "budgetExceeded"
            } else {
                "invalidEvidence"
            },
        }),
    }
}

#[cfg(test)]
#[path = "variants_origins_tests.rs"]
mod tests;
