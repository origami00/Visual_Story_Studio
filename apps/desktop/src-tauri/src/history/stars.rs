//! A star is an author action on a named version, not a change to its sealed
//! body or metadata. Project it from the same D10 log, ordered independently
//! of wall-clock time and the (unchanged) document revision.
use super::{CONFLICT, INVALID};
use crate::{
    ids, manuscripts,
    save::{self, Command, Effect, sql_error},
    snapshots,
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Mark {
    snapshot_id: String,
    chapter_id: String,
    document_id: String,
    starred: bool,
    mark_no: i64,
}

pub(super) fn states(
    db: &Connection,
    project: &str,
    document: &str,
    chapter: &str,
) -> Result<HashMap<String, i64>, String> {
    let mut q=db.prepare_cached(
        "SELECT e.operation_data_json, r.result_json,
            EXISTS (SELECT 1 FROM edit_sessions s WHERE s.id=e.session_id
              AND s.project_id=e.project_id AND s.environment_id=e.environment_id
              AND s.document_id=e.target_id AND s.variant_id IS NULL AND s.status='closed')
         FROM edit_operations e
         LEFT JOIN command_receipts r ON r.project_id=e.project_id AND r.environment_id=e.environment_id
          AND r.command_id=e.command_id AND r.operation_id=e.id AND r.command_type=e.operation_type
          AND r.session_id=e.session_id AND r.operation_group_id=e.operation_group_id AND r.transaction_id=e.transaction_id
         WHERE e.environment_id='development' AND e.project_id=?1 AND e.target_type='document' AND e.target_id=?2
         AND e.operation_type='history.star'
         AND (json_extract(r.result_json,'$.chapter_id')=?3 OR json_extract(e.operation_data_json,'$.chapter_id')=?3)
         ORDER BY json_extract(r.result_json,'$.mark_no')"
    ).map_err(sql_error)?;
    let rows = q
        .query_map(params![project, document, chapter], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, bool>(2)?,
            ))
        })
        .map_err(sql_error)?;
    let mut marks = HashMap::<String, i64>::new();
    for row in rows {
        let (record, receipt, session_ok) = row.map_err(sql_error)?;
        let mark: Mark = serde_json::from_str(&record).map_err(|_| INVALID)?;
        if !session_ok
            || receipt.as_deref() != Some(record.as_str())
            || mark.document_id != document
            || mark.chapter_id != chapter
            || !ids::valid_id(&mark.snapshot_id)
            || mark.mark_no != marks.get(&mark.snapshot_id).copied().unwrap_or(0) + 1
            || mark.starred != (mark.mark_no % 2 == 1)
        {
            return Err(INVALID.into());
        }
        marks.insert(mark.snapshot_id, mark.mark_no);
    }
    Ok(marks)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct StarRequest {
    pub document_id: String,
    pub chapter_id: String,
    pub expected_revision: i64,
    pub snapshot_id: String,
    pub known_mark: i64,
    pub command_id: String,
}

pub(crate) fn toggle(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: StarRequest,
) -> Result<(), String> {
    let StarRequest {
        document_id,
        chapter_id,
        expected_revision,
        snapshot_id,
        known_mark,
        command_id,
    } = request;
    if !(0..serde_jcs::MAX_SAFE_INTEGER as i64).contains(&known_mark)
        || !ids::valid_id(&snapshot_id)
    {
        return Err("COMMAND_INVALID".into());
    }
    let mark = Mark {
        document_id,
        chapter_id,
        snapshot_id,
        mark_no: known_mark + 1,
        starred: known_mark % 2 == 0,
    };
    let cmd = Command::new(
        project,
        actor,
        &command_id,
        "history.star",
        json!({"mark":mark,"expected_revision":expected_revision}),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let work = manuscripts::get(&tx, project, &mark.document_id)?;
    if let Some(reply) = cmd.replay(&tx)? {
        if reply != json!(mark) {
            return Err(INVALID.into());
        }
        return tx.commit().map_err(sql_error);
    }
    save::selected(&work, Some(&mark.chapter_id))?;
    if work.revision != expected_revision
        || states(&tx, project, &mark.document_id, &mark.chapter_id)?
            .get(&mark.snapshot_id)
            .copied()
            .unwrap_or(0)
            != known_mark
    {
        return Err(CONFLICT.into());
    }
    snapshots::preview(&tx, project, &work, &mark.chapter_id, &mark.snapshot_id)?;
    let manual: bool = tx
        .query_row(
            "SELECT revision_kind='manual' FROM revisions WHERE id=?1",
            [&mark.snapshot_id],
            |r| r.get(0),
        )
        .map_err(sql_error)?;
    if !manual {
        return Err("COMMAND_INVALID".into());
    }
    let now = ids::now_ms().max(work.updated_at);
    cmd.commit(tx,&work,now,Effect{
        group:ids::new_id()?, result:json!(mark), forward:json!(mark),
        inverse:json!({"snapshot_id":mark.snapshot_id,"starred":!mark.starred,"mark_no":known_mark}),
    })
}
