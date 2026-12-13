use super::*;
pub(super) struct Changed {
    pub target: &'static str,
    pub id: String,
    pub work_id: Option<String>,
    pub before: Value,
}
fn person(data: &Catalog, id: &str) -> Result<(), String> {
    data.characters
        .iter()
        .any(|c| c.id == id && !c.archived)
        .then_some(())
        .ok_or(MISSING.into())
}
fn active_node<'a>(data: &'a Catalog, id: &str) -> Result<&'a Node, String> {
    let node = data
        .nodes
        .iter()
        .find(|n| n.id == id && !n.archived)
        .ok_or(MISSING)?;
    if !data
        .works
        .iter()
        .any(|w| w.id == node.work_id && !w.archived)
    {
        return Err(MISSING.into());
    }
    Ok(node)
}
fn fields_valid(data: &Catalog, fields: &PresentationFields) -> Result<(), String> {
    if !label(&fields.presentation_type, 64)
        || !(0..=MAX).contains(&fields.reveal_order)
        || !text(&fields.description)
    {
        return Err(INVALID.into());
    }
    if let Some(id) = &fields.viewpoint_character_id {
        person(data, id)?
    }
    Ok(())
}
fn expected(actual: i64, wanted: i64) -> Result<(), String> {
    if actual != wanted || actual >= MAX {
        Err(CONFLICT.into())
    } else {
        Ok(())
    }
}
pub(super) fn record(data: &Catalog, target: &str, id: &str) -> Result<Value, String> {
    let value = match target {
        "event_presentation" => serde_json::to_value(
            data.presentations
                .iter()
                .find(|r| r.id == id)
                .ok_or(MISSING)?,
        ),
        "story_node_character_link" => serde_json::to_value(
            data.scene_characters
                .iter()
                .find(|r| r.id == id)
                .ok_or(MISSING)?,
        ),
        "inciting_incident_profile" => serde_json::to_value(
            data.incident_profiles
                .iter()
                .find(|r| r.event_id == id)
                .ok_or(MISSING)?,
        ),
        _ => return Err(INVALID.into()),
    };
    value.map_err(|_| CORRUPT.into())
}
pub(super) fn owned(
    db: &Connection,
    project: &str,
    target: &str,
    id: &str,
) -> Result<bool, String> {
    if !ids::valid_id(id) {
        return Ok(false);
    }
    let sql_text = match target {
        "event_presentation" => {
            "SELECT EXISTS(SELECT 1 FROM event_presentations WHERE id=?1 AND project_id=?2)"
        }
        "story_node_character_link" => {
            "SELECT EXISTS(SELECT 1 FROM story_node_character_links WHERE id=?1 AND project_id=?2)"
        }
        "inciting_incident_profile" => {
            "SELECT EXISTS(SELECT 1 FROM inciting_incident_profiles WHERE event_id=?1 AND project_id=?2)"
        }
        _ => return Ok(false),
    };
    db.query_row(sql_text, params![id, project], |r| r.get(0))
        .map_err(sql)
}
pub(super) fn apply(
    tx: &Transaction<'_>,
    data: &Catalog,
    action: &Action,
    now: i64,
) -> Result<Changed, String> {
    let project = &data.project_id;
    match action {
        Action::CreatePresentation {
            event_work_link_id,
            node_id,
            fields,
        } => {
            fields_valid(data, fields)?;
            let node = active_node(data, node_id)?;
            let link = data
                .event_work_links
                .iter()
                .find(|l| &l.id == event_work_link_id && l.active && l.work_id == node.work_id)
                .ok_or(MISSING)?;
            if !data
                .events
                .iter()
                .any(|e| e.id == link.event_id && !e.archived)
            {
                return Err(MISSING.into());
            }
            let id = ids::new_id()?;
            one(tx.execute("INSERT INTO event_presentations(id,project_id,event_work_link_id,event_id,work_id,node_id,presentation_type,viewpoint_character_id,reveal_order,is_primary,description,created_at,updated_at)
                VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?12)",params![id,project,link.id,link.event_id,link.work_id,node_id,fields.presentation_type,fields.viewpoint_character_id,fields.reveal_order,fields.is_primary,fields.description,now]))?;
            Ok(Changed {
                target: "event_presentation",
                id,
                work_id: Some(node.work_id.clone()),
                before: Value::Null,
            })
        }
        Action::EditPresentation {
            id,
            revision: rev,
            fields,
        } => {
            let row = data
                .presentations
                .iter()
                .find(|r| &r.id == id && !r.archived)
                .ok_or(MISSING)?;
            expected(row.revision, *rev)?;
            fields_valid(data, fields)?;
            active_node(data, &row.node_id)?;
            one(tx.execute("UPDATE event_presentations SET presentation_type=?1,viewpoint_character_id=?2,reveal_order=?3,is_primary=?4,description=?5,revision=revision+1,updated_at=max(updated_at,?6)
                WHERE id=?7 AND project_id=?8 AND revision=?9 AND deleted_at IS NULL",params![fields.presentation_type,fields.viewpoint_character_id,fields.reveal_order,fields.is_primary,fields.description,now,id,project,row.revision]))?;
            Ok(Changed {
                target: "event_presentation",
                id: id.clone(),
                work_id: Some(row.work_id.clone()),
                before: json!(row),
            })
        }
        Action::ArchivePresentation { id, revision: rev }
        | Action::RestorePresentation { id, revision: rev } => {
            let restore = matches!(action, Action::RestorePresentation { .. });
            let row = data
                .presentations
                .iter()
                .find(|r| &r.id == id && r.archived == restore)
                .ok_or(MISSING)?;
            expected(row.revision, *rev)?;
            if restore {
                active_node(data, &row.node_id)?;
                fields_valid(data, &row.fields)?;
                if !data
                    .event_work_links
                    .iter()
                    .any(|l| l.id == row.event_work_link_id && l.active)
                    || !data
                        .events
                        .iter()
                        .any(|e| e.id == row.event_id && !e.archived)
                {
                    return Err(MISSING.into());
                }
            }
            one(tx.execute("UPDATE event_presentations SET deleted_at=CASE WHEN ?1 THEN NULL ELSE max(updated_at,?2) END,revision=revision+1,updated_at=max(updated_at,?2)
                WHERE id=?3 AND project_id=?4 AND revision=?5 AND (deleted_at IS NOT NULL)=?1",params![restore,now,id,project,row.revision]))?;
            Ok(Changed {
                target: "event_presentation",
                id: id.clone(),
                work_id: Some(row.work_id.clone()),
                before: json!(row),
            })
        }
        Action::AddCharacter {
            character_work_link_id,
            node_id,
            description,
        } => {
            if !text(description) {
                return Err(INVALID.into());
            }
            let node = active_node(data, node_id)?;
            let link = data
                .character_work_links
                .iter()
                .find(|l| &l.id == character_work_link_id && l.active && l.work_id == node.work_id)
                .ok_or(MISSING)?;
            person(data, &link.character_id)?;
            if data.scene_characters.iter().any(|r| {
                r.node_id == *node_id && r.character_id == link.character_id && !r.archived
            }) {
                return Err("此人物已有该场景的有效关联。".into());
            }
            let id = ids::new_id()?;
            one(tx.execute("INSERT INTO story_node_character_links(id,project_id,work_id,node_id,character_work_link_id,character_id,description,created_at,updated_at)
                VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?8)",params![id,project,node.work_id,node_id,link.id,link.character_id,description,now]))?;
            Ok(Changed {
                target: "story_node_character_link",
                id,
                work_id: Some(node.work_id.clone()),
                before: Value::Null,
            })
        }
        Action::EditCharacterLink {
            id,
            revision: rev,
            description,
        } => {
            if !text(description) {
                return Err(INVALID.into());
            }
            let row = data
                .scene_characters
                .iter()
                .find(|r| &r.id == id && !r.archived)
                .ok_or(MISSING)?;
            expected(row.revision, *rev)?;
            active_node(data, &row.node_id)?;
            one(tx.execute("UPDATE story_node_character_links SET description=?1,revision=revision+1,updated_at=max(updated_at,?2) WHERE id=?3 AND project_id=?4 AND revision=?5 AND deleted_at IS NULL",params![description,now,id,project,row.revision]))?;
            Ok(Changed {
                target: "story_node_character_link",
                id: id.clone(),
                work_id: Some(row.work_id.clone()),
                before: json!(row),
            })
        }
        Action::ArchiveCharacterLink { id, revision: rev }
        | Action::RestoreCharacterLink { id, revision: rev } => {
            let restore = matches!(action, Action::RestoreCharacterLink { .. });
            let row = data
                .scene_characters
                .iter()
                .find(|r| &r.id == id && r.archived == restore)
                .ok_or(MISSING)?;
            expected(row.revision, *rev)?;
            if restore {
                active_node(data, &row.node_id)?;
                person(data, &row.character_id)?;
                if !data
                    .character_work_links
                    .iter()
                    .any(|l| l.id == row.character_work_link_id && l.active)
                {
                    return Err(MISSING.into());
                }
            }
            one(tx.execute("UPDATE story_node_character_links SET deleted_at=CASE WHEN ?1 THEN NULL ELSE max(updated_at,?2) END,revision=revision+1,updated_at=max(updated_at,?2)
                WHERE id=?3 AND project_id=?4 AND revision=?5 AND (deleted_at IS NOT NULL)=?1",params![restore,now,id,project,row.revision]))?;
            Ok(Changed {
                target: "story_node_character_link",
                id: id.clone(),
                work_id: Some(row.work_id.clone()),
                before: json!(row),
            })
        }
        Action::SaveIncident {
            event_id,
            expected_revision,
            fields,
        } => {
            if !read::incident_valid(fields) {
                return Err(INVALID.into());
            }
            person(data, &fields.protagonist_id)?;
            if !data.events.iter().any(|e| &e.id == event_id && !e.archived) {
                return Err(MISSING.into());
            }
            let old = data
                .incident_profiles
                .iter()
                .find(|p| &p.event_id == event_id);
            match (old, expected_revision) {
                (None, None) => {}
                (Some(old), Some(rev)) if !old.archived => expected(old.revision, *rev)?,
                _ => return Err(CONFLICT.into()),
            }
            if let Some(old) = old {
                one(tx.execute("UPDATE inciting_incident_profiles SET protagonist_id=?1,initial_equilibrium=?2,disruption=?3,new_desire=?4,dramatic_question=?5,initial_obstacle=?6,life_change_description=?7,revision=revision+1,updated_at=max(updated_at,?8)
                    WHERE event_id=?9 AND project_id=?10 AND revision=?11 AND deleted_at IS NULL",params![fields.protagonist_id,fields.initial_equilibrium,fields.disruption,fields.new_desire,fields.dramatic_question,fields.initial_obstacle,fields.life_change_description,now,event_id,project,old.revision]))?;
            } else {
                one(tx.execute("INSERT INTO inciting_incident_profiles(event_id,project_id,protagonist_id,initial_equilibrium,disruption,new_desire,dramatic_question,initial_obstacle,life_change_description,created_at,updated_at)
                    VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?10)",params![event_id,project,fields.protagonist_id,fields.initial_equilibrium,fields.disruption,fields.new_desire,fields.dramatic_question,fields.initial_obstacle,fields.life_change_description,now]))?;
            }
            Ok(Changed {
                target: "inciting_incident_profile",
                id: event_id.clone(),
                work_id: None,
                before: json!(old),
            })
        }
        Action::ArchiveIncident {
            event_id,
            revision: rev,
        }
        | Action::RestoreIncident {
            event_id,
            revision: rev,
        } => {
            let restore = matches!(action, Action::RestoreIncident { .. });
            let old = data
                .incident_profiles
                .iter()
                .find(|p| &p.event_id == event_id && p.archived == restore)
                .ok_or(MISSING)?;
            expected(old.revision, *rev)?;
            if restore {
                person(data, &old.fields.protagonist_id)?;
                if !data.events.iter().any(|e| &e.id == event_id && !e.archived) {
                    return Err(MISSING.into());
                }
            }
            one(tx.execute("UPDATE inciting_incident_profiles SET deleted_at=CASE WHEN ?1 THEN NULL ELSE max(updated_at,?2) END,revision=revision+1,updated_at=max(updated_at,?2)
                WHERE event_id=?3 AND project_id=?4 AND revision=?5 AND (deleted_at IS NOT NULL)=?1",params![restore,now,event_id,project,old.revision]))?;
            Ok(Changed {
                target: "inciting_incident_profile",
                id: event_id.clone(),
                work_id: None,
                before: json!(old),
            })
        }
    }
}

const SCHEMA: &str = "vss.story_usage_history.v1";
pub(super) fn snapshot(
    tx: &Transaction<'_>,
    command: &Command<'_>,
    project: &str,
    changed: &Changed,
    after: &Value,
    name: &str,
    now: i64,
) -> Result<(String, String), String> {
    let (subject_type, subject_id) = changed
        .work_id
        .as_ref()
        .map_or(("project", project), |id| ("work", id.as_str()));
    let previous:Option<(String,i64)>=tx.query_row("SELECT id,revision_number FROM revisions WHERE project_id=?1 AND subject_type=?2 AND subject_id=?3 AND environment_id='development' ORDER BY revision_number DESC LIMIT 1",params![project,subject_type,subject_id],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(sql)?;
    let (number, parent) = match previous {
        Some((id, n)) if (1..MAX).contains(&n) => (n + 1, Some(id)),
        None => (1, None),
        _ => return Err("HISTORY_INVALID".into()),
    };
    let id = ids::new_id()?;
    let envelope = json!({"schema":SCHEMA,"projectId":project,"subjectType":subject_type,"subjectId":subject_id,"targetType":changed.target,"targetId":changed.id,
        "transactionId":command.transaction(),"name":name,"before":changed.before,"after":after});
    let raw = envelope.to_string();
    let hash = digest(raw.as_bytes());
    one(tx.execute("INSERT INTO revisions(id,environment_id,project_id,subject_type,subject_id,revision_number,parent_revision_id,transaction_id,revision_kind,operation_summary,snapshot_scope,snapshot_schema_version,snapshot_json,snapshot_hash,integrity_status,source,created_at)
        VALUES(?1,'development',?2,?3,?4,?5,?6,?7,'milestone',?8,'aggregate',1,?9,?10,'verified','user',?11)",params![id,project,subject_type,subject_id,number,parent,command.transaction(),json!({"schema":SCHEMA,"targetType":changed.target,"targetId":changed.id,"name":name}).to_string(),raw,hash,now]))?;
    Ok((id, hash))
}
pub(super) fn verify_snapshot(
    db: &Connection,
    project: &str,
    receipt: &Value,
) -> Result<(), String> {
    let id = receipt["snapshotId"].as_str().ok_or("HISTORY_INVALID")?;
    let (raw,hash,transaction,subject_type,subject_id):(String,String,String,String,String)=db.query_row("SELECT snapshot_json,snapshot_hash,transaction_id,subject_type,subject_id FROM revisions
        WHERE id=?1 AND project_id=?2 AND environment_id='development' AND snapshot_schema_version=1 AND snapshot_scope='aggregate' AND integrity_status='verified'",params![id,project],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).map_err(|_|"HISTORY_INVALID")?;
    let value: Value = serde_json::from_str(&raw).map_err(|_| "HISTORY_INVALID")?;
    if hash != digest(raw.as_bytes())
        || receipt["snapshotHash"] != hash
        || value["schema"] != SCHEMA
        || value["projectId"] != project
        || value["targetType"] != receipt["targetType"]
        || value["targetId"] != receipt["recordId"]
        || value["transactionId"] != transaction
        || value["subjectType"] != subject_type
        || value["subjectId"] != subject_id
    {
        return Err("HISTORY_INVALID".into());
    }
    let (result,forward):(String,String)=db.query_row("SELECT r.result_json,e.operation_data_json FROM command_receipts r JOIN edit_operations e ON e.id=r.operation_id AND e.command_id=r.command_id
        WHERE r.project_id=?1 AND r.environment_id='development' AND r.transaction_id=?2 AND r.command_type='story_usage.edit'",params![project,transaction],|r|Ok((r.get(0)?,r.get(1)?))).map_err(|_|"HISTORY_INVALID")?;
    let result: Value = serde_json::from_str(&result).map_err(|_| "HISTORY_INVALID")?;
    let forward: Value = serde_json::from_str(&forward).map_err(|_| "HISTORY_INVALID")?;
    if &result != receipt || forward["snapshotId"] != id || forward["snapshotHash"] != hash {
        return Err("HISTORY_INVALID".into());
    }
    Ok(())
}
