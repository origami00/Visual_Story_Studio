//! Read-only provenance from stored identities, submitted commands and sealed revisions.
mod history;
mod links;

use super::{INVALID, MISSING};
use crate::save::sql_error;
use rusqlite::{Connection, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Kind {
    World,
    Rule,
    Entity,
    Event,
    Proposal,
}

impl Kind {
    fn directory(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::World => (
                "worlds",
                "name",
                "status='archived' OR deleted_at IS NOT NULL",
            ),
            Self::Rule => (
                "setting_rules",
                "name",
                "status='archived' OR deleted_at IS NOT NULL",
            ),
            Self::Entity => (
                "lore_entities",
                "name",
                "status='archived' OR deleted_at IS NOT NULL",
            ),
            Self::Event => (
                "story_events",
                "title",
                "status='archived' OR deleted_at IS NOT NULL",
            ),
            Self::Proposal => ("lore_proposals", "json_extract(fields_json,'$.name')", "0"),
        }
    }
    fn current(self) -> &'static str {
        match self {
            Self::World => {
                "json_object('name',name,'description',description,'worldType',world_type,'parentWorldId',parent_world_id,'status',status)"
            }
            Self::Entity => {
                "json_object('name',name,'description',description,'entityType',entity_type,'worldId',world_id,'metadata',json(metadata_json),'status',status)"
            }
            Self::Rule => {
                "json_object('name',name,'description',description,'ruleScope',rule_scope,'worldId',world_id,'timelineId',timeline_id,'conditions',json(conditions_json),'consequences',json(consequences_json),'inheritanceMode',inheritance_mode,'supersedesRuleId',supersedes_rule_id,'priority',priority,'ruleSetId',rule_set_id,'conflictStatus',conflict_status,'resolutionNote',resolution_note,'status',status)"
            }
            Self::Event => {
                "json_object('title',title,'description',description,'eventCategory',event_category,'narrativeFunctions',json(narrative_functions_json),'importance',importance,'status',status)"
            }
            Self::Proposal => {
                "json_object('fields',json(fields_json),'stage',stage,'entityId',entity_id,'resolvedEntityId',resolved_entity_id,'baseRevision',base_revision,'createdAt',created_at,'updatedAt',updated_at)"
            }
        }
    }
}

#[derive(Serialize)]
pub(crate) struct Choice {
    id: String,
    title: String,
    archived: bool,
    revision: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Trace {
    project_id: String,
    document_id: String,
    kind: Kind,
    choices: Vec<Choice>,
    selected_id: Option<String>,
    current: Option<String>,
    versions: Vec<history::Version>,
    links: Vec<links::Link>,
}

fn rows<T>(
    db: &Connection,
    sql: &str,
    args: impl rusqlite::Params,
    row: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, String> {
    db.prepare_cached(sql)
        .map_err(sql_error)?
        .query_map(args, row)
        .map_err(sql_error)?
        .collect::<rusqlite::Result<_>>()
        .map_err(sql_error)
}

pub(crate) fn load(
    db: &Connection,
    project: &str,
    actor: &str,
    document: &str,
    kind: Kind,
    id: Option<&str>,
) -> Result<Trace, String> {
    if id.is_some_and(|v| !crate::ids::valid_id(v)) {
        return Err(INVALID.into());
    }
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let allowed:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id JOIN projects p ON p.id=w.project_id
        WHERE d.id=?1 AND p.id=?2 AND d.status<>'archived' AND d.deleted_at IS NULL AND w.archived_at IS NULL AND w.deleted_at IS NULL AND p.deleted_at IS NULL)",(document,project),|r|r.get(0)).map_err(sql_error)?;
    if !allowed {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    let (table, title, archived) = kind.directory();
    let choices = rows(
        &tx,
        &format!(
            "SELECT id,{title},{archived},revision FROM {table} WHERE project_id=?1 ORDER BY 2,1"
        ),
        [project],
        |r| {
            Ok(Choice {
                id: r.get(0)?,
                title: r.get(1)?,
                archived: r.get(2)?,
                revision: r.get(3)?,
            })
        },
    )?;
    let selected = match id {
        Some(id) => Some(choices.iter().find(|x| x.id == id).ok_or(MISSING)?),
        None => choices.first(),
    };
    let selected_id = selected.map(|x| x.id.clone());
    let (current, versions, links) = if let Some(id) = selected_id.as_deref() {
        let value: String = tx
            .query_row(
                &format!(
                    "SELECT {} FROM {table} WHERE project_id=?1 AND id=?2",
                    kind.current()
                ),
                (project, id),
                |r| r.get(0),
            )
            .map_err(sql_error)?;
        (
            Some(value),
            history::load(&tx, project, actor, kind, id)?,
            links::load(&tx, project, kind, id)?,
        )
    } else {
        (None, vec![], vec![])
    };
    tx.commit().map_err(sql_error)?;
    Ok(Trace {
        project_id: project.into(),
        document_id: document.into(),
        kind,
        choices,
        selected_id,
        current,
        versions,
        links,
    })
}

#[cfg(test)]
mod tests;
