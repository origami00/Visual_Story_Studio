use super::{BAD_HISTORY, CONFLICT, ENVIRONMENT, INVALID, MISSING, read, types::*};
use crate::{
    ids,
    save::{require_one, sql_error},
};
use rusqlite::{OptionalExtension, Transaction, params};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

pub(super) struct Change {
    pub id: String,
    pub target: &'static str,
    pub previous: Value,
}

impl Data {
    fn world(&self, id: &str) -> Result<&World, String> {
        self.worlds
            .iter()
            .find(|w| w.version.record.id == id && !w.archived)
            .ok_or_else(|| MISSING.into())
    }

    fn entity(&self, id: &str, revision: i64) -> Result<&Lore, String> {
        let entity = self
            .entities
            .iter()
            .find(|l| l.version.record.id == id && !l.archived)
            .ok_or(MISSING)?;
        if entity.version.revision != revision {
            return Err(CONFLICT.into());
        }
        Ok(entity)
    }

    fn proposal_base(&self, id: Option<&str>, base: Option<i64>) -> Result<Option<&Lore>, String> {
        match (id, base) {
            (None, None) => Ok(None),
            (Some(id), Some(revision)) => self.entity(id, revision).map(Some),
            _ => Err(INVALID.into()),
        }
    }

    fn check_world_parent(&self, id: Option<&str>, parent: Option<&str>) -> Result<(), String> {
        let Some(parent_id) = parent else {
            return Ok(());
        };
        self.world(parent_id)?;
        let worlds: HashMap<_, _> = self
            .worlds
            .iter()
            .map(|w| (w.version.record.id.as_str(), w))
            .collect();
        let mut seen = HashSet::new();
        let mut cursor = parent;
        while let Some(current) = cursor {
            if id == cursor || !seen.insert(current) {
                return Err(INVALID.into());
            }
            cursor = worlds
                .get(current)
                .ok_or(MISSING)?
                .fields
                .parent_world_id
                .as_deref();
        }
        Ok(())
    }

    fn check_lore_fields(&self, fields: &LoreFields) -> Result<(), String> {
        fields.validate()?;
        if let Some(id) = fields.world_id.as_deref() {
            self.world(id)?;
        }
        Ok(())
    }

    fn reviewed(&self, request: &ReviewRequest) -> Result<&Proposal, String> {
        let proposal = self
            .proposals
            .iter()
            .find(|p| p.version.record.id == request.proposal_id)
            .ok_or(MISSING)?;
        if proposal.version.revision != request.revision
            || proposal.entity_id != request.entity_id
            || proposal.base_revision != request.base_revision
        {
            return Err(CONFLICT.into());
        }
        Ok(proposal)
    }

    pub(super) fn apply(
        &self,
        tx: &Transaction<'_>,
        edit: &Edit,
        transaction: &str,
        now: i64,
    ) -> Result<Change, String> {
        let project = &self.project_id;
        let change = match edit {
            Edit::SaveRule {
                rule_id,
                revision,
                fields,
            } => super::rules::apply(
                self,
                tx,
                rule_id.as_deref(),
                *revision,
                fields,
                transaction,
                now,
            )?,
            Edit::SaveWorld {
                world_id,
                revision,
                fields,
            } => {
                checked(name(&fields.name) && note(&fields.description))?;
                self.check_world_parent(world_id.as_deref(), fields.parent_world_id.as_deref())?;
                let (id, previous) = match (world_id, revision) {
                    (None, None) => {
                        let id = ids::new_id()?;
                        require_one(tx.execute(
                           "INSERT INTO worlds(id,project_id,name,description,world_type,parent_world_id,created_at,updated_at)
                            VALUES(?1,?2,?3,?4,?5,?6,?7,?7)",
                            params![id,project,fields.name,fields.description,fields.world_type.as_str(),fields.parent_world_id,now],
                        ))?;
                        (id, Value::Null)
                    }
                    (Some(id), Some(revision)) => {
                        let prior = self.world(id)?;
                        if prior.version.revision != *revision {
                            return Err(CONFLICT.into());
                        }
                        require_one(tx.execute(
                            "UPDATE worlds SET name=?3,description=?4,world_type=?5,parent_world_id=?6,
                                updated_at=max(updated_at,?7),revision=revision+1
                             WHERE id=?1 AND project_id=?2 AND revision=?8",
                            params![id,project,fields.name,fields.description,fields.world_type.as_str(),fields.parent_world_id,now,revision],
                        ))?;
                        (id.clone(), json!(prior))
                    }
                    _ => return Err(INVALID.into()),
                };
                Change {
                    id,
                    target: "world",
                    previous,
                }
            }
            Edit::Propose {
                entity_id,
                base_revision,
                fields,
            } => {
                self.proposal_base(entity_id.as_deref(), *base_revision)?;
                self.check_lore_fields(fields)?;
                let id = ids::new_id()?;
                let payload = serde_json::to_string(fields).map_err(|_| INVALID)?;
                require_one(tx.execute(
                    "INSERT INTO lore_proposals(id,project_id,entity_id,base_revision,world_id,fields_json,created_at,updated_at)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?7)",
                    params![id,project,entity_id,base_revision,fields.world_id,payload,now],
                ))?;
                Change {
                    id,
                    target: "lore_proposal",
                    previous: Value::Null,
                }
            }
            Edit::RequestReview(request) => {
                let proposal = self.reviewed(request)?;
                if proposal.stage != "proposal" {
                    return Err(INVALID.into());
                }
                self.proposal_base(proposal.entity_id.as_deref(), proposal.base_revision)?;
                self.check_lore_fields(&proposal.fields)?;
                transition(tx, proposal, "pending", None, now)?;
                Change {
                    id: request.proposal_id.clone(),
                    target: "lore_proposal",
                    previous: json!(proposal),
                }
            }
            Edit::Reject(request) => {
                let proposal = self.reviewed(request)?;
                transition(tx, proposal, "rejected", None, now)?;
                Change {
                    id: request.proposal_id.clone(),
                    target: "lore_proposal",
                    previous: json!(proposal),
                }
            }
            Edit::Confirm(request) => {
                let proposal = self.reviewed(request)?;
                if proposal.stage != "pending" {
                    return Err(INVALID.into());
                }
                let prior =
                    self.proposal_base(proposal.entity_id.as_deref(), proposal.base_revision)?;
                self.check_lore_fields(&proposal.fields)?;
                let id = confirm(tx, proposal, prior, transaction, now)?;
                Change {
                    id,
                    target: "lore_entity",
                    previous: json!({ "entity": prior, "proposal": proposal }),
                }
            }
            Edit::Relate {
                entity_id,
                revision,
                target_entity_id,
                target_revision,
                relation_type,
                description,
            } => {
                checked(entity_id != target_entity_id && name(relation_type) && note(description))?;
                self.entity(entity_id, *revision)?;
                self.entity(target_entity_id, *target_revision)?;
                let id = ids::new_id()?;
                require_one(tx.execute(
                    "INSERT INTO lore_relations(id,project_id,source_entity_id,target_entity_id,relation_type,
                      description,created_at,updated_at)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?7)",
                    params![id,project,entity_id,target_entity_id,relation_type,description,now],
                ))?;
                Change {
                    id,
                    target: "lore_relation",
                    previous: Value::Null,
                }
            }
            Edit::Use {
                entity_id,
                revision,
                target_type,
                target_id,
                usage_role,
                alias,
                context_note,
            } => {
                checked(
                    name(usage_role) && (alias.is_empty() || name(alias)) && note(context_note),
                )?;
                self.entity(entity_id, *revision)?;
                let target = self
                    .targets
                    .iter()
                    .find(|row| {
                        row.target_type == *target_type
                            && row.record.id == *target_id
                            && !row.archived
                    })
                    .ok_or(MISSING)?;
                let id = ids::new_id()?;
                let sql = match target_type {
                    TargetType::Work => "INSERT INTO lore_work_usages(id,project_id,lore_entity_id,work_id,
                        usage_role,alias,context_note,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                    TargetType::StoryNode => "INSERT INTO lore_story_node_usages(id,project_id,lore_entity_id,node_id,
                        usage_role,alias,context_note,created_at,work_id) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                    TargetType::StoryEvent => "INSERT INTO lore_story_event_usages(id,project_id,lore_entity_id,event_id,
                        usage_role,alias,context_note,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                    TargetType::Document => "INSERT INTO lore_document_usages(id,project_id,lore_entity_id,document_id,
                        usage_role,alias,context_note,created_at,work_id) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                    TargetType::Character => "INSERT INTO lore_character_usages(id,project_id,lore_entity_id,character_id,
                        usage_role,alias,context_note,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                };
                let mut stmt = tx.prepare_cached(sql).map_err(sql_error)?;
                if matches!(target_type, TargetType::StoryNode | TargetType::Document) {
                    require_one(stmt.execute(params![
                        id,
                        project,
                        entity_id,
                        target_id,
                        usage_role,
                        alias,
                        context_note,
                        now,
                        target.work_id.as_deref().ok_or(MISSING)?
                    ]))?;
                } else {
                    require_one(stmt.execute(params![
                        id,
                        project,
                        entity_id,
                        target_id,
                        usage_role,
                        alias,
                        context_note,
                        now
                    ]))?;
                }
                Change {
                    id,
                    target: "lore_usage_link",
                    previous: Value::Null,
                }
            }
        };
        Ok(change)
    }
}

fn transition(
    tx: &Transaction<'_>,
    proposal: &Proposal,
    stage: &str,
    entity: Option<&str>,
    now: i64,
) -> Result<(), String> {
    let key = &proposal.version.record;
    require_one(tx.execute(
        "UPDATE lore_proposals SET stage=?3,resolved_entity_id=?4,updated_at=max(updated_at,?5),revision=revision+1
         WHERE id=?1 AND project_id=?2 AND revision=?6",
        params![key.id,key.project_id,stage,entity,now,proposal.version.revision],
    ))
}

fn confirm(
    tx: &Transaction<'_>,
    proposal: &Proposal,
    prior: Option<&Lore>,
    transaction: &str,
    now: i64,
) -> Result<String, String> {
    let project = &proposal.version.record.project_id;
    let fields = &proposal.fields;
    let attributes = serde_json::to_string(&fields.attributes).map_err(|_| INVALID)?;
    let sources = serde_json::to_string(&fields.sources).map_err(|_| INVALID)?;
    let (id, revision, parent, kind, summary) = if let Some(prior) = prior {
        let id = &prior.version.record.id;
        let revision = prior.version.revision;
        let parent: String = tx.query_row(
            "SELECT id FROM revisions WHERE environment_id=?1 AND project_id=?2 AND subject_type='lore_entity'
               AND subject_id=?3 AND revision_number=?4",
            params![ENVIRONMENT,project,id,revision],
            |row| row.get(0),
        ).optional().map_err(sql_error)?.ok_or(BAD_HISTORY)?;
        require_one(tx.execute(
            "UPDATE lore_entities SET world_id=?3,entity_type=?4,name=?5,description=?6,
               metadata_json=json_set(metadata_json,'$.attributes',json(?7),'$.sources',json(?8)),
               updated_at=max(updated_at,?9),revision=revision+1
             WHERE id=?1 AND project_id=?2 AND revision=?10",
            params![
                id,
                project,
                fields.world_id,
                fields.entity_type,
                fields.name,
                fields.description,
                attributes,
                sources,
                now,
                revision
            ],
        ))?;
        (
            id.clone(),
            revision + 1,
            Some(parent),
            "manual",
            "采用设定修订提案",
        )
    } else {
        let id = ids::new_id()?;
        require_one(tx.execute(
            "INSERT INTO lore_entities(id,project_id,world_id,entity_type,name,description,metadata_json,created_at,updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,json_object('attributes',json(?7),'sources',json(?8)),?9,?9)",
            params![id,project,fields.world_id,fields.entity_type,fields.name,fields.description,attributes,sources,now],
        ))?;
        (id, 1, None, "initial", "采用新的设定提案")
    };
    let snapshot = serde_json::to_string(fields).map_err(|_| INVALID)?;
    let hash = read::seal(snapshot.as_bytes());
    require_one(tx.execute(
        "INSERT INTO revisions(id,environment_id,project_id,subject_type,subject_id,revision_number,
          parent_revision_id,transaction_id,revision_kind,operation_summary,snapshot_scope,
          snapshot_schema_version,snapshot_json,snapshot_hash,integrity_status,source,created_at)
         VALUES(?1,?2,?3,'lore_entity',?4,?5,?6,?7,?8,?9,'entity',1,?10,?11,'verified','user',?12)",
        params![ids::new_id()?,ENVIRONMENT,project,id,revision,parent,transaction,kind,summary,snapshot,hash,now],
    ))?;
    transition(tx, proposal, "confirmed", Some(&id), now)?;
    Ok(id)
}
