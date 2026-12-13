//! D04 stores project facts separately from their use in a particular work.
//! A write is serialized against the entire graph revision, including links
//! and edges. A document supplies a real edit session, never event ownership.
mod store;
#[cfg(test)]
mod tests;

use crate::{
    ids,
    save::{Command, Effect, require_one, sql_error},
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

const INVALID: &str = "COMMAND_INVALID";
const MISSING: &str = "TARGET_NOT_FOUND";
const CONFLICT: &str = "REVISION_CONFLICT";
const CORRUPT: &str = "事件网络校验失败。请保留项目并核对备份。";
const MAX_REVISION: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoryEvent {
    id: String,
    title: String,
    description: String,
    event_category: String,
    narrative_functions: Vec<String>,
    importance: u8,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkLink {
    event_id: String,
    work_id: String,
    usage_role: String,
    adaptation_note: String,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Relation {
    id: String,
    source_event_id: String,
    target_event_id: String,
    relation_type: String,
    description: String,
    is_canonical: bool,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Graph {
    revision: i64,
    events: Vec<StoryEvent>,
    work_links: Vec<WorkLink>,
    relations: Vec<Relation>,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Action {
    PutEvent { event: StoryEvent },
    PutWorkLink { link: WorkLink },
    RemoveWorkLink { event_id: String, work_id: String },
    PutRelation { relation: Relation },
    RemoveRelation { id: String },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub project_id: String,
    document_id: String,
    command_id: String,
    expected_revision: i64,
    action: Action,
}

fn label(value: &str, limit: usize) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= limit
        && !value.chars().any(char::is_control)
}

fn description(value: &str) -> bool {
    value.chars().count() <= 20_000
        && !value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
}

impl StoryEvent {
    fn valid(&self) -> bool {
        let mut names = HashSet::new();
        ids::valid_id(&self.id)
            && label(&self.title, 150)
            && description(&self.description)
            && label(&self.event_category, 64)
            && (1..=5).contains(&self.importance)
            && self.narrative_functions.len() <= 32
            && self
                .narrative_functions
                .iter()
                .all(|s| label(s, 64) && names.insert(s.trim()))
    }
}

impl WorkLink {
    fn valid(&self) -> bool {
        ids::valid_id(&self.event_id)
            && ids::valid_id(&self.work_id)
            && matches!(
                self.usage_role.as_str(),
                "primary" | "referenced" | "adapted" | "background" | "custom"
            )
            && description(&self.adaptation_note)
    }
}

impl Relation {
    fn valid(&self) -> bool {
        ids::valid_id(&self.id)
            && ids::valid_id(&self.source_event_id)
            && ids::valid_id(&self.target_event_id)
            && self.source_event_id != self.target_event_id
            && label(&self.relation_type, 64)
            && description(&self.description)
    }
}

impl Action {
    fn valid(&self) -> bool {
        match self {
            Self::PutEvent { event } => event.valid(),
            Self::PutWorkLink { link } => link.valid(),
            Self::RemoveWorkLink { event_id, work_id } => {
                ids::valid_id(event_id) && ids::valid_id(work_id)
            }
            Self::PutRelation { relation } => relation.valid(),
            Self::RemoveRelation { id } => ids::valid_id(id),
        }
    }
}

impl Graph {
    fn verify(&self) -> Result<(), String> {
        let ids: HashSet<_> = self.events.iter().map(|e| &e.id).collect();
        if !(0..=MAX_REVISION).contains(&self.revision)
            || self.events.iter().any(|e| !e.valid())
            || self
                .work_links
                .iter()
                .any(|l| !l.valid() || !ids.contains(&l.event_id))
            || self.relations.iter().any(|r| {
                !r.valid() || !ids.contains(&r.source_event_id) || !ids.contains(&r.target_event_id)
            })
        {
            return Err(CORRUPT.into());
        }
        Ok(())
    }
}

pub(crate) fn read(db: &Connection, project: &str) -> Result<Graph, String> {
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let graph = store::load(&tx, project)?;
    tx.commit().map_err(sql_error)?;
    Ok(graph)
}

// Work archiving changes the visible graph without deleting the work's facts.
// Invalidate its optimistic read token in the same transaction as the archive.
pub(crate) fn work_visibility_changed(
    tx: &rusqlite::Transaction<'_>,
    project: &str,
    work: &str,
) -> Result<(), String> {
    tx.execute(
        "UPDATE projects SET event_graph_revision=event_graph_revision+1
         WHERE id=?1 AND deleted_at IS NULL AND EXISTS (
             SELECT 1 FROM event_work_links WHERE project_id=?1 AND work_id=?2 AND status='active')",
        params![project,work],
    ).map_err(sql_error)?;
    Ok(())
}

pub(crate) fn mutate(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: &Request,
) -> Result<Graph, String> {
    if request.project_id != project
        || !ids::valid_id(&request.document_id)
        || !(0..MAX_REVISION).contains(&request.expected_revision)
        || !request.action.valid()
    {
        return Err(INVALID.into());
    }
    let command = Command::new(
        project,
        actor,
        &request.command_id,
        "event_graph.edit",
        json!({"documentId":request.document_id,"expectedRevision":request.expected_revision,"action":request.action}),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    // Work usage has a generated key. Its pair stays unique, even after
    // retirement, so an old receipt can be checked without resurrecting it.
    let link_key =
        |event: &str, work: &str| {
            tx.query_row(
            "SELECT id FROM event_work_links WHERE project_id=?1 AND event_id=?2 AND work_id=?3",
            params![project, event, work], |row| row.get::<_, String>(0),
        ).optional().map_err(sql_error)
        };
    let (target, id) = match &request.action {
        Action::PutEvent { event } => ("story_event", Some(event.id.clone())),
        Action::PutWorkLink { link } => {
            ("event_work_link", link_key(&link.event_id, &link.work_id)?)
        }
        Action::RemoveWorkLink { event_id, work_id } => {
            ("event_work_link", link_key(event_id, work_id)?)
        }
        Action::PutRelation { relation } => ("event_relation", Some(relation.id.clone())),
        Action::RemoveRelation { id } => ("event_relation", Some(id.clone())),
    };
    let previous = command.replay_scoped(&tx, &request.document_id, target, id.as_deref())?;
    let graph = store::load(&tx, project)?;
    if let Some(receipt) = previous {
        // The receipt seals a revision, not a whole manuscript-sized graph.
        // A delayed retry must never return that older view over newer edits.
        if receipt != json!({"revision":request.expected_revision+1})
            || graph.revision <= request.expected_revision
        {
            return Err("HISTORY_INVALID".into());
        }
        tx.commit().map_err(sql_error)?;
        return Ok(graph);
    }
    if graph.revision != request.expected_revision {
        return Err(CONFLICT.into());
    }
    let now = ids::now_ms();
    let change = store::apply(&tx, project, &graph, &request.action, now)?;
    let changed = tx.execute(
        "UPDATE projects SET event_graph_revision=event_graph_revision+1,updated_at=max(updated_at,?1)
         WHERE id=?2 AND deleted_at IS NULL AND event_graph_revision=?3",
        params![now, project, request.expected_revision],
    ).map_err(sql_error)?;
    if changed != 1 {
        return Err(CONFLICT.into());
    }
    let updated = store::load(&tx, project)?;
    if updated.revision != request.expected_revision + 1 {
        return Err(CORRUPT.into());
    }
    let effect = Effect {
        result: json!({"revision":updated.revision}),
        forward: json!({"revision":updated.revision,"action":request.action}),
        inverse: change.inverse,
        group: ids::new_id()?,
    };
    command.commit_scoped(
        tx,
        &request.document_id,
        change.target_type,
        &change.id,
        now,
        effect,
    )?;
    Ok(updated)
}

/// Caller owns a consistent read transaction; do not open a nested transaction.
pub(crate) fn diagnostic_view(db: &Connection, project: &str) -> Result<Graph, String> {
    store::load(db, project)
}
