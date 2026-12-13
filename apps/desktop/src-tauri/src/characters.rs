//! Native D06 commands for the already authorized project database.
pub(crate) mod context;
#[cfg(test)]
mod context_tests;
mod read;
#[cfg(test)]
pub(crate) mod tests;
mod types;

pub(crate) use types::{CommitResult, Data, Request};

use crate::{
    ids,
    save::{Command, Effect, require_one, sql_error},
};
use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use serde_json::{Value, json};
use types::{Character, Edit, NamedRecord, Receipt, RelationFields};

const INVALID: &str = "COMMAND_INVALID";
const CONFLICT: &str = "REVISION_CONFLICT";
const MISSING: &str = "TARGET_NOT_FOUND";
const SQL_FAILED: &str = "MIGRATION_SQL_FAILED";

pub(crate) fn load(db: &Connection, project: &str) -> Result<Data, String> {
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let data = read::projection(&tx, project)?;
    tx.commit().map_err(sql_error)?;
    Ok(data)
}

struct Changed {
    id: String,
    target: &'static str,
    previous: Value,
}

impl Data {
    fn active_person(&self, id: &str) -> Result<&Character, String> {
        self.characters
            .iter()
            .find(|row| row.id == id && !row.archived)
            .ok_or_else(|| MISSING.into())
    }

    fn active_named(records: &[NamedRecord], id: &str) -> Result<(), String> {
        records
            .iter()
            .any(|row| row.id == id && !row.archived)
            .then_some(())
            .ok_or_else(|| MISSING.into())
    }

    fn active_event(&self, id: &str) -> Result<(), String> {
        Self::active_named(&self.events, id)
    }

    fn active_work(&self, id: &str) -> Result<(), String> {
        Self::active_named(&self.works, id)
    }

    fn check_revisions(&self, request: &Request, ids: &[&str]) -> Result<(), String> {
        if request.revisions.len() != ids.len() {
            return Err(INVALID.into());
        }
        for id in ids {
            let row = self.active_person(id)?;
            let expected = request
                .revisions
                .iter()
                .find(|expected| expected.character_id == *id);
            if expected.is_none_or(|expected| expected.revision != row.revision) {
                return Err(CONFLICT.into());
            }
        }
        Ok(())
    }

    fn check_relation_revisions(
        &self,
        request: &Request,
        fields: &RelationFields,
    ) -> Result<(), String> {
        self.check_revisions(
            request,
            &[&fields.source_character_id, &fields.target_character_id],
        )
    }

    fn mutate(&self, tx: &Transaction<'_>, request: &Request, now: i64) -> Result<Changed, String> {
        let project = &self.project_id;
        let change = match &request.edit {
            Edit::SaveCharacter {
                character_id,
                fields,
            } => {
                fields.validate()?;
                let expected: Vec<_> = character_id.as_deref().into_iter().collect();
                self.check_revisions(request, &expected)?;
                let aliases = serde_json::to_string(&fields.aliases).map_err(|_| INVALID)?;
                let profile = serde_json::to_string(&fields.profile).map_err(|_| INVALID)?;
                let (id, previous) = if let Some(id) = character_id {
                    let prior = self.active_person(id)?;
                    require_one(tx.execute(
                        "UPDATE characters SET name=?3, character_type=?4, description=?5,
                           metadata_json=json_set(metadata_json, '$.aliases', json(?6), '$.profile', json(?7)),
                           updated_at=max(updated_at, ?8), revision=revision+1
                         WHERE project_id=?1 AND id=?2 AND revision=?9",
                        params![project, id, fields.name, fields.character_type, fields.description, aliases, profile, now, prior.revision],
                    ))?;
                    (id.clone(), json!(prior))
                } else {
                    let id = ids::new_id()?;
                    require_one(tx.execute(
                        "INSERT INTO characters (project_id, id, name, character_type, description, metadata_json, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, json_object('aliases', json(?6), 'profile', json(?7)), ?8, ?8)",
                        params![project, id, fields.name, fields.character_type, fields.description, aliases, profile, now],
                    ))?;
                    (id, Value::Null)
                };
                Changed {
                    id,
                    target: "character",
                    previous,
                }
            }
            Edit::AssignWork {
                character_id,
                work_id,
                fields,
            } => {
                fields.validate()?;
                self.check_revisions(request, &[character_id])?;
                self.active_work(work_id)?;
                let prior = self
                    .links
                    .iter()
                    .find(|link| &link.character_id == character_id && &link.work_id == work_id);
                let id = match prior {
                    Some(link) => link.id.clone(),
                    None => ids::new_id()?,
                };
                let profile = serde_json::to_string(&fields.local_profile).map_err(|_| INVALID)?;
                require_one(tx.execute(
                    "INSERT INTO character_work_links (project_id, id, character_id, work_id, display_name,
                       usage_role, role_description, local_profile_override_json, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)
                     ON CONFLICT(character_id, work_id) DO UPDATE SET
                       display_name=excluded.display_name, usage_role=excluded.usage_role,
                       role_description=excluded.role_description,
                       local_profile_override_json=excluded.local_profile_override_json, status='active',
                       updated_at=max(character_work_links.updated_at, excluded.updated_at),
                       revision=character_work_links.revision+1
                     WHERE character_work_links.id=excluded.id AND character_work_links.project_id=excluded.project_id",
                    params![project, id, character_id, work_id, fields.display_name, fields.usage_role, fields.role_description, profile, now],
                ))?;
                Changed {
                    id,
                    target: "character_work_link",
                    previous: json!(prior),
                }
            }
            Edit::LeaveWork {
                character_id,
                link_id,
            } => {
                self.check_revisions(request, &[character_id])?;
                let link = self
                    .links
                    .iter()
                    .find(|link| {
                        &link.id == link_id && &link.character_id == character_id && link.active
                    })
                    .ok_or(MISSING)?;
                self.active_work(&link.work_id)?;
                crate::presentations::require_character_link_detachable(
                    tx,
                    project,
                    link_id,
                    character_id,
                    &link.work_id,
                )?;
                require_one(tx.execute(
                    "UPDATE character_work_links SET status='archived', updated_at=max(updated_at, ?4),
                       revision=revision+1 WHERE project_id=?1 AND id=?2 AND character_id=?3 AND status='active'",
                    params![project, link_id, character_id, now],
                ))?;
                Changed {
                    id: link_id.clone(),
                    target: "character_work_link",
                    previous: json!(link),
                }
            }
            Edit::AddRelation { fields } => {
                fields.validate()?;
                self.check_relation_revisions(request, fields)?;
                if let Some(event_id) = &fields.valid_from_event_id {
                    self.active_event(event_id)?;
                }
                let id = ids::new_id()?;
                require_one(tx.execute(
                    "INSERT INTO character_relations (project_id, id, source_character_id, target_character_id,
                       relation_type, description, valid_from_event_id, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
                    params![project, id, fields.source_character_id, fields.target_character_id, fields.relation_type,
                        fields.description, fields.valid_from_event_id, now],
                ))?;
                Changed {
                    id,
                    target: "character_relation",
                    previous: Value::Null,
                }
            }
            Edit::EndRelation {
                relation_id,
                valid_to_event_id,
            } => {
                let relation = self
                    .relations
                    .iter()
                    .find(|row| &row.id == relation_id && !row.ended)
                    .ok_or(MISSING)?;
                self.check_relation_revisions(request, &relation.fields)?;
                self.active_event(valid_to_event_id)?;
                if relation.fields.valid_from_event_id.as_ref() == Some(valid_to_event_id) {
                    return Err(INVALID.into());
                }
                require_one(tx.execute(
                    "UPDATE character_relations SET status='ended', valid_to_event_id=?3, updated_at=max(updated_at, ?4)
                     WHERE project_id=?1 AND id=?2 AND status='active'",
                    params![project, relation_id, valid_to_event_id, now],
                ))?;
                Changed {
                    id: relation_id.clone(),
                    target: "character_relation",
                    previous: json!(relation),
                }
            }
        };
        Ok(change)
    }
}

pub(crate) fn commit(
    db: &mut Connection,
    project: &str,
    actor: &str,
    document_id: &str,
    request: Request,
) -> Result<CommitResult, String> {
    if request.project_id != project || !ids::valid_id(document_id) {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    if request.revisions.len() > 2
        || request.expected_snapshot.len() != 64
        || !request
            .expected_snapshot
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(INVALID.into());
    }
    let kind = match &request.edit {
        Edit::SaveCharacter { .. } => "character.save",
        Edit::AssignWork { .. } => "character.assign_work",
        Edit::LeaveWork { .. } => "character.leave_work",
        Edit::AddRelation { .. } => "character.add_relation",
        Edit::EndRelation { .. } => "character.end_relation",
    };
    let command = Command::new(
        project,
        actor,
        &request.command_id,
        kind,
        json!({
            "documentId": document_id,
            "snapshot": request.expected_snapshot,
            "revisions": request.revisions,
            "edit": request.edit,
        }),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let target = match &request.edit {
        Edit::SaveCharacter { .. } => "character",
        Edit::AssignWork { .. } | Edit::LeaveWork { .. } => "character_work_link",
        Edit::AddRelation { .. } | Edit::EndRelation { .. } => "character_relation",
    };
    if let Some(result) = command.replay_scoped(&tx, document_id, target, None)? {
        let receipt: Receipt = serde_json::from_value(result).map_err(|_| SQL_FAILED)?;
        if receipt.project_id != project
            || receipt.command_id != request.command_id
            || receipt.previous_snapshot != request.expected_snapshot
            || !ids::valid_id(&receipt.record_id)
        {
            return Err("HISTORY_INVALID".into());
        }
        let data = read::projection(&tx, project)?;
        tx.commit().map_err(sql_error)?;
        return Ok(CommitResult { receipt, data });
    }

    let data = read::projection(&tx, project)?;
    if data.snapshot != request.expected_snapshot {
        return Err(CONFLICT.into());
    }
    let now = ids::now_ms();
    let change = data.mutate(&tx, &request, now)?;
    let updated = read::projection(&tx, project)?;
    let receipt = Receipt {
        project_id: project.to_owned(),
        command_id: request.command_id.clone(),
        previous_snapshot: data.snapshot,
        snapshot: updated.snapshot.clone(),
        record_id: change.id,
    };
    command.commit_scoped(tx, document_id, change.target, &receipt.record_id, now, Effect {
        result: json!(receipt),
        forward: json!({ "edit": request.edit, "previousSnapshot": receipt.previous_snapshot, "snapshot": receipt.snapshot }),
        inverse: change.previous,
        group: ids::new_id()?,
    })?;
    Ok(CommitResult {
        receipt,
        data: updated,
    })
}
