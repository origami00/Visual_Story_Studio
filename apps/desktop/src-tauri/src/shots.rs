//! Film production is work-scoped; a shot references its source and can then
//! evolve independently of the source board, story node and physical asset.
mod assembly;
pub(crate) mod exchange;
mod review_evidence;
mod source_review;
mod store;
pub(crate) mod subtitles;
#[cfg(test)]
mod tests;

use crate::{
    ids,
    save::{Command, Effect, require_one, sql_error},
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;

const SCOPE: &str = "SHOT_SCOPE_INVALID";
const INVALID: &str = "COMMAND_INVALID";
const MAX: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Brief {
    shot_size: String,
    camera_angle: String,
    movement: String,
    lens: String,
    visual: String,
    dialogue: String,
    sound: String,
    notes: String,
}
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Pin {
    asset_id: String,
    version_id: String,
    usage_role: String,
}
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Shot {
    id: String,
    title: String,
    source_type: String,
    node_id: Option<String>,
    source_board_id: Option<String>,
    source_item_id: Option<String>,
    duration_ms: Option<i64>,
    production_status: String,
    brief: Brief,
    pins: Vec<Pin>,
}
#[derive(Debug, Serialize, PartialEq, Eq)]
struct Node {
    id: String,
    title: String,
}
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Source {
    active: bool,
    board_id: String,
    board_title: String,
    board_type: String,
    board_revision: i64,
    item_id: String,
    title: String,
    description: String,
    node_id: Option<String>,
    asset_id: Option<String>,
    version_id: Option<String>,
    fingerprint: String,
}
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Version {
    asset_id: String,
    version_id: String,
    title: String,
    version: i64,
    mime_type: String,
    availability: String,
}
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Graph {
    revision: i64,
    work_title: String,
    shots: Vec<Shot>,
    nodes: Vec<Node>,
    sources: Vec<Source>,
    assets: Vec<Version>,
    review_evidence: Vec<review_evidence::Evidence>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Action {
    #[serde(rename = "putShot")]
    Put { shot: Box<Shot> },
    #[serde(rename = "removeShot")]
    Remove { id: String },
    #[serde(rename = "reviewShot")]
    Review {
        id: String,
        production_status: String,
        pin: Option<Pin>,
    },
    #[serde(rename = "adoptShotSource")]
    AdoptSource {
        id: String,
        source_fingerprint: String,
        selection: source_review::Selection,
    },
    #[serde(rename = "assembleBoardShots")]
    Assemble {
        board_id: String,
        board_revision: i64,
        cards: Vec<assembly::Card>,
    },
    #[serde(rename = "moveShot")]
    Move {
        id: String,
        before_id: Option<String>,
    },
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub project_id: String,
    document_id: String,
    work_id: String,
    command_id: String,
    expected_revision: i64,
    action: Action,
}

fn label(v: &str, max: usize) -> bool {
    !v.trim().is_empty() && v.chars().count() <= max && !v.chars().any(char::is_control)
}
fn text(v: &str) -> bool {
    v.chars().count() <= 20000
        && !v
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
}
impl Shot {
    fn valid(&self) -> bool {
        let mut pins = HashSet::new();
        let source = match self.source_type.as_str() {
            "original" => {
                self.node_id.is_none()
                    && self.source_board_id.is_none()
                    && self.source_item_id.is_none()
            }
            "node" => {
                self.node_id.is_some()
                    && self.source_board_id.is_none()
                    && self.source_item_id.is_none()
            }
            "board" => self.source_board_id.is_some() && self.source_item_id.is_some(),
            _ => false,
        };
        source
            && ids::valid_id(&self.id)
            && label(&self.title, 150)
            && [&self.node_id, &self.source_board_id, &self.source_item_id]
                .into_iter()
                .all(|id| id.as_deref().is_none_or(ids::valid_id))
            && self.duration_ms.is_none_or(|v| (1..=MAX).contains(&v))
            && matches!(
                self.production_status.as_str(),
                "draft" | "planned" | "filmed" | "approved"
            )
            && [
                &self.brief.shot_size,
                &self.brief.camera_angle,
                &self.brief.movement,
                &self.brief.lens,
            ]
            .into_iter()
            .all(|v| v.is_empty() || label(v, 100))
            && [
                &self.brief.visual,
                &self.brief.dialogue,
                &self.brief.sound,
                &self.brief.notes,
            ]
            .into_iter()
            .all(|v| text(v))
            && self.pins.iter().all(|p| {
                ids::valid_id(&p.asset_id)
                    && ids::valid_id(&p.version_id)
                    && label(&p.usage_role, 64)
                    && pins.insert((&p.version_id, p.usage_role.trim()))
            })
    }

    fn validate_references(&self, graph: &Graph, old: Option<&Shot>) -> Result<(), String> {
        if self.node_id.as_ref().is_some_and(|id| {
            !graph.nodes.iter().any(|n| &n.id == id)
                && old.is_none_or(|s| s.node_id != self.node_id)
        }) {
            return Err(SCOPE.into());
        }
        if self.source_type == "board" {
            let source = graph.sources.iter().find(|c| {
                c.active
                    && Some(&c.board_id) == self.source_board_id.as_ref()
                    && Some(&c.item_id) == self.source_item_id.as_ref()
            });
            let retained = old.is_some_and(|s| {
                s.source_item_id == self.source_item_id
                    && s.source_board_id == self.source_board_id
                    && s.node_id == self.node_id
            });
            if !retained && source.is_none_or(|c| c.node_id != self.node_id) {
                return Err(SCOPE.into());
            }
        }
        for p in &self.pins {
            if !graph.assets.iter().any(|a| {
                a.asset_id == p.asset_id
                    && a.version_id == p.version_id
                    && a.availability == "available"
            }) && old.is_none_or(|s| !s.pins.contains(p))
            {
                return Err(SCOPE.into());
            }
        }
        if self.production_status != "draft"
            && (self.duration_ms.is_none() || self.brief.visual.trim().is_empty())
        {
            return Err("SHOT_BRIEF_INCOMPLETE".into());
        }
        Ok(())
    }
}

pub(crate) fn read(db: &Connection, p: &str, w: &str) -> Result<Graph, String> {
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let g = store::load_with_reviews(&tx, p, w)?;
    tx.commit().map_err(sql_error)?;
    Ok(g)
}

pub(crate) struct BoardShot {
    pub order: usize,
    pub title: String,
    pub node: Option<String>,
    pub action: String,
    pub start: Option<u128>,
    pub end: Option<u128>,
}

pub(crate) struct BoardProduction {
    pub work_title: String,
    pub revision: i64,
    pub by_card: std::collections::HashMap<String, Vec<BoardShot>>,
}

pub(crate) fn board_handoff(
    db: &Connection,
    project: &str,
    work: &str,
    board: &str,
) -> Result<BoardProduction, String> {
    let graph = store::load(db, project, work)?;
    let mut time = Some(0u128);
    let mut sources: std::collections::HashMap<String, Vec<BoardShot>> =
        std::collections::HashMap::new();
    for (index, shot) in graph.shots.into_iter().enumerate() {
        let end = time
            .zip(shot.duration_ms)
            .map(|(start, ms)| start + ms as u128);
        if shot.source_board_id.as_deref() == Some(board)
            && let Some(card) = shot.source_item_id
        {
            sources.entry(card).or_default().push(BoardShot {
                order: index + 1,
                title: shot.title,
                node: shot.node_id,
                action: shot.brief.visual,
                start: time,
                end,
            });
        }
        time = end;
    }
    Ok(BoardProduction {
        work_title: graph.work_title,
        revision: graph.revision,
        by_card: sources,
    })
}

pub(crate) fn mutate<VersionPin>(
    db: &mut Connection,
    p: &str,
    actor: &str,
    r: &Request,
    mut pin_version: impl FnMut(&Connection, &str, &str) -> Result<VersionPin, String>,
) -> Result<Graph, String> {
    let (target_type, target) = match &r.action {
        Action::Assemble { .. } => ("work", &r.work_id),
        Action::Put { shot } => ("production_shot", &shot.id),
        Action::Remove { id }
        | Action::Move { id, .. }
        | Action::Review { id, .. }
        | Action::AdoptSource { id, .. } => ("production_shot", id),
    };
    if r.project_id != p
        || !ids::valid_id(&r.document_id)
        || !ids::valid_id(&r.work_id)
        || !ids::valid_id(target)
        || !(0..MAX).contains(&r.expected_revision)
    {
        return Err(INVALID.into());
    }
    let cmd = Command::new(
        p,
        actor,
        &r.command_id,
        "production_shot.edit",
        json!({"documentId":r.document_id,"workId":r.work_id,"expectedRevision":r.expected_revision,"action":r.action}),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let mut graph = store::load(&tx, p, &r.work_id)?;
    let context:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM documents WHERE id=? AND work_id=? AND deleted_at IS NULL AND status<>'archived')",
        params![r.document_id,r.work_id],|r|r.get(0)).map_err(sql_error)?;
    if !context {
        return Err(SCOPE.into());
    }
    let result = match &r.action {
        Action::Assemble { cards, .. } => {
            json!({"revision":r.expected_revision+1,"createdShotIds":assembly::created_ids(cards)})
        }
        _ => json!({"revision":r.expected_revision+1}),
    };
    if let Some(receipt) = cmd.replay_scoped(&tx, &r.document_id, target_type, Some(target))? {
        if receipt != result || graph.revision <= r.expected_revision {
            return Err("HISTORY_INVALID".into());
        }
        store::fill_reviews(&tx, p, &r.work_id, &mut graph)?;
        tx.commit().map_err(sql_error)?;
        return Ok(graph);
    }
    if graph.revision != r.expected_revision {
        return Err("REVISION_CONFLICT".into());
    }
    let index = (target_type == "production_shot")
        .then(|| graph.shots.iter().position(|s| &s.id == target))
        .flatten();
    let old = index.map(|i| &graph.shots[i]);
    let now = ids::now_ms();
    let mut held = Vec::new();
    let mut source_effect = None;
    let mut created = None;
    match &r.action {
        Action::Assemble {
            board_id,
            board_revision,
            cards,
        } => {
            let batch = assembly::prepare(&graph, board_id, *board_revision, cards)?;
            assembly::append(&tx, r, &batch, now, &mut pin_version, &mut held)?;
            created = Some(batch);
        }
        Action::Put { shot } => {
            if !shot.valid() {
                return Err(INVALID.into());
            }
            shot.validate_references(&graph, old)?;
            let mut checked = HashSet::new();
            for pin in &shot.pins {
                if old.is_none_or(|previous| !previous.pins.contains(pin))
                    && checked.insert((&pin.asset_id, &pin.version_id))
                {
                    held.push(pin_version(&tx, &pin.asset_id, &pin.version_id)?);
                }
            }
            store::put(&tx, p, &r.work_id, shot, now)?;
        }
        Action::Review {
            id,
            production_status,
            pin,
        } => {
            let shot = old.ok_or(SCOPE)?;
            if shot.production_status == *production_status
                && (production_status != "approved"
                    || review_evidence::for_shots(&tx, p, &r.work_id, &[shot], graph.revision)?
                        .iter()
                        .any(|record| record.applies))
            {
                return Err(INVALID.into());
            }
            match (production_status.as_str(), pin) {
                ("approved", Some(pin)) => {
                    let version = graph
                        .assets
                        .iter()
                        .find(|asset| {
                            asset.asset_id == pin.asset_id && asset.version_id == pin.version_id
                        })
                        .ok_or(SCOPE)?;
                    if shot.duration_ms.is_none()
                        || shot.brief.visual.trim().is_empty()
                        || !shot.pins.contains(pin)
                        || !matches!(
                            version.mime_type.as_str(),
                            "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "video/webm"
                        )
                    {
                        return Err(SCOPE.into());
                    }
                    held.push(pin_version(&tx, &pin.asset_id, &pin.version_id)?);
                }
                ("filmed", None) if shot.production_status == "approved" => {}
                _ => return Err(INVALID.into()),
            }
            require_one(tx.execute(
                "UPDATE production_shots SET production_status=?1,updated_at=max(updated_at,?2)
                WHERE id=?3 AND work_id=?4 AND project_id=?5 AND deleted_at IS NULL",
                params![production_status, now, id, r.work_id, p],
            ))?;
        }
        Action::AdoptSource {
            source_fingerprint,
            selection,
            ..
        } => {
            let previous = old.ok_or(SCOPE)?;
            let adopted = source_review::prepare(&graph, previous, source_fingerprint, selection)?;
            adopted.shot.validate_references(&graph, old)?;
            if let Some(pin) = &adopted.image {
                held.push(pin_version(&tx, &pin.asset_id, &pin.version_id)?);
            }
            store::put(&tx, p, &r.work_id, &adopted.shot, now)?;
            source_effect = Some(adopted.effect);
        }
        Action::Remove { id } => {
            if old.is_none() {
                return Err(SCOPE.into());
            }
            require_one(tx.execute("UPDATE production_shots SET deleted_at=max(updated_at,?1),updated_at=max(updated_at,?1)
                WHERE id=?2 AND work_id=?3 AND deleted_at IS NULL",params![now,id,r.work_id]))?;
        }
        Action::Move { id, before_id } => {
            let Some(from) = index else {
                return Err(SCOPE.into());
            };
            if before_id.as_ref() == Some(id) {
                return Err(INVALID.into());
            }
            let mut order: Vec<_> = graph.shots.iter().map(|s| &s.id).collect();
            order.remove(from);
            let at = match before_id {
                Some(id) => order.iter().position(|p| *p == id).ok_or(SCOPE)?,
                None => order.len(),
            };
            order.insert(at, id);
            store::reorder(&tx, &r.work_id, &order)?;
        }
    }
    require_one(tx.execute("UPDATE works SET shot_list_revision=shot_list_revision+1,updated_at=max(updated_at,?1) WHERE id=?2 AND project_id=?3 AND shot_list_revision=?4",
        params![now,r.work_id,p,r.expected_revision]))?;
    let mut after = store::load(&tx, p, &r.work_id)?;
    let refresh_evidence = match &r.action {
        Action::Review {
            production_status, ..
        } => production_status == "approved",
        Action::Put { shot } => {
            shot.production_status == "approved"
                && old.is_none_or(|previous| previous.production_status != "approved")
        }
        _ => false,
    };
    if !refresh_evidence {
        store::fill_reviews(&tx, p, &r.work_id, &mut after)?;
    }
    let mut forward = json!({"action":r.action,"revision":after.revision});
    if let Some(source) = source_effect {
        forward["source"] = source;
    }
    let inverse = if let Some(shots) = created {
        forward["createdShots"] = json!(shots);
        json!({"createdShotIds":shots.iter().map(|shot|&shot.id).collect::<Vec<_>>()})
    } else {
        json!({"shot":old,"beforeId":index.and_then(|i|graph.shots.get(i+1)).map(|s|&s.id)})
    };
    cmd.commit_scoped(
        tx,
        &r.document_id,
        target_type,
        target,
        now,
        Effect {
            result,
            forward,
            inverse,
            group: ids::new_id()?,
        },
    )?;
    // The scoped commit creates the D10 record. Its proof is visible only
    // after the commit, including when a manual status supersedes an old review.
    let response = if refresh_evidence {
        read(db, p, &r.work_id).map_err(|_| "MIGRATION_COMMIT_UNKNOWN".to_owned())
    } else {
        Ok(after)
    };
    drop(held);
    response
}
