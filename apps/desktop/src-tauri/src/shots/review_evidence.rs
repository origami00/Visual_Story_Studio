//! Production status can be entered in the shot editor. Only the separately
//! sealed review action attests to a verified fixed media version.
use super::*;
use rusqlite::OptionalExtension;

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Evidence {
    pub(super) shot_id: String,
    pin: Pin,
    pub(super) applies: bool,
}

pub(super) fn latest(
    db: &Connection,
    project: &str,
    work: &str,
    shot: &Shot,
    revision: i64,
) -> Result<Option<Evidence>, String> {
    // Work revisions give an exact ordering even when receipt timestamps tie.
    let mut query = db.prepare_cached(
            "SELECT json_extract(o.operation_data_json,'$.action'),
                json_extract(o.inverse_data_json,'$.shot'),o.source
             FROM edit_operations o
             JOIN command_receipts r ON r.operation_id=o.id AND r.project_id=o.project_id
                AND r.environment_id=o.environment_id AND r.session_id=o.session_id
                AND r.command_id=o.command_id AND r.command_type=o.operation_type
                AND r.transaction_id=o.transaction_id AND r.operation_group_id=o.operation_group_id
                AND r.result_schema_version=1
             JOIN edit_sessions s ON s.id=o.session_id AND s.project_id=o.project_id
                AND s.environment_id=o.environment_id AND s.status='closed' AND s.variant_id IS NULL
             JOIN documents d ON d.id=s.document_id AND d.work_id=?3 AND d.editor_type=s.editor_type
             WHERE o.project_id=?1 AND o.target_type='production_shot' AND o.target_id=?2
                AND o.environment_id='development' AND o.operation_type='production_shot.edit'
                AND o.sequence_no=1 AND o.status IN ('applied','redo_applied')
                AND json_type(r.result_json,'$.revision')='integer'
                AND json_extract(r.result_json,'$.revision') BETWEEN 1 AND ?4
                AND json_extract(r.result_json,'$.revision')=json_extract(o.operation_data_json,'$.revision')
                AND (
                    (json_extract(o.operation_data_json,'$.action.kind')='reviewShot'
                     AND json_extract(o.operation_data_json,'$.action.id')=?2)
                  OR
                    (json_extract(o.operation_data_json,'$.action.kind')='putShot'
                     AND json_extract(o.operation_data_json,'$.action.shot.id')=?2
                     AND json_extract(o.operation_data_json,'$.action.shot.productionStatus')
                         IS NOT json_extract(o.inverse_data_json,'$.shot.productionStatus'))
                )
             ORDER BY json_extract(r.result_json,'$.revision') DESC LIMIT 1",
    ).map_err(sql_error)?;
    let entry: Option<(String, Option<String>, String)> = query
        .query_row(params![project, shot.id, work, revision], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .optional()
        .map_err(sql_error)?;
    let Some((action, previous, origin)) = entry else {
        return Ok(None);
    };
    let parsed: Action = serde_json::from_str(&action).map_err(|_| "HISTORY_INVALID")?;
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
    let previous: Shot = serde_json::from_str(previous.as_deref().ok_or("HISTORY_INVALID")?)
        .map_err(|_| "HISTORY_INVALID")?;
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
