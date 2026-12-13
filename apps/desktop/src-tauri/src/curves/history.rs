use super::*;
const SCHEMA: &str = "vss.curves_history.v1";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Summary {
    schema: String,
    project_id: String,
    work_id: String,
    document_id: String,
    transaction_id: String,
    number: i64,
    parent_id: Option<String>,
    target_type: String,
    target_id: String,
    entry: HistoryEntry,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    summary: Summary,
    view: CurveView,
}

pub(super) fn append(
    tx: &Transaction<'_>,
    command: &Command<'_>,
    view: &CurveView,
    name: &str,
    target_type: &str,
    target_id: &str,
    now: i64,
) -> Result<(HistoryEntry, String), String> {
    let previous:Option<(String,i64)>=tx.query_row("SELECT id,revision_number FROM revisions WHERE project_id=?1 AND subject_type='work' AND subject_id=?2 AND environment_id='development' ORDER BY revision_number DESC LIMIT 1",
        params![view.project_id,view.work_id],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(sql)?;
    let (number, parent_id) = match previous {
        Some((id, n)) if (1..MAX).contains(&n) => (n + 1, Some(id)),
        None => (1, None),
        _ => return Err("HISTORY_INVALID".into()),
    };
    let entry = HistoryEntry {
        id: ids::new_id()?,
        name: name.into(),
        revision: view.revision,
        created_at: now,
    };
    let summary = Summary {
        schema: SCHEMA.into(),
        project_id: view.project_id.clone(),
        work_id: view.work_id.clone(),
        document_id: view.document_id.clone(),
        transaction_id: command.transaction().into(),
        number,
        parent_id,
        target_type: target_type.into(),
        target_id: target_id.into(),
        entry: entry.clone(),
    };
    let mut scoped = view.clone();
    scoped.history.clear();
    let summary_json = serde_json::to_string(&summary).map_err(|_| CORRUPT)?;
    let parent_id = summary.parent_id.clone();
    let raw = serde_json::to_string(&Snapshot {
        summary,
        view: scoped,
    })
    .map_err(|_| CORRUPT)?;
    let hash = digest(raw.as_bytes());
    one(tx.execute("INSERT INTO revisions(id,environment_id,project_id,subject_type,subject_id,revision_number,parent_revision_id,transaction_id,revision_kind,
        operation_summary,snapshot_scope,snapshot_schema_version,snapshot_json,snapshot_hash,integrity_status,source,created_at)
        VALUES(?1,'development',?2,'work',?3,?4,?5,?6,'milestone',?7,'aggregate',1,?8,?9,'verified','user',?10)",
        params![entry.id,view.project_id,view.work_id,number,parent_id,command.transaction(),summary_json,raw,hash,now]))?;
    Ok((entry, hash))
}

const LIST:&str="SELECT v.id,v.operation_summary,v.revision_number,v.parent_revision_id,v.transaction_id,v.snapshot_hash,v.created_at,
    r.result_json,e.operation_data_json,
    (v.environment_id='development' AND v.project_id=?1 AND v.subject_type='work' AND v.subject_id=?2
     AND v.revision_kind='milestone' AND v.snapshot_scope='aggregate' AND v.snapshot_schema_version=1
     AND v.integrity_status='verified' AND v.snapshot_ref IS NULL AND v.source='user'
     AND r.command_type='curves.edit' AND r.result_schema_version=1 AND r.completed_at=v.created_at
     AND e.operation_type=r.command_type AND e.command_id=r.command_id AND e.source='user'
     AND e.created_at=v.created_at AND e.sequence_no=1 AND e.transaction_id=v.transaction_id
     AND e.operation_group_id=r.operation_group_id AND e.session_id=r.session_id
     AND s.id=r.session_id AND s.status='closed' AND s.document_id=json_extract(v.operation_summary,'$.documentId')
     AND s.project_id=?1 AND s.environment_id='development'
     AND e.target_type=json_extract(v.operation_summary,'$.targetType') AND e.target_id=json_extract(v.operation_summary,'$.targetId')
     AND ((v.revision_number=1 AND v.parent_revision_id IS NULL) OR EXISTS(SELECT 1 FROM revisions prev
        WHERE prev.id=v.parent_revision_id AND prev.project_id=?1 AND prev.environment_id='development'
          AND prev.subject_type='work' AND prev.subject_id=?2 AND prev.revision_number=v.revision_number-1))) IS TRUE
    FROM revisions v LEFT JOIN command_receipts r ON r.project_id=?1 AND r.environment_id=v.environment_id AND r.transaction_id=v.transaction_id AND r.command_type='curves.edit'
    LEFT JOIN edit_operations e ON e.id=r.operation_id AND e.project_id=?1 AND e.environment_id='development'
    LEFT JOIN edit_sessions s ON s.id=r.session_id
    WHERE v.subject_type='work' AND v.subject_id=?2 AND v.project_id=?1
      AND CASE WHEN json_valid(v.operation_summary) THEN json_extract(v.operation_summary,'$.schema')=?3 ELSE 0 END
    ORDER BY v.revision_number DESC";

pub(super) fn list(
    db: &Connection,
    project: &str,
    work: &str,
) -> Result<Vec<HistoryEntry>, String> {
    let mut query = db.prepare(LIST).map_err(sql)?;
    let mut rows = query.query(params![project, work, SCHEMA]).map_err(sql)?;
    let mut result = vec![];
    let mut seen = HashSet::new();
    let mut previous: Option<i64> = None;
    while let Some(row) = rows.next().map_err(sql)? {
        let raw: String = row.get(1).map_err(sql)?;
        let summary: Summary = serde_json::from_str(&raw).map_err(|_| "HISTORY_INVALID")?;
        let id: String = row.get(0).map_err(sql)?;
        let hash: String = row.get(5).map_err(sql)?;
        let receipt: Value =
            serde_json::from_str(&row.get::<_, String>(7).map_err(|_| "HISTORY_INVALID")?)
                .map_err(|_| "HISTORY_INVALID")?;
        let forward: Value =
            serde_json::from_str(&row.get::<_, String>(8).map_err(|_| "HISTORY_INVALID")?)
                .map_err(|_| "HISTORY_INVALID")?;
        if !row.get::<_, bool>(9).map_err(sql)?
            || summary.schema != SCHEMA
            || summary.project_id != project
            || summary.work_id != work
            || summary.entry.id != id
            || !seen.insert(id.clone())
            || !ids::valid_id(&id)
            || !ids::valid_id(&summary.document_id)
            || !ids::valid_id(&summary.transaction_id)
            || !ids::valid_id(&summary.target_id)
            || !["curve_definition", "curve_series"].contains(&summary.target_type.as_str())
            || !revision(summary.entry.revision)
            || previous.is_some_and(|p| summary.entry.revision >= p)
            || summary.number != row.get::<_, i64>(2).map_err(sql)?
            || summary.parent_id != row.get::<_, Option<String>>(3).map_err(sql)?
            || summary.transaction_id != row.get::<_, String>(4).map_err(sql)?
            || summary.entry.created_at != row.get::<_, i64>(6).map_err(sql)?
            || receipt
                != json!({"revision":summary.entry.revision,"snapshotId":id,"snapshotHash":hash})
            || forward["snapshotId"] != id
            || forward["snapshotHash"] != hash
        {
            return Err("HISTORY_INVALID".into());
        }
        previous = Some(summary.entry.revision);
        result.push(summary.entry);
    }
    Ok(result)
}

pub(super) fn preview(
    db: &Connection,
    project: &str,
    _document: &str,
    work: &str,
    id: &str,
) -> Result<CurveView, String> {
    if !ids::valid_id(id) {
        return Err(INVALID.into());
    }
    let entry = list(db, project, work)?
        .into_iter()
        .find(|e| e.id == id)
        .ok_or(MISSING)?;
    let (raw,hash,summary):(String,String,String)=db.query_row("SELECT snapshot_json,snapshot_hash,operation_summary FROM revisions
        WHERE id=?1 AND project_id=?2 AND subject_type='work' AND subject_id=?3 AND environment_id='development'",params![id,project,work],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(sql)?;
    if digest(raw.as_bytes()) != hash {
        return Err("HISTORY_INVALID".into());
    }
    let snapshot: Snapshot = serde_json::from_str(&raw).map_err(|_| "HISTORY_INVALID")?;
    let old = snapshot.view;
    if snapshot.summary.entry != entry
        || snapshot.summary.schema != SCHEMA
        || snapshot.summary.project_id != project
        || snapshot.summary.work_id != work
        || snapshot.summary.document_id != old.document_id
        || old.project_id != project
        || old.work_id != work
        || old.revision != entry.revision
        || !old.history.is_empty()
        || serde_json::to_string(&snapshot.summary).map_err(|_| CORRUPT)? != summary
    {
        return Err("HISTORY_INVALID".into());
    }
    store::validate(&old)?;
    if analysis::all(&old)? != old.analysis {
        return Err("HISTORY_INVALID".into());
    }
    Ok(old)
}
