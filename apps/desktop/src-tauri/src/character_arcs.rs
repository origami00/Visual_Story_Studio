use crate::{
    ids,
    save::{self, Command, Effect},
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod storage;
#[cfg(test)]
mod tests;

const SCOPE: &str = "ARC_SCOPE_INVALID";
const REFERENCED: &str = "ARC_REFERENCED";
const DUPLICATE: &str = "ARC_DUPLICATE";
const VALUE_TYPE: &str = "ARC_VALUE_TYPE";
const INVALID: &str = "COMMAND_INVALID";
const HISTORY: &str = "HISTORY_INVALID";
const MAX_SAFE: i64 = 9_007_199_254_740_991;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct State {
    id: String,
    character_id: String,
    state_category: String,
    state_name: String,
    description: String,
    value_type: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Change {
    id: String,
    character_id: String,
    state_id: String,
    event_id: String,
    before_value: Value,
    after_value: Value,
    change_description: String,
    importance: u8,
    effective_event_time_id: Option<String>,
    transfer_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Arc {
    id: String,
    character_id: String,
    initial_state: String,
    core_belief: String,
    central_conflict: String,
    transformation_direction: String,
    final_state: String,
    arc_type: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ArcReference {
    work_id: String,
    arc_id: String,
    history_id: String,
    version: i64,
    head_version: i64,
    fields: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Action {
    PutState {
        state: State,
    },
    RemoveState {
        id: String,
    },
    AppendChange {
        change: Change,
    },
    PutArc {
        arc: Arc,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reference: Option<ArcReference>,
    },
    RemoveArc {
        id: String,
    },
}

impl Action {
    fn target(&self) -> (&'static str, &'static str, &str) {
        match self {
            Self::PutState { state } => ("character_state.put", "character_state", &state.id),
            Self::RemoveState { id } => ("character_state.remove", "character_state", id),
            Self::AppendChange { change } => ("state_change.append", "state_change", &change.id),
            Self::PutArc { arc, .. } => ("character_arc.put", "character_arc", &arc.id),
            Self::RemoveArc { id } => ("character_arc.remove", "character_arc", id),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub(crate) project_id: String,
    document_id: String,
    work_id: String,
    expected_revision: i64,
    command_id: String,
    action: Action,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Graph {
    revision: i64,
    characters: Vec<Value>,
    events: Vec<Value>,
    worlds: Vec<Value>,
    timelines: Vec<Value>,
    event_times: Vec<Value>,
    transfers: Vec<Value>,
    states: Vec<Value>,
    changes: Vec<Value>,
    arcs: Vec<Value>,
    arc_history: Vec<storage::ArcVersion>,
}

pub(crate) fn read(db: &Connection, project_id: &str, work_id: &str) -> Result<Graph, String> {
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    let graph = storage::graph(&tx, project_id, work_id)?;
    tx.commit().map_err(save::sql_error)?;
    Ok(graph)
}

pub(crate) fn mutate(db: &mut Connection, actor: &str, request: &Request) -> Result<Graph, String> {
    let Request {
        project_id,
        document_id,
        work_id,
        expected_revision,
        command_id,
        action,
    } = request;
    let (command_type, target_type, target_id) = action.target();
    if ![target_id, document_id, work_id]
        .into_iter()
        .all(ids::valid_id)
        || !(0..MAX_SAFE).contains(expected_revision)
    {
        return Err(INVALID.into());
    }
    let command = Command::new(
        project_id,
        actor,
        command_id,
        command_type,
        json!({"document_id":document_id,"work_id":work_id,"expected_revision":expected_revision,"action":action}),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(save::sql_error)?;
    storage::check_work(&tx, project_id, work_id, Some(document_id))?;
    if let Some(receipt) = command.replay_scoped(&tx, document_id, target_type, Some(target_id))? {
        if receipt["entity_id"].as_str() != Some(target_id)
            || receipt["revision"].as_i64() != Some(expected_revision + 1)
        {
            return Err(HISTORY.into());
        }
        let graph = storage::graph(&tx, project_id, work_id)?;
        tx.commit().map_err(save::sql_error)?;
        return Ok(graph);
    }
    if storage::revision(&tx, project_id)? != *expected_revision {
        return Err("REVISION_CONFLICT".into());
    }
    let now = ids::now_ms();
    let (before, after) =
        storage::apply(&tx, project_id, work_id, action, command.transaction(), now)?;
    save::require_one(tx.execute(
        "UPDATE projects SET character_arc_graph_revision=character_arc_graph_revision+1
         WHERE id=?1 AND deleted_at IS NULL AND character_arc_graph_revision=?2",
        params![project_id, expected_revision],
    ))?;
    let revision = expected_revision + 1;
    let mut forward = json!({"entity":after,"revision":revision});
    if let Action::PutArc {
        reference: Some(reference),
        ..
    } = action
    {
        forward["arcReference"] = json!(reference);
    }
    command.commit_scoped(
        tx,
        document_id,
        target_type,
        target_id,
        now,
        Effect {
            group: ids::new_id()?,
            result: json!({"entity_id":target_id,"revision":revision}),
            forward,
            inverse: json!({"entity":before,"revision":expected_revision}),
        },
    )?;
    // The history view verifies the new receipt and operation after commit.
    read(db, project_id, work_id).map_err(|_| "MIGRATION_COMMIT_UNKNOWN".into())
}

fn require(test: bool, error: &str) -> Result<(), String> {
    if test { Ok(()) } else { Err(error.to_owned()) }
}

fn text(value: &str, max: usize) -> bool {
    value.chars().count() <= max
        && !value
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\r' | '\n' | '\t'))
}

fn name(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && !value.chars().any(char::is_control) && text(value, max)
}

/// A read-only projection within the diagnostic service's consistent snapshot.
pub(crate) fn diagnostic_view(db: &Connection, project: &str, work: &str) -> Result<Graph, String> {
    storage::graph(db, project, work)
}
