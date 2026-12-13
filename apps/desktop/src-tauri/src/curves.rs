//! D08 samples real direct-child StoryNodes. Authored scores and automatic
//! candidates remain separate; the latter carry verifiable input provenance.
mod analysis;
#[cfg(test)]
mod comparison_tests;
pub(crate) mod evidence;
#[cfg(test)]
mod evidence_tests;
mod history;
mod store;
#[cfg(test)]
mod tests;

use crate::{
    ids,
    save::{Command, Effect, require_one as one, sql_error as sql},
};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

const MAX: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;
const INVALID: &str = "COMMAND_INVALID";
const MISSING: &str = "TARGET_NOT_FOUND";
const CONFLICT: &str = "REVISION_CONFLICT";
const CORRUPT: &str = "曲线数据或采样归属校验失败，请保留项目并核对备份。";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DefinitionData {
    template_id: Option<String>,
    name: String,
    metric_type: String,
    description: String,
    scale_min: f64,
    scale_max: f64,
    aggregation_method: String,
    direction: String,
    applicable_level_types: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Definition {
    id: String,
    revision: i64,
    is_system: bool,
    #[serde(flatten)]
    data: DefinitionData,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Node {
    id: String,
    parent_id: Option<String>,
    template_id: String,
    level_id: String,
    level_name: String,
    level_index: i64,
    node_type: String,
    allow_children: bool,
    title: String,
    order: i64,
    archived: bool,
    revision: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Series {
    id: String,
    parent_node_id: String,
    definition_id: String,
    name: String,
    revision: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Point {
    id: String,
    series_id: String,
    node_id: String,
    value: f64,
    weight: f64,
    source_type: String,
    locked: bool,
    annotation: String,
    is_turning_point: bool,
    revision: i64,
    derived_value: Option<f64>,
    provenance: Option<analysis::Provenance>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Sample {
    node_id: String,
    title: String,
    order: i64,
    point: Option<Point>,
    trusted: bool,
    candidate_trusted: bool,
    reason: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Analysis {
    series_id: String,
    samples: Vec<Sample>,
    total: usize,
    scored: usize,
    missing: usize,
    stale: usize,
    minimum: Option<f64>,
    maximum: Option<f64>,
    mean: Option<f64>,
    first: Option<f64>,
    last: Option<f64>,
    delta: Option<f64>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HistoryEntry {
    id: String,
    name: String,
    revision: i64,
    created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CurveView {
    project_id: String,
    document_id: String,
    work_id: String,
    work_title: String,
    template_id: Option<String>,
    revision: i64,
    structure_revision: i64,
    nodes: Vec<Node>,
    definitions: Vec<Definition>,
    series: Vec<Series>,
    points: Vec<Point>,
    analysis: Vec<Analysis>,
    history: Vec<HistoryEntry>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SampleInput {
    node_id: String,
    value: f64,
    weight: f64,
    locked: bool,
    annotation: String,
    is_turning_point: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Action {
    CreateDefinition {
        data: DefinitionData,
    },
    EditDefinition {
        id: String,
        expected_revision: i64,
        data: DefinitionData,
    },
    CreateSeries {
        parent_node_id: String,
        definition_id: String,
        name: String,
    },
    SetPoints {
        series_id: String,
        points: Vec<SampleInput>,
    },
    RemovePoint {
        series_id: String,
        node_id: String,
    },
    Aggregate {
        series_id: String,
        source_series_ids: Vec<String>,
    },
}
impl Action {
    fn name(&self) -> &'static str {
        match self {
            Self::CreateDefinition { .. } => "创建曲线指标",
            Self::EditDefinition { .. } => "编辑曲线指标",
            Self::CreateSeries { .. } => "创建曲线系列",
            Self::SetPoints { .. } => "保存节点评分",
            Self::RemovePoint { .. } => "移除节点评分",
            Self::Aggregate { .. } => "更新自动曲线候选",
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub project_id: String,
    document_id: String,
    work_id: String,
    expected_revision: i64,
    expected_structure_revision: i64,
    command_id: String,
    action: Action,
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn label(value: &str, limit: usize) -> bool {
    !value.trim().is_empty()
        && value == value.trim()
        && value.chars().count() <= limit
        && !value.chars().any(char::is_control)
}
fn text(value: &str) -> bool {
    value.chars().count() <= 20_000
        && !value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
}
fn revision(value: i64) -> bool {
    (1..=MAX).contains(&value)
}

pub(crate) fn read(
    db: &Connection,
    project: &str,
    document: &str,
    work: &str,
) -> Result<CurveView, String> {
    let tx = db.unchecked_transaction().map_err(sql)?;
    let view = store::load(&tx, project, document, work)?;
    tx.commit().map_err(sql)?;
    Ok(view)
}
pub(crate) fn preview(
    db: &Connection,
    project: &str,
    document: &str,
    work: &str,
    id: &str,
) -> Result<CurveView, String> {
    let tx = db.unchecked_transaction().map_err(sql)?;
    store::context(&tx, project, document, work)?;
    let old = history::preview(&tx, project, document, work, id)?;
    tx.commit().map_err(sql)?;
    Ok(old)
}

pub(crate) fn mutate(
    db: &Connection,
    project: &str,
    actor: &str,
    request: &Request,
    verify: impl Fn() -> Result<(), String>,
) -> Result<CurveView, String> {
    if request.project_id != project
        || !ids::valid_id(&request.document_id)
        || !ids::valid_id(&request.work_id)
        || !(0..MAX).contains(&request.expected_revision)
        || !revision(request.expected_structure_revision)
    {
        return Err(INVALID.into());
    }
    let command = Command::new(
        project,
        actor,
        &request.command_id,
        "curves.edit",
        json!({"documentId":request.document_id,
        "workId":request.work_id,"expectedRevision":request.expected_revision,"expectedStructureRevision":request.expected_structure_revision,"action":request.action}),
    )?;
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate).map_err(sql)?;
    verify()?;
    let (target_type, known_id) = match &request.action {
        Action::CreateDefinition { .. } => ("curve_definition", None),
        Action::CreateSeries { .. } => ("curve_series", None),
        Action::EditDefinition { id, .. } => ("curve_definition", Some(id.as_str())),
        Action::SetPoints { series_id, .. }
        | Action::RemovePoint { series_id, .. }
        | Action::Aggregate { series_id, .. } => ("curve_series", Some(series_id.as_str())),
    };
    // New definitions and series acquire their ID inside the transaction.
    // Their original revision seals that ID. History::preview below independently
    // validates the snapshot hash, summary, actor context and receipt chain.
    let recorded_id: Option<String> = if known_id.is_none() {
        tx.query_row(
            "SELECT json_extract(v.operation_summary,'$.targetId') FROM command_receipts r
             JOIN revisions v ON v.transaction_id=r.transaction_id AND v.project_id=r.project_id
               AND v.environment_id=r.environment_id AND v.id=json_extract(r.result_json,'$.snapshotId')
             WHERE r.project_id=?1 AND r.command_id=?2 AND r.command_type='curves.edit'
               AND r.environment_id='development' AND v.subject_type='work' AND v.subject_id=?3
               AND json_extract(v.operation_summary,'$.targetType')=?4",
            params![project,request.command_id,request.work_id,target_type], |row| row.get(0),
        ).optional().map_err(sql)?
    } else {
        None
    };
    let receipt = command.replay_scoped(
        &tx,
        &request.document_id,
        target_type,
        known_id.or(recorded_id.as_deref()),
    )?;
    let before = store::load(&tx, project, &request.document_id, &request.work_id)?;
    if let Some(receipt) = receipt {
        let id = receipt["snapshotId"].as_str().ok_or("HISTORY_INVALID")?;
        let old = history::preview(&tx, project, &request.document_id, &request.work_id, id)?;
        if old.revision != request.expected_revision + 1
            || receipt["revision"] != old.revision
            || before.revision < old.revision
        {
            return Err("HISTORY_INVALID".into());
        }
        tx.commit().map_err(sql)?;
        return Ok(before);
    }
    if before.revision != request.expected_revision
        || before.structure_revision != request.expected_structure_revision
    {
        return Err(CONFLICT.into());
    }
    let now = ids::now_ms();
    let (target_type, target_id) = store::apply(&tx, &before, &request.action, now)?;
    one(tx.execute("UPDATE projects SET curve_revision=curve_revision+1,updated_at=max(updated_at,?1) WHERE id=?2 AND curve_revision=?3 AND deleted_at IS NULL",
        params![now,project,before.revision]))?;
    let mut updated = store::load(&tx, project, &request.document_id, &request.work_id)?;
    if updated.revision != before.revision + 1
        || updated.structure_revision != before.structure_revision
        || updated.nodes != before.nodes
    {
        return Err(CORRUPT.into());
    }
    let (entry, snapshot_hash) = history::append(
        &tx,
        &command,
        &updated,
        request.action.name(),
        target_type,
        &target_id,
        now,
    )?;
    let snapshot_id = &entry.id;
    let mut previous = before;
    previous.history.clear();
    let effect = Effect {
        result: json!({"revision":updated.revision,"snapshotId":snapshot_id,"snapshotHash":snapshot_hash}),
        forward: json!({"snapshotId":snapshot_id,"snapshotHash":snapshot_hash,"action":request.action}),
        inverse: json!({"before":previous}),
        group: ids::new_id()?,
    };
    updated.history.insert(0, entry);
    verify()?;
    command.commit_scoped(
        tx,
        &request.document_id,
        target_type,
        &target_id,
        now,
        effect,
    )?;
    Ok(updated)
}

/// Reuse the domain's provenance validation in a caller-owned read transaction.
pub(crate) fn diagnostic_view(
    db: &Connection,
    project: &str,
    document: &str,
    work: &str,
) -> Result<CurveView, String> {
    store::load(db, project, document, work)
}
