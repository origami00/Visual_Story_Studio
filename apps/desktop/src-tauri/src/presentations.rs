//! D04 presentation instances and incident profiles; typed D02 scene cast usage.
//! The live catalog is a separate projection, never part of a D02 node snapshot.
mod read;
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
const CORRUPT: &str = "叙事呈现与人物关联校验失败，请保留项目并核对备份。";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Named {
    id: String,
    name: String,
    revision: i64,
    archived: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Node {
    id: String,
    work_id: String,
    name: String,
    level_id: String,
    revision: i64,
    archived: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EventWork {
    id: String,
    event_id: String,
    work_id: String,
    active: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CharacterWork {
    id: String,
    character_id: String,
    work_id: String,
    name: String,
    revision: i64,
    active: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PresentationFields {
    presentation_type: String,
    viewpoint_character_id: Option<String>,
    reveal_order: i64,
    is_primary: bool,
    description: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Presentation {
    id: String,
    event_work_link_id: String,
    event_id: String,
    work_id: String,
    node_id: String,
    #[serde(flatten)]
    fields: PresentationFields,
    archived: bool,
    revision: i64,
    metadata: Value,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CastLink {
    id: String,
    character_work_link_id: String,
    character_id: String,
    work_id: String,
    node_id: String,
    description: String,
    archived: bool,
    revision: i64,
    metadata: Value,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct IncidentFields {
    protagonist_id: String,
    initial_equilibrium: String,
    disruption: String,
    new_desire: String,
    dramatic_question: String,
    initial_obstacle: String,
    life_change_description: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Incident {
    event_id: String,
    #[serde(flatten)]
    fields: IncidentFields,
    archived: bool,
    revision: i64,
    metadata: Value,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Catalog {
    available: bool,
    project_id: String,
    snapshot: String,
    revision: i64,
    works: Vec<Named>,
    nodes: Vec<Node>,
    characters: Vec<Named>,
    events: Vec<Named>,
    event_work_links: Vec<EventWork>,
    character_work_links: Vec<CharacterWork>,
    presentations: Vec<Presentation>,
    scene_characters: Vec<CastLink>,
    incident_profiles: Vec<Incident>,
}
#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Action {
    CreatePresentation {
        event_work_link_id: String,
        node_id: String,
        fields: PresentationFields,
    },
    EditPresentation {
        id: String,
        revision: i64,
        fields: PresentationFields,
    },
    ArchivePresentation {
        id: String,
        revision: i64,
    },
    RestorePresentation {
        id: String,
        revision: i64,
    },
    AddCharacter {
        character_work_link_id: String,
        node_id: String,
        description: String,
    },
    EditCharacterLink {
        id: String,
        revision: i64,
        description: String,
    },
    ArchiveCharacterLink {
        id: String,
        revision: i64,
    },
    RestoreCharacterLink {
        id: String,
        revision: i64,
    },
    SaveIncident {
        event_id: String,
        expected_revision: Option<i64>,
        fields: IncidentFields,
    },
    ArchiveIncident {
        event_id: String,
        revision: i64,
    },
    RestoreIncident {
        event_id: String,
        revision: i64,
    },
}
impl Action {
    fn receipt_target(&self) -> (&'static str, Option<&str>) {
        match self {
            Self::CreatePresentation { .. } => ("event_presentation", None),
            Self::EditPresentation { id, .. }
            | Self::ArchivePresentation { id, .. }
            | Self::RestorePresentation { id, .. } => ("event_presentation", Some(id)),
            Self::AddCharacter { .. } => ("story_node_character_link", None),
            Self::EditCharacterLink { id, .. }
            | Self::ArchiveCharacterLink { id, .. }
            | Self::RestoreCharacterLink { id, .. } => ("story_node_character_link", Some(id)),
            Self::SaveIncident { event_id, .. }
            | Self::ArchiveIncident { event_id, .. }
            | Self::RestoreIncident { event_id, .. } => {
                ("inciting_incident_profile", Some(event_id))
            }
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::CreatePresentation { .. } => "新建事件呈现",
            Self::EditPresentation { .. } => "编辑事件呈现",
            Self::ArchivePresentation { .. } => "终止事件呈现",
            Self::RestorePresentation { .. } => "恢复事件呈现",
            Self::AddCharacter { .. } => "关联场景人物",
            Self::EditCharacterLink { .. } => "编辑场景人物关联",
            Self::ArchiveCharacterLink { .. } => "终止场景人物关联",
            Self::RestoreCharacterLink { .. } => "恢复场景人物关联",
            Self::SaveIncident { .. } => "保存激励事件档案",
            Self::ArchiveIncident { .. } => "归档激励事件档案",
            Self::RestoreIncident { .. } => "恢复激励事件档案",
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub project_id: String,
    document_id: String,
    expected_snapshot: String,
    command_id: String,
    action: Action,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CommitResult {
    catalog: Catalog,
    record_id: String,
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn label(value: &str, limit: usize) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= limit
        && !value.chars().any(char::is_control)
}
fn text(value: &str) -> bool {
    value.chars().count() <= 20_000
        && !value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
}
fn revision(n: i64) -> bool {
    (1..=MAX).contains(&n)
}
pub(crate) fn available(db: &Connection) -> Result<bool, String> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='event_presentations' AND type='table')",[],|r|r.get(0)).map_err(sql)
}

pub(crate) fn load(db: &Connection, project: &str, document: &str) -> Result<Catalog, String> {
    let tx = db.unchecked_transaction().map_err(sql)?;
    let data = read::catalog(&tx, project, document)?;
    tx.commit().map_err(sql)?;
    Ok(data)
}
pub(crate) fn node_reference_ids(
    db: &Connection,
    project: &str,
    document: &str,
    work: &str,
    node: &str,
) -> Result<(HashSet<String>, HashSet<String>), String> {
    if !available(db)? {
        return Ok((HashSet::new(), HashSet::new()));
    }
    let data = read::catalog(db, project, document)?;
    if !data.nodes.iter().any(|n| n.id == node && n.work_id == work) {
        return Err(MISSING.into());
    }
    Ok((
        data.scene_characters
            .iter()
            .filter(|r| !r.archived && r.node_id == node && r.work_id == work)
            .map(|r| r.character_id.clone())
            .collect(),
        data.presentations
            .iter()
            .filter(|r| !r.archived && r.node_id == node && r.work_id == work)
            .map(|r| r.event_id.clone())
            .collect(),
    ))
}
pub(crate) fn require_event_link_detachable(
    db: &Connection,
    project: &str,
    event: &str,
    work: &str,
) -> Result<(), String> {
    if available(db)?&&db.query_row("SELECT EXISTS(SELECT 1 FROM event_presentations WHERE project_id=?1 AND event_id=?2 AND work_id=?3 AND deleted_at IS NULL)",params![project,event,work],|r|r.get::<_,bool>(0)).map_err(sql)? {return Err("此作品仍有有效事件呈现，请先明确终止呈现，再解除作品使用。".into())}
    Ok(())
}
pub(crate) fn require_character_link_detachable(
    db: &Connection,
    project: &str,
    link: &str,
    character: &str,
    work: &str,
) -> Result<(), String> {
    if available(db)?&&db.query_row("SELECT EXISTS(SELECT 1 FROM story_node_character_links WHERE project_id=?1 AND character_work_link_id=?2 AND deleted_at IS NULL)
        OR EXISTS(SELECT 1 FROM event_presentations WHERE project_id=?1 AND viewpoint_character_id=?3 AND work_id=?4 AND deleted_at IS NULL)",params![project,link,character,work],|r|r.get::<_,bool>(0)).map_err(sql)? {return Err("此人物的作品使用仍有场景或视角依赖，请先明确终止关联。".into())}
    Ok(())
}

pub(crate) fn mutate(
    db: &Connection,
    project: &str,
    actor: &str,
    request: &Request,
    verify: impl Fn() -> Result<(), String>,
) -> Result<CommitResult, String> {
    if request.project_id != project
        || !ids::valid_id(&request.document_id)
        || request.expected_snapshot.len() != 64
        || !request
            .expected_snapshot
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(INVALID.into());
    }
    let command = Command::new(
        project,
        actor,
        &request.command_id,
        "story_usage.edit",
        json!({"documentId":request.document_id,"expectedSnapshot":request.expected_snapshot,"action":request.action}),
    )?;
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate).map_err(sql)?;
    verify()?;
    let (expected_target, expected_id) = request.action.receipt_target();
    let receipt = command.replay_scoped(&tx, &request.document_id, expected_target, expected_id)?;
    let before = read::catalog(&tx, project, &request.document_id)?;
    if let Some(receipt) = receipt {
        let id = receipt["recordId"].as_str().ok_or("HISTORY_INVALID")?;
        let target = receipt["targetType"].as_str().ok_or("HISTORY_INVALID")?;
        if receipt["projectId"] != project
            || target != expected_target
            || expected_id.is_some_and(|value| value != id)
            || !store::owned(&tx, project, target, id)?
        {
            return Err("HISTORY_INVALID".into());
        }
        store::verify_snapshot(&tx, project, &receipt)?;
        tx.commit().map_err(sql)?;
        return Ok(CommitResult {
            catalog: before,
            record_id: id.into(),
        });
    }
    if !before.available {
        return Err("此项目尚未启用正式叙事呈现格式，请先完成项目升级。".into());
    }
    if before.snapshot != request.expected_snapshot {
        return Err(CONFLICT.into());
    }
    if before.revision >= MAX {
        return Err(CONFLICT.into());
    }
    let now = ids::now_ms();
    let changed = store::apply(&tx, &before, &request.action, now)?;
    one(tx.execute("UPDATE projects SET story_usage_revision=story_usage_revision+1,updated_at=max(updated_at,?1) WHERE id=?2 AND story_usage_revision=?3 AND deleted_at IS NULL",params![now,project,before.revision]))?;
    if let Some(work) = &changed.work_id {
        one(tx.execute("UPDATE works SET revision=revision+1,updated_at=max(updated_at,?1) WHERE id=?2 AND project_id=?3 AND revision<9007199254740991",params![now,work,project]))?;
    }
    let updated = read::catalog(&tx, project, &request.document_id)?;
    let after = store::record(&updated, changed.target, &changed.id)?;
    let (snapshot_id, snapshot_hash) = store::snapshot(
        &tx,
        &command,
        project,
        &changed,
        &after,
        request.action.name(),
        now,
    )?;
    let effect = Effect {
        result: json!({"projectId":project,"recordId":changed.id,"targetType":changed.target,"snapshotId":snapshot_id,"snapshotHash":snapshot_hash}),
        forward: json!({"snapshotId":snapshot_id,"snapshotHash":snapshot_hash,"action":request.action}),
        inverse: changed.before,
        group: ids::new_id()?,
    };
    verify()?;
    command.commit_scoped(
        tx,
        &request.document_id,
        changed.target,
        &changed.id,
        now,
        effect,
    )?;
    Ok(CommitResult {
        catalog: updated,
        record_id: changed.id,
    })
}

/// The diagnostic caller owns a consistent, read-only transaction.
pub(crate) fn diagnostic_view(
    db: &Connection,
    project: &str,
    document: &str,
) -> Result<Catalog, String> {
    read::catalog(db, project, document)
}
