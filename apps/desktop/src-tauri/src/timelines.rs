use crate::{
    ids,
    save::{self, Command, Effect},
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub(crate) mod proof;
#[cfg(test)]
mod proof_tests;
mod scale;
mod storage;
#[cfg(test)]
mod tests;

const SCOPE: &str = "TIMELINE_SCOPE_INVALID";
const REFERENCED: &str = "TIMELINE_REFERENCED";
const INVALID: &str = "COMMAND_INVALID";
const MISSING: &str = "TARGET_NOT_FOUND";
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Timeline {
    id: String,
    world_id: String,
    name: String,
    description: String,
    parent_timeline_id: Option<String>,
    branch_event_id: Option<String>,
    time_model: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct EventTime {
    id: String,
    event_id: String,
    timeline_id: String,
    local_time_label: String,
    precision: String,
    start: Option<i64>,
    end: Option<i64>,
    calendar_id: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    coordinate_read_only: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct TimeRelation {
    id: String,
    source_event_id: String,
    target_event_id: String,
    timeline_id: Option<String>,
    relation_type: String,
    description: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Transfer {
    id: String,
    source_world_id: String,
    source_timeline_id: String,
    target_world_id: String,
    target_timeline_id: String,
    trigger_event_id: String,
    transfer_type: String,
    source_event_time_id: Option<String>,
    target_event_time_id: Option<String>,
    description: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LoopEvent {
    event_id: String,
    role: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CausalLoop {
    id: String,
    name: String,
    loop_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    consistency_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin_status: Option<String>,
    description: String,
    events: Vec<LoopEvent>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct World {
    id: String,
    name: String,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct StoryEvent {
    id: String,
    title: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    archived: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Calendar {
    id: String,
    name: String,
    world_id: Option<String>,
    status: String,
    schema_version: i64,
    epoch: String,
    units: String,
    conversion: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct TemporalRule {
    id: String,
    scope: String,
    world_id: Option<String>,
    line_id: Option<String>,
    name: String,
    description: String,
    status: String,
    priority: i64,
    schema_version: i64,
    conditions: String,
    consequences: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Graph {
    revision: i64,
    worlds: Vec<World>,
    events: Vec<StoryEvent>,
    calendars: Vec<Calendar>,
    timelines: Vec<Timeline>,
    event_times: Vec<EventTime>,
    time_relations: Vec<TimeRelation>,
    transfers: Vec<Transfer>,
    loops: Vec<CausalLoop>,
    rules: Vec<TemporalRule>,
}

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Action {
    PutTimeline { timeline: Timeline },
    PutEventTime { event_time: EventTime },
    PutTimeRelation { relation: TimeRelation },
    PutTransfer { transfer: Transfer },
    PutLoop { r#loop: CausalLoop },
    PutTemporalRule { rule: TemporalRule },
    PutCalendar { calendar: Calendar },
    RemoveTimeline { id: String },
    RemoveEventTime { id: String },
    RemoveTimeRelation { id: String },
    RemoveTransfer { id: String },
    RemoveLoop { id: String },
    RemoveTemporalRule { id: String },
    ArchiveCalendar { id: String },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub(crate) project_id: String,
    document_id: String,
    expected_revision: i64,
    command_id: String,
    action: Action,
}

impl Action {
    fn target(&self) -> (&'static str, &'static str, &str) {
        match self {
            Self::PutTimeline { timeline } => ("timeline.put", "timeline", &timeline.id),
            Self::PutEventTime { event_time } => ("event_time.put", "event_time", &event_time.id),
            Self::PutTimeRelation { relation } => {
                ("time_relation.put", "time_relation", &relation.id)
            }
            Self::PutTransfer { transfer } => {
                ("timeline_transfer.put", "timeline_transfer", &transfer.id)
            }
            Self::PutCalendar { calendar } => ("calendar.put", "calendar", &calendar.id),
            Self::ArchiveCalendar { id } => ("calendar.archive", "calendar", id),
            Self::PutTemporalRule { rule } => ("temporal_rule.put", "temporal_rule", &rule.id),
            Self::RemoveTemporalRule { id } => ("temporal_rule.remove", "temporal_rule", id),
            Self::PutLoop { r#loop } => ("causal_loop.put", "causal_loop", &r#loop.id),
            Self::RemoveTimeline { id } => ("timeline.remove", "timeline", id),
            Self::RemoveEventTime { id } => ("event_time.remove", "event_time", id),
            Self::RemoveTimeRelation { id } => ("time_relation.remove", "time_relation", id),
            Self::RemoveTransfer { id } => ("timeline_transfer.remove", "timeline_transfer", id),
            Self::RemoveLoop { id } => ("causal_loop.remove", "causal_loop", id),
        }
    }
}

impl Graph {
    fn fact(&self, target: &str, id: &str) -> Value {
        match target {
            "timeline" => json!(self.timelines.iter().find(|row| row.id == id)),
            "event_time" => json!(self.event_times.iter().find(|row| row.id == id)),
            "time_relation" => json!(self.time_relations.iter().find(|row| row.id == id)),
            "timeline_transfer" => json!(self.transfers.iter().find(|row| row.id == id)),
            "calendar" => json!(self.calendars.iter().find(|row| row.id == id)),
            "temporal_rule" => json!(self.rules.iter().find(|row| row.id == id)),
            "causal_loop" => json!(self.loops.iter().find(|row| row.id == id)),
            _ => Value::Null,
        }
    }
}

pub(crate) fn read(db: &Connection, project: &str) -> Result<Graph, String> {
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    let graph = storage::graph(&tx, project)?;
    tx.commit().map_err(save::sql_error)?;
    Ok(graph)
}

pub(crate) fn mutate(db: &mut Connection, actor: &str, request: &Request) -> Result<Graph, String> {
    let Request {
        project_id,
        document_id,
        expected_revision,
        command_id,
        action,
    } = request;
    let (command_type, target_type, target_id) = action.target();
    if !ids::valid_id(target_id)
        || !ids::valid_id(document_id)
        || !(0..MAX_SAFE_INTEGER).contains(expected_revision)
    {
        return Err(INVALID.into());
    }
    let command = Command::new(
        project_id,
        actor,
        command_id,
        command_type,
        json!({"document_id": document_id, "expected_revision": expected_revision, "action": action}),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(save::sql_error)?;
    if let Some(receipt) = command.replay_scoped(&tx, document_id, target_type, Some(target_id))? {
        if receipt["entity_id"].as_str() != Some(target_id)
            || receipt["revision"].as_i64() != Some(expected_revision + 1)
        {
            return Err("HISTORY_INVALID".into());
        }
        let graph = storage::graph(&tx, project_id)?;
        tx.commit().map_err(save::sql_error)?;
        return Ok(graph);
    }
    let current = storage::graph(&tx, project_id)?;
    if current.revision != *expected_revision {
        return Err("REVISION_CONFLICT".into());
    }
    let previous = current.fact(target_type, target_id);
    let now = ids::now_ms();
    storage::apply(&tx, project_id, &current, action, now)?;
    save::require_one(tx.execute(
        "UPDATE projects SET timeline_graph_revision=timeline_graph_revision+1
         WHERE id=?1 AND deleted_at IS NULL AND timeline_graph_revision=?2",
        params![project_id, expected_revision],
    ))?;
    let next = storage::graph(&tx, project_id)?;
    command.commit_scoped(tx, document_id, target_type, target_id, now, Effect {
        group: ids::new_id()?,
        result: json!({"revision": next.revision, "entity_id": target_id}),
        forward: json!({"entity": next.fact(target_type, target_id), "revision": next.revision}),
        inverse: json!({"entity": previous, "revision": current.revision}),
    })?;
    Ok(next)
}

fn text_len(value: &str, max: usize) -> bool {
    value.chars().count() <= max
        && !value
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\r' | '\n' | '\t'))
}

fn name(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && !value.chars().any(char::is_control) && text_len(value, max)
}
