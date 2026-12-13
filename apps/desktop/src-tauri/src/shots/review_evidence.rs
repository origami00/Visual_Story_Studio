//! Production status can be entered in the shot editor. Only the separately
//! sealed review action attests to a verified fixed media version.
use super::*;
use std::collections::HashMap;

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Evidence {
    pub(super) shot_id: String,
    pin: Pin,
    pub(super) applies: bool,
}

pub(super) fn for_shots(
    db: &Connection,
    project: &str,
    work: &str,
    shots: &[&Shot],
    revision: i64,
) -> Result<Vec<Evidence>, String> {
    if shots.is_empty() {
        return Ok(Vec::new());
    }
    let by_id: HashMap<_, _> = shots.iter().map(|&shot| (shot.id.as_str(), shot)).collect();
    let ids = json!(
        shots
            .iter()
            .map(|shot| shot.id.as_str())
            .collect::<Vec<_>>()
    )
    .to_string();
    // The driving rows are the approved IDs from this work's loaded snapshot.
    // CROSS JOIN keeps unrelated project receipts out of the search. SQLite
    // returns the bare operation ID from the row containing the single MAX;
    // the work revision is unique and remains ordered if timestamps tie.
    let mut query = db.prepare_cached(
            "SELECT targets.value,json_extract(hit.operation_data_json,'$.action'),
                json_extract(hit.inverse_data_json,'$.shot'),hit.source
             FROM json_each(?2) targets
             CROSS JOIN edit_operations hit ON hit.id=(
             SELECT CASE WHEN max(json_extract(r.result_json,'$.revision')) IS NOT NULL THEN o.id END
             FROM edit_operations o INDEXED BY idx_edit_operations_target_created
             CROSS JOIN command_receipts r ON r.operation_id=o.id AND r.project_id=o.project_id
                AND r.environment_id=o.environment_id AND r.session_id=o.session_id
                AND r.command_id=o.command_id AND r.command_type=o.operation_type
                AND r.transaction_id=o.transaction_id AND r.operation_group_id=o.operation_group_id
                AND r.result_schema_version=1
             CROSS JOIN edit_sessions s ON s.id=o.session_id AND s.project_id=o.project_id
                AND s.environment_id=o.environment_id AND s.status='closed' AND s.variant_id IS NULL
             CROSS JOIN documents d ON d.id=s.document_id AND d.work_id=?3 AND d.editor_type=s.editor_type
             WHERE o.project_id=?1 AND o.target_type='production_shot' AND o.target_id=targets.value
                AND o.environment_id='development' AND o.operation_type='production_shot.edit'
                AND o.sequence_no=1 AND o.status IN ('applied','redo_applied')
                AND json_type(r.result_json,'$.revision')='integer'
                AND json_extract(r.result_json,'$.revision') BETWEEN 1 AND ?4
                AND json_extract(r.result_json,'$.revision')=json_extract(o.operation_data_json,'$.revision')
                AND (
                    (json_extract(o.operation_data_json,'$.action.kind')='reviewShot'
                     AND json_extract(o.operation_data_json,'$.action.id')=targets.value)
                  OR
                    (json_extract(o.operation_data_json,'$.action.kind')='putShot'
                     AND json_extract(o.operation_data_json,'$.action.shot.id')=targets.value
                     AND json_extract(o.operation_data_json,'$.action.shot.productionStatus')
                         IS NOT json_extract(o.inverse_data_json,'$.shot.productionStatus'))
                )
             )
             WHERE json_extract(hit.operation_data_json,'$.action.kind')='reviewShot'
               AND json_extract(hit.operation_data_json,'$.action.productionStatus')='approved'
               AND hit.source='user'",
    ).map_err(sql_error)?;
    let mut rows = query
        .query(params![project, ids, work, revision])
        .map_err(sql_error)?;
    let mut records = HashMap::new();
    while let Some(row) = rows.next().map_err(sql_error)? {
        let id: String = row.get(0).map_err(sql_error)?;
        let shot = by_id.get(id.as_str()).ok_or("HISTORY_INVALID")?;
        let action: String = row.get(1).map_err(sql_error)?;
        let previous: Option<String> = row.get(2).map_err(sql_error)?;
        let origin: String = row.get(3).map_err(sql_error)?;
        if let Some(record) = evidence(shot, &action, previous.as_deref(), &origin)? {
            records.insert(id, record);
        }
    }
    Ok(shots
        .iter()
        .filter_map(|shot| records.remove(&shot.id))
        .collect())
}

fn evidence(
    shot: &Shot,
    action: &str,
    previous: Option<&str>,
    origin: &str,
) -> Result<Option<Evidence>, String> {
    let parsed: Action = serde_json::from_str(action).map_err(|_| "HISTORY_INVALID")?;
    let Action::Review {
        id,
        production_status,
        pin: Some(pin),
    } = parsed
    else {
        return Ok(None);
    };
    if production_status != "approved" || origin != "user" || shot.id != id {
        return Ok(None);
    }
    let previous: Shot =
        serde_json::from_str(previous.ok_or("HISTORY_INVALID")?).map_err(|_| "HISTORY_INVALID")?;
    if previous.id != shot.id || !previous.pins.contains(&pin) || !previous.valid() {
        return Err("HISTORY_INVALID".into());
    }
    let applies = shot.pins.contains(&pin)
        && previous.source_type == shot.source_type
        && previous.source_item_id == shot.source_item_id
        && previous.source_board_id == shot.source_board_id
        && previous.node_id == shot.node_id
        && previous.duration_ms == shot.duration_ms
        && previous.brief.visual == shot.brief.visual;
    Ok(Some(Evidence {
        shot_id: id,
        pin,
        applies,
    }))
}
