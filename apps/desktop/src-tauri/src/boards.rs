//! Visual links express composition on a board and never change narrative facts.
pub(crate) mod handoff;
mod store;
#[cfg(test)]
pub(crate) mod tests;

use crate::{
    ids,
    save::{Command, Effect, require_one, sql_error},
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;

const INVALID: &str = "COMMAND_INVALID";
const SCOPE: &str = "BOARD_SCOPE_INVALID";
const CORRUPT: &str = "BOARD_DATA_INVALID";
const MAX_REVISION: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct View {
    x: i32,
    y: i32,
    zoom: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Display {
    kind: String,
    title: String,
    description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Card {
    id: String,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    node_id: Option<String>,
    asset_id: Option<String>,
    version_id: Option<String>,
    display: Display,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Edge {
    id: String,
    source_id: String,
    target_id: String,
    connection_type: String,
    label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Board {
    id: String,
    work_id: Option<String>,
    title: String,
    board_type: String,
    view: View,
    cards: Vec<Card>,
    connections: Vec<Edge>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
struct Node {
    id: String,
    title: String,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Image {
    asset_id: String,
    version_id: String,
    title: String,
    source_name: String,
    version: i64,
    availability: String,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct ReferenceImage {
    id: String,
    card_id: String,
    asset_id: String,
    version_id: String,
    usage_role: String,
    linked_revision: i64,
    board_revision: i64,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Graph {
    revision: i64,
    boards: Vec<Board>,
    nodes: Vec<Node>,
    assets: Vec<Image>,
    #[serde(rename = "referenceImages", skip_serializing_if = "Vec::is_empty")]
    reference_images: Vec<ReferenceImage>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub project_id: String,
    work_id: String,
    document_id: String,
    command_id: String,
    expected_revision: i64,
    board: Board,
}

fn label(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= max && !s.chars().any(char::is_control)
}
fn coordinate(v: i32) -> bool {
    (-100000..=100000).contains(&v)
}
impl Board {
    fn valid(&self) -> bool {
        let mut cards = HashSet::new();
        let mut edges = HashSet::new();
        ids::valid_id(&self.id)
            && self.work_id.as_deref().is_none_or(ids::valid_id)
            && label(&self.title, 150)
            && matches!(self.board_type.as_str(), "storyboard" | "moodboard")
            && coordinate(self.view.x)
            && coordinate(self.view.y)
            && (25..=200).contains(&self.view.zoom)
            && self.cards.iter().all(|c| {
                ids::valid_id(&c.id)
                    && cards.insert(&c.id)
                    && coordinate(c.x)
                    && coordinate(c.y)
                    && (120..=1000).contains(&c.width)
                    && (72..=800).contains(&c.height)
                    && label(&c.display.title, 150)
                    && matches!(c.display.kind.as_str(), "shot" | "note")
                    && c.display.description.chars().count() <= 20000
                    && !c
                        .display
                        .description
                        .chars()
                        .any(|v| v.is_control() && !matches!(v, '\n' | '\t' | '\r'))
                    && c.node_id.as_deref().is_none_or(ids::valid_id)
                    && (self.work_id.is_some() || c.node_id.is_none())
                    && c.asset_id.is_some() == c.version_id.is_some()
                    && c.asset_id.as_deref().is_none_or(ids::valid_id)
                    && c.version_id.as_deref().is_none_or(ids::valid_id)
            })
            && self.connections.iter().all(|e| {
                ids::valid_id(&e.id)
                    && edges.insert(&e.id)
                    && e.source_id != e.target_id
                    && cards.contains(&e.source_id)
                    && cards.contains(&e.target_id)
                    && label(&e.connection_type, 64)
                    && e.label.chars().count() <= 150
                    && !e.label.chars().any(char::is_control)
            })
    }
}

pub(crate) fn read(
    db: &Connection,
    project: &str,
    work: &str,
    reference_board: Option<&str>,
) -> Result<Graph, String> {
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let mut graph = store::load(&tx, project, work)?;
    if let Some(board_id) = reference_board {
        if !graph.boards.iter().any(|board| board.id == board_id) {
            return Err(SCOPE.into());
        }
        graph.reference_images = store::reference_images(&tx, project, board_id)?;
    }
    tx.commit().map_err(sql_error)?;
    Ok(graph)
}

pub(crate) fn save<Pin>(
    db: &mut Connection,
    project: &str,
    actor: &str,
    r: &Request,
    mut pin_image: impl FnMut(&Connection, &str, &str) -> Result<Pin, String>,
) -> Result<Graph, String> {
    if r.project_id != project
        || !ids::valid_id(&r.work_id)
        || !ids::valid_id(&r.document_id)
        || !(0..MAX_REVISION).contains(&r.expected_revision)
        || !r.board.valid()
    {
        return Err(INVALID.into());
    }
    let command = Command::new(
        project,
        actor,
        &r.command_id,
        "visual_board.save",
        json!({"workId":r.work_id,"documentId":r.document_id,"expectedRevision":r.expected_revision,"board":r.board}),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let graph = store::load(&tx, project, &r.work_id)?;
    let context:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM documents WHERE id=? AND work_id=? AND deleted_at IS NULL AND status<>'archived')",
        params![r.document_id,r.work_id],|row|row.get(0)).map_err(sql_error)?;
    if !context || r.board.work_id.as_ref().is_some_and(|w| w != &r.work_id) {
        return Err(SCOPE.into());
    }
    if let Some(receipt) =
        command.replay_scoped(&tx, &r.document_id, "visual_board", Some(&r.board.id))?
    {
        if receipt != json!({"revision":r.expected_revision+1})
            || graph.revision <= r.expected_revision
        {
            return Err("HISTORY_INVALID".into());
        }
        tx.commit().map_err(sql_error)?;
        return Ok(graph);
    }
    if graph.revision != r.expected_revision {
        return Err("REVISION_CONFLICT".into());
    }
    let before = graph.boards.iter().find(|b| b.id == r.board.id);
    let mut pins = Vec::new();
    let mut checked = HashSet::new();
    for card in &r.board.cards {
        let previous = before.and_then(|b| b.cards.iter().find(|c| c.id == card.id));
        if card.node_id.as_ref().is_some_and(|id| {
            !graph.nodes.iter().any(|n| &n.id == id)
                && previous.is_none_or(|c| c.node_id != card.node_id)
        }) {
            return Err(SCOPE.into());
        }
        if let (Some(asset), Some(version)) = (&card.asset_id, &card.version_id)
            && previous
                .is_none_or(|c| c.asset_id != card.asset_id || c.version_id != card.version_id)
            && checked.insert((asset, version))
        {
            if !graph.assets.iter().any(|i| {
                &i.asset_id == asset && &i.version_id == version && i.availability == "available"
            }) {
                return Err(SCOPE.into());
            }
            pins.push(pin_image(&tx, asset, version)?);
        }
    }
    let now = ids::now_ms();
    store::replace(&tx, project, &r.board, now)?;
    require_one(tx.execute("UPDATE projects SET board_graph_revision=board_graph_revision+1,updated_at=max(updated_at,?1)
        WHERE id=?2 AND board_graph_revision=?3",params![now,project,r.expected_revision]))?;
    let after = store::load(&tx, project, &r.work_id)?;
    command.commit_scoped(
        tx,
        &r.document_id,
        "visual_board",
        &r.board.id,
        now,
        Effect {
            result: json!({"revision":after.revision}),
            forward: json!({"board":r.board,"revision":after.revision}),
            inverse: json!({"board":before}),
            group: ids::new_id()?,
        },
    )?;
    drop(pins);
    Ok(after)
}
