use super::{Kind, Value, rows};
use crate::{
    save::Command,
    worldbook::{BAD_HISTORY, read::seal},
};
use rusqlite::{Connection, params};
use serde::Serialize;
use serde_json::json;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Version {
    source: String,
    id: String,
    transaction_id: String,
    created_at: i64,
    revision: Option<i64>,
    fields: Option<String>,
    verified: bool,
    proposal_id: Option<String>,
}

struct Operation {
    id: String,
    transaction: String,
    time: i64,
    target: String,
    command: Option<String>,
    kind: String,
    forward: String,
    document: Option<String>,
    digest: Option<String>,
    result: Option<String>,
}

fn submitted(op: &Operation, project: &str, actor: &str) -> Result<Version, String> {
    let kind = op.kind.as_str();
    let mut item = Version {
        source: kind.into(),
        id: op.id.clone(),
        transaction_id: op.transaction.clone(),
        created_at: op.time,
        revision: None,
        fields: None,
        verified: false,
        proposal_id: None,
    };
    let (Some(document), Some(digest), Some(raw_result), Some(command)) =
        (&op.document, &op.digest, &op.result, &op.command)
    else {
        return Ok(item);
    };
    let forward: Value = serde_json::from_str(&op.forward).map_err(|_| BAD_HISTORY)?;
    let result: Value = serde_json::from_str(raw_result).map_err(|_| BAD_HISTORY)?;
    let (payload, fields, revision, proposal) = if kind == "event_graph.edit" {
        let Some(rev) = forward["revision"].as_i64().filter(|n| *n > 0) else {
            return Ok(item);
        };
        let action = &forward["action"];
        if action["kind"] != "putEvent"
            || action["event"]["id"] != op.target
            || result != json!({"revision":rev})
        {
            return Ok(item);
        }
        (
            json!({"documentId":document,"expectedRevision":rev-1,"action":action}),
            &action["event"],
            Some(rev),
            None,
        )
    } else {
        let edit = &forward["edit"];
        let expected = match kind {
            "worldbook.save_world" => "saveWorld",
            "worldbook.save_rule" => "saveRule",
            "worldbook.propose" => "propose",
            "worldbook.confirm" => "confirm",
            "worldbook.request_review" => "requestReview",
            _ => "reject",
        };
        if edit["kind"] != expected
            || result
                != json!({"projectId":project,"commandId":command,
            "recordId":op.target,"previousSnapshot":forward["previousSnapshot"],"snapshot":forward["snapshot"]})
        {
            return Ok(item);
        }
        let ref_id = match kind {
            "worldbook.save_world" => edit["worldId"].as_str(),
            "worldbook.save_rule" => edit["ruleId"].as_str(),
            "worldbook.confirm" => edit["entityId"].as_str(),
            "worldbook.request_review" | "worldbook.reject" => edit["proposalId"].as_str(),
            _ => None,
        };
        if ref_id.is_some_and(|id| id != op.target) {
            return Ok(item);
        }
        let revision = if matches!(expected, "saveWorld" | "saveRule") {
            if ref_id.is_none() {
                Some(1)
            } else {
                edit["revision"].as_i64().and_then(|n| n.checked_add(1))
            }
        } else {
            None
        };
        (
            json!({"documentId":document,"snapshot":forward["previousSnapshot"],"edit":edit}),
            &edit["fields"],
            revision,
            edit["proposalId"].as_str().map(str::to_owned),
        )
    };
    let computed = Command::request_digest(project, actor, command, kind, &payload, "user")?;
    if &computed == digest {
        item.verified = true;
        item.fields = (!fields.is_null()).then(|| fields.to_string());
        item.revision = revision;
        item.proposal_id = proposal;
    }
    Ok(item)
}

pub(super) fn load(
    db: &Connection,
    project: &str,
    actor: &str,
    kind: Kind,
    id: &str,
) -> Result<Vec<Version>, String> {
    let filter=match kind {
        Kind::World=>"o.target_type='world' AND o.target_id=?2 AND o.operation_type='worldbook.save_world'",
        Kind::Rule=>"o.target_type='setting_rule' AND o.target_id=?2 AND o.operation_type='worldbook.save_rule'",
        Kind::Event=>"o.target_type='story_event' AND o.target_id=?2 AND o.operation_type='event_graph.edit'",
        Kind::Entity=>"o.target_type='lore_entity' AND o.target_id=?2 AND o.operation_type='worldbook.confirm'",
        Kind::Proposal=>"(o.target_type='lore_proposal' AND o.target_id=?2 AND o.operation_type IN ('worldbook.propose','worldbook.request_review','worldbook.reject'))
          OR (o.target_type='lore_entity' AND o.operation_type='worldbook.confirm' AND o.target_id=(SELECT resolved_entity_id FROM lore_proposals WHERE project_id=?1 AND id=?2) AND json_extract(o.operation_data_json,'$.edit.proposalId')=?2)",
    };
    // Historical sessions still attest to records after their editing document is archived.
    // An operation without its matching closed session and receipt cannot attest to any fields.
    let sql=format!("SELECT o.id,o.transaction_id,o.created_at,o.target_id,o.command_id,o.operation_type,o.operation_data_json,d.id,r.request_hash,r.result_json
        FROM edit_operations o LEFT JOIN edit_sessions s ON s.id=o.session_id AND s.project_id=o.project_id AND s.environment_id=o.environment_id
            AND s.status='closed' AND s.variant_id IS NULL
        LEFT JOIN (documents d JOIN works w ON w.id=d.work_id) ON d.id=s.document_id AND w.project_id=o.project_id
        LEFT JOIN command_receipts r ON r.operation_id=o.id AND r.session_id=o.session_id AND r.command_id=o.command_id
            AND r.project_id=o.project_id AND r.environment_id=o.environment_id AND r.command_type=o.operation_type
            AND r.transaction_id=o.transaction_id AND r.operation_group_id=o.operation_group_id AND r.result_schema_version=1 AND o.sequence_no=1 AND o.source='user'
        WHERE o.project_id=?1 AND o.environment_id='development' AND ({filter}) ORDER BY o.created_at,o.id");
    let ops = rows(db, &sql, (project, id), |r| {
        Ok(Operation {
            id: r.get(0)?,
            transaction: r.get(1)?,
            time: r.get(2)?,
            target: r.get(3)?,
            command: r.get(4)?,
            kind: r.get(5)?,
            forward: r.get(6)?,
            document: r.get(7)?,
            digest: r.get(8)?,
            result: r.get(9)?,
        })
    })?;
    let mut versions = ops
        .iter()
        .map(|o| submitted(o, project, actor))
        .collect::<Result<Vec<_>, _>>()?;
    if kind == Kind::Entity {
        let snapshots=rows(db,"SELECT id,transaction_id,created_at,revision_number,snapshot_json,snapshot_hash,
            snapshot_scope='entity' AND snapshot_schema_version=1 AND integrity_status='verified'
            FROM revisions WHERE project_id=?1 AND environment_id='development' AND subject_type='lore_entity' AND subject_id=?2 ORDER BY revision_number",(project,id),|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,i64>(2)?,r.get::<_,i64>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,Option<String>>(5)?,r.get::<_,bool>(6)?)))?;
        let mut revisions = vec![];
        for (key, transaction, time, revision, raw, hash, valid) in snapshots {
            let verified = valid
                && raw
                    .as_ref()
                    .zip(hash.as_ref())
                    .is_some_and(|(v, h)| seal(v.as_bytes()) == *h);
            let mut proposal_id = None;
            if verified
                && let Some(p) = versions
                    .iter()
                    .find(|v| v.transaction_id == transaction && v.verified)
                    .and_then(|v| v.proposal_id.as_ref())
            {
                let linked:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM lore_proposals WHERE project_id=?1 AND id=?2 AND resolved_entity_id=?3 AND stage='confirmed' AND fields_json=?4)",params![project,p,id,raw],|r|r.get(0)).map_err(crate::save::sql_error)?;
                if linked {
                    proposal_id = Some(p.clone())
                }
            }
            revisions.push(Version {
                source: "sealed".into(),
                id: key,
                transaction_id: transaction,
                created_at: time,
                revision: Some(revision),
                fields: raw.filter(|_| verified),
                verified,
                proposal_id,
            })
        }
        return Ok(revisions);
    }
    versions.sort_by_key(|v| (v.created_at, v.revision));
    Ok(versions)
}
