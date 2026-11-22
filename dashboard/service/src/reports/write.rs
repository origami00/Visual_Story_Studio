//! Transactional session creation and immutable report sealing. Receipts live in
//! the same append-only event as the original business result.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};
use sqlx::{Connection, Row, SqliteConnection};

use super::{
    Binding, CoverageIndex, Create, Entry, EntryKind, Finalize, Fragment, ReportError, Section,
    Source, WriteResult,
};
use crate::RoundStore;

const MAX_TASKS: usize = 100;
const MAX_EVIDENCE: usize = 2_000;
const MAX_ENTRIES: usize = 4_000;
const MAX_SOURCES: usize = 8_000;
const MAX_REPORT_BYTES: usize = 1_048_576;
const SECTIONS: [(&str, &str); 7] = [
    ("A", "本轮概览"),
    ("B", "开发成果"),
    ("C", "Git 变更"),
    ("D", "质量验证"),
    ("E", "项目进度"),
    ("F", "风险和问题"),
    ("G", "下一步"),
];

/// Allocate the project-local session number while holding the writer lock.
pub async fn create(
    store: &mut RoundStore,
    b: &Binding,
    key: &str,
    input: &Create,
) -> Result<WriteResult, ReportError> {
    validate_binding(b)?;
    validate_uuid(&input.session_id)?;
    let tasks = task_set(&input.task_uuids)?;
    let goal = public_text(&input.goal, 8_192)?;
    let receipt_key = receipt_key(b, "/api/v1/sessions", key)?;
    let request_hash = digest(&(1, &input.session_id, &tasks, &goal))?;
    let mut tx = store.connection.begin_with("BEGIN IMMEDIATE").await?;
    super::operator(&mut tx, b).await?;
    check_tasks(&mut tx, b, &tasks).await?;
    if let Some(result) = replay(&mut tx, b, &receipt_key, &request_hash, "create").await? {
        // Replay is not a capability: verify the *stored* target and all its tasks.
        super::authorized_session(&mut tx, b, &result.session_id).await?;
        tx.commit().await?;
        return Ok(result);
    }
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM development_sessions WHERE project_id=? AND session_id=?)",
    )
    .bind(&b.project_id)
    .bind(&input.session_id)
    .fetch_one(&mut *tx)
    .await?;
    if exists {
        return Err(ReportError::Conflict);
    }
    let previous: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(session_number),0) FROM development_sessions WHERE project_id=?",
    )
    .bind(&b.project_id)
    .fetch_one(&mut *tx)
    .await?;
    let number = previous.checked_add(1).ok_or(ReportError::Limit)?;
    sqlx::query("INSERT INTO development_sessions(project_id,session_id,session_number,initiator) VALUES(?,?,?,?)")
        .bind(&b.project_id).bind(&input.session_id).bind(number).bind(&b.principal_id)
        .execute(&mut *tx).await?;
    for task in &tasks {
        sqlx::query("INSERT INTO development_session_tasks(project_id,development_session_id,task_uuid) VALUES(?,?,?)")
            .bind(&b.project_id).bind(&input.session_id).bind(task).execute(&mut *tx).await?;
    }
    let result = WriteResult {
        session_id: input.session_id.clone(),
        session_number: number.to_string(),
        session_version: 0,
        report_id: None,
        revision: None,
        content_hash: None,
        replayed: false,
    };
    super::append(
        &mut tx,
        b,
        &input.session_id,
        &receipt_key,
        &json!({
            "component": "round_report_v1", "action": "create", "request_hash": request_hash,
            "receipt_schema": 1, "result": result, "goal": goal, "task_uuids": tasks,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(result)
}

/// Seal a consistent project-local event watermark without changing any task.
pub async fn finalize(
    store: &mut RoundStore,
    b: &Binding,
    session_id: &str,
    key: &str,
    input: &Finalize,
) -> Result<WriteResult, ReportError> {
    validate_binding(b)?;
    validate_uuid(session_id)?;
    let summary = public_text(&input.summary, 16_384)?;
    let requested_evidence = evidence_set(&input.evidence_ids)?;
    let route = format!("/api/v1/sessions/{session_id}/finalize");
    let receipt_key = receipt_key(b, &route, key)?;
    let request_hash = digest(&(
        1,
        session_id,
        input.expected_session_version,
        &summary,
        &requested_evidence,
        input.revise,
    ))?;
    let mut tx = store.connection.begin_with("BEGIN IMMEDIATE").await?;
    super::authorized_session(&mut tx, b, session_id).await?;
    if let Some(result) = replay(&mut tx, b, &receipt_key, &request_hash, "finalize").await? {
        if result.session_id != session_id {
            return Err(ReportError::Database);
        }
        tx.commit().await?;
        return Ok(result);
    }
    let session = sqlx::query("SELECT session_number,session_status FROM development_sessions WHERE project_id=? AND session_id=?")
        .bind(&b.project_id).bind(session_id).fetch_one(&mut *tx).await?;
    let number: i64 = session.try_get("session_number")?;
    let status: String = session.try_get("session_status")?;
    let (version, previous_id) = existing_report(&mut tx, &b.project_id, session_id).await?;
    if version != input.expected_session_version || input.revise != (version > 0) {
        return Err(ReportError::Conflict);
    }
    // V1 has no separate session row_version. A sealed session is `done`; this
    // interpretation applies only to recognized, immutable ROUND reports.
    if (version == 0 && status == "done") || (version > 0 && status != "done") {
        return Err(ReportError::Unsupported);
    }
    let revision = version.checked_add(1).ok_or(ReportError::Limit)?;
    let report_id = match previous_id {
        Some(id) => id,
        None => super::uuid()?,
    };
    // Persist the declaration before selecting the seal watermark. Its event
    // establishes who submitted this exact summary, without proving delivery.
    let declaration_key = format!(
        "report-declaration-v1:{}",
        super::hash_hex(receipt_key.as_bytes())
    );
    super::append(
        &mut tx,
        b,
        session_id,
        &declaration_key,
        &json!({
            "component": "round_report_v1", "action": "declaration", "request_hash": request_hash,
            "summary": summary, "revision": revision,
        }),
    )
    .await?;
    let (declaration_event, sealed_at): (String,String) = sqlx::query_as("SELECT event_id,occurred_at FROM development_events WHERE project_id=? AND source_id=? AND principal_id=? AND idempotency_key=?")
        .bind(&b.project_id).bind(&b.source_id).bind(&b.principal_id).bind(&declaration_key).fetch_one(&mut *tx).await?;
    let cutoff: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(sequence_number),0) FROM development_events WHERE project_id=?",
    )
    .bind(&b.project_id)
    .fetch_one(&mut *tx)
    .await?;
    let local = super::local_facts::collect(&mut tx, &b.project_id, session_id, cutoff).await?;
    let mut context =
        super::context_facts::collect(&mut tx, &b.project_id, session_id, cutoff).await?;
    let declaration_ref = format!("event:{declaration_event}");
    context.line(
        "A",
        EntryKind::Fact,
        format!("第 {revision} 版报告的封存取证时间为 {sealed_at}。"),
        vec![declaration_ref.clone()],
        cutoff,
    );
    if revision == 1 {
        context.line(
            "A",
            EntryKind::Fact,
            format!("本轮首次收尾时间为 {sealed_at}。"),
            vec![declaration_ref.clone()],
            cutoff,
        );
    } else {
        // The first seal and its declaration committed together. A later revision
        // has its own capture time and retains the original session closure time.
        let first: Option<(String,String)> = sqlx::query_as(
            "SELECT event_id,occurred_at FROM development_events WHERE project_id=? AND development_session_id=?
            AND sequence_number<=? AND event_type='project.updated'
            AND json_extract(payload_json,'$.component')='round_report_v1'
            AND json_extract(payload_json,'$.action')='declaration'
            AND json_extract(payload_json,'$.revision')=1 ORDER BY sequence_number LIMIT 1")
            .bind(&b.project_id).bind(session_id).bind(cutoff).fetch_optional(&mut *tx).await?;
        if let Some((id, closed_at)) = first {
            let id = format!("event:{id}");
            context.sources.push(Source {
                id: id.clone(),
                kind: "operator_declaration".into(),
                label: "操作员提交的本轮交付声明".into(),
            });
            context.line(
                "A",
                EntryKind::Fact,
                format!("本轮首次收尾时间为 {closed_at}。"),
                vec![id],
                cutoff,
            );
        } else {
            context.line(
                "A",
                EntryKind::Gap,
                "旧版会话未记录可追溯的首次收尾时间。",
                vec![],
                cutoff,
            );
        }
    }
    let (sections, coverage, evidence) =
        assemble(&declaration_ref, cutoff, &summary, local, context)?;
    if !requested_evidence.is_subset(&evidence) {
        return Err(ReportError::Forbidden);
    }
    // The public index and relational links describe exactly the same evidence.
    // Do not trust an arbitrary caller-supplied ID or a raw evidence table row.
    for id in &evidence {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM evidence WHERE project_id=? AND evidence_id=?)",
        )
        .bind(&b.project_id)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        if !exists {
            return Err(ReportError::Database);
        }
    }
    let cutoff_string = cutoff.to_string();
    let content_hash = super::report_hash(
        &b.project_id,
        session_id,
        &report_id,
        revision,
        &cutoff_string,
        &sections,
        &coverage,
    )?;
    let sections_json = serde_json::to_string(&sections).map_err(|_| ReportError::Database)?;
    let coverage_json = serde_json::to_string(&coverage).map_err(|_| ReportError::Database)?;
    if sections_json.len() + coverage_json.len() > MAX_REPORT_BYTES {
        return Err(ReportError::Limit);
    }
    // FK is deferred, while the no_late_insert trigger requires links first.
    for id in &evidence {
        sqlx::query(
            "INSERT INTO report_sources(project_id,report_id,revision,evidence_id) VALUES(?,?,?,?)",
        )
        .bind(&b.project_id)
        .bind(&report_id)
        .bind(i64::from(revision))
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    let hash_bytes = hex::decode(&content_hash).map_err(|_| ReportError::Database)?;
    sqlx::query("INSERT INTO development_reports(project_id,report_id,development_session_id,revision,cutoff_sequence,sections_json,coverage_json,content_hash) VALUES(?,?,?,?,?,?,?,?)")
        .bind(&b.project_id).bind(&report_id).bind(session_id).bind(i64::from(revision)).bind(cutoff)
        .bind(sections_json).bind(coverage_json).bind(hash_bytes).execute(&mut *tx).await?;
    sqlx::query(
        "UPDATE development_sessions SET session_status='done' WHERE project_id=? AND session_id=?",
    )
    .bind(&b.project_id)
    .bind(session_id)
    .execute(&mut *tx)
    .await?;
    let result = WriteResult {
        session_id: session_id.to_owned(),
        session_number: number.to_string(),
        session_version: revision,
        report_id: Some(report_id),
        revision: Some(revision),
        content_hash: Some(content_hash),
        replayed: false,
    };
    super::append(
        &mut tx,
        b,
        session_id,
        &receipt_key,
        &json!({
            "component": "round_report_v1", "action": "finalize", "request_hash": request_hash,
            "receipt_schema": 1, "result": result, "cutoff_sequence": cutoff_string,
            "explicit_revision": input.revise,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(result)
}

fn validate_uuid(value: &str) -> Result<(), ReportError> {
    if crate::store::is_uuid(value) {
        Ok(())
    } else {
        Err(ReportError::Invalid)
    }
}

fn validate_binding(b: &Binding) -> Result<(), ReportError> {
    if b.project_id.is_empty() || b.project_id.len() > 128 {
        return Err(ReportError::Invalid);
    }
    if b.source_id.is_empty()
        || b.source_id.len() > 256
        || b.principal_id.is_empty()
        || b.principal_id.len() > 256
    {
        return Err(ReportError::Invalid);
    }
    task_set(&b.task_uuids)?;
    Ok(())
}

fn task_set(values: &[String]) -> Result<BTreeSet<String>, ReportError> {
    if values.is_empty() {
        return Err(ReportError::Invalid);
    }
    if values.len() > MAX_TASKS {
        return Err(ReportError::Limit);
    }
    for value in values {
        validate_uuid(value)?;
    }
    Ok(values.iter().cloned().collect())
}

fn opaque(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
}

fn evidence_set(values: &[String]) -> Result<BTreeSet<String>, ReportError> {
    if values.len() > MAX_EVIDENCE {
        return Err(ReportError::Limit);
    }
    if values.iter().any(|value| !opaque(value)) {
        return Err(ReportError::Invalid);
    }
    Ok(values.iter().cloned().collect())
}

/// Public prose is an explicit declaration, with known locator and credential
/// forms rejected before they can enter persistent browser-visible data.
fn public_text(value: &str, max: usize) -> Result<String, ReportError> {
    let text = value.trim();
    if text.is_empty() {
        return Err(ReportError::Invalid);
    }
    if text.len() > max {
        return Err(ReportError::Limit);
    }
    if !super::public_declaration(text, max) {
        return Err(ReportError::Invalid);
    }
    Ok(text.to_owned())
}

fn digest<T: serde::Serialize>(value: &T) -> Result<String, ReportError> {
    Ok(super::hash_hex(
        &serde_json::to_vec(value).map_err(|_| ReportError::Database)?,
    ))
}

fn receipt_key(b: &Binding, route: &str, key: &str) -> Result<String, ReportError> {
    if key.is_empty() || key.len() > 128 || !key.bytes().all(|c| (b'!'..=b'~').contains(&c)) {
        return Err(ReportError::Invalid);
    }
    // JSON tuple boundaries avoid delimiter collisions. Source and project are
    // included despite also participating in the database uniqueness scope.
    Ok(format!(
        "report-write-v1:{}",
        digest(&(
            &b.project_id,
            &b.source_id,
            &b.principal_id,
            "POST",
            route,
            key
        ))?
    ))
}

async fn check_tasks(
    db: &mut SqliteConnection,
    b: &Binding,
    tasks: &BTreeSet<String>,
) -> Result<(), ReportError> {
    let grant: BTreeSet<_> = b.task_uuids.iter().cloned().collect();
    if !tasks.is_subset(&grant) {
        return Err(ReportError::Forbidden);
    }
    for task in tasks {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM development_tasks WHERE project_id=? AND task_uuid=? AND archived_at IS NULL)")
            .bind(&b.project_id).bind(task).fetch_one(&mut *db).await?;
        if !exists {
            return Err(ReportError::Forbidden);
        }
    }
    Ok(())
}

async fn replay(
    db: &mut SqliteConnection,
    b: &Binding,
    key: &str,
    request_hash: &str,
    action: &str,
) -> Result<Option<WriteResult>, ReportError> {
    let row = sqlx::query("SELECT payload_json,development_session_id FROM development_events WHERE project_id=? AND source_id=? AND principal_id=? AND idempotency_key=?")
        .bind(&b.project_id).bind(&b.source_id).bind(&b.principal_id).bind(key).fetch_optional(&mut *db).await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let raw: String = row.try_get("payload_json")?;
    if raw.len() > 65_536 {
        return Err(ReportError::Database);
    }
    let body: Value = serde_json::from_str(&raw).map_err(|_| ReportError::Database)?;
    if body["component"] != "round_report_v1"
        || body["action"] != action
        || body["receipt_schema"] != 1
    {
        return Err(ReportError::Conflict);
    }
    if body["request_hash"] != request_hash {
        return Err(ReportError::Conflict);
    }
    let mut result: WriteResult =
        serde_json::from_value(body["result"].clone()).map_err(|_| ReportError::Database)?;
    let session: String = row.try_get("development_session_id")?;
    if result.session_id != session {
        return Err(ReportError::Database);
    }
    let number: i64 = sqlx::query_scalar(
        "SELECT session_number FROM development_sessions WHERE project_id=? AND session_id=?",
    )
    .bind(&b.project_id)
    .bind(&session)
    .fetch_one(&mut *db)
    .await?;
    if result.session_number != number.to_string() || result.replayed {
        return Err(ReportError::Database);
    }
    if action == "create" {
        if result.session_version != 0
            || result.report_id.is_some()
            || result.revision.is_some()
            || result.content_hash.is_some()
        {
            return Err(ReportError::Database);
        }
    } else {
        let (Some(report), Some(revision), Some(hash)) =
            (&result.report_id, result.revision, &result.content_hash)
        else {
            return Err(ReportError::Database);
        };
        if revision == 0 || result.session_version != revision {
            return Err(ReportError::Database);
        }
        let stored: Option<Vec<u8>> = sqlx::query_scalar("SELECT content_hash FROM development_reports WHERE project_id=? AND development_session_id=? AND report_id=? AND revision=?")
            .bind(&b.project_id).bind(&session).bind(report).bind(i64::from(revision)).fetch_optional(&mut *db).await?;
        if stored.map(hex::encode).as_ref() != Some(hash) {
            return Err(ReportError::Database);
        }
    }
    result.replayed = true;
    Ok(Some(result))
}

/// Recognize existing v1 reports before extending their identity. Legacy bytes
/// stay intact and require a deliberate migration rather than reinterpretation.
async fn existing_report(
    db: &mut SqliteConnection,
    project: &str,
    session: &str,
) -> Result<(u32, Option<String>), ReportError> {
    let counts = sqlx::query("SELECT COUNT(*) AS n,COALESCE(MAX(revision),0) AS version,COUNT(DISTINCT report_id) AS ids FROM development_reports WHERE project_id=? AND development_session_id=?")
        .bind(project).bind(session).fetch_one(&mut *db).await?;
    let count: i64 = counts.try_get("n")?;
    let version: i64 = counts.try_get("version")?;
    let ids: i64 = counts.try_get("ids")?;
    if count == 0 {
        return Ok((0, None));
    }
    if count != version || ids != 1 {
        return Err(ReportError::Unsupported);
    }
    let version = u32::try_from(version).map_err(|_| ReportError::Limit)?;
    let previous = super::history::sealed_in(db, project, session, Some(version)).await?;
    Ok((version, Some(previous.report_id)))
}

fn assemble(
    declaration_source: &str,
    cutoff: i64,
    summary: &str,
    local: Fragment,
    context: Fragment,
) -> Result<(Vec<Section>, CoverageIndex, BTreeSet<String>), ReportError> {
    let mut entries = local.entries;
    entries.extend(context.entries);
    if entries.len() > MAX_ENTRIES {
        return Err(ReportError::Limit);
    }
    let mut all_sources = local.sources;
    all_sources.extend(context.sources);
    if all_sources.len() > MAX_SOURCES {
        return Err(ReportError::Limit);
    }
    let mut all_evidence = local.evidence_ids;
    all_evidence.extend(context.evidence_ids);
    let evidence = evidence_set(&all_evidence)?;
    if !all_sources.iter().any(|s| s.id == declaration_source) {
        all_sources.push(Source {
            id: declaration_source.to_owned(),
            kind: "operator_declaration".into(),
            label: "操作员提交的本轮交付声明".into(),
        });
    }
    let mut sources: BTreeMap<String, Source> = BTreeMap::new();
    for source in all_sources {
        if !valid_source_id(&source.id)
            || !opaque(&source.kind)
            || source.label.is_empty()
            || !super::public_text(&source.label, 4_096)
        {
            return Err(ReportError::Database);
        }
        if let Some(previous) = sources.get(&source.id) {
            if previous.kind != source.kind || previous.label != source.label {
                return Err(ReportError::Database);
            }
        } else {
            sources.insert(source.id.clone(), source);
        }
    }
    let indexed_evidence: BTreeSet<String> = sources
        .keys()
        .filter_map(|id| id.strip_prefix("evidence:").map(str::to_owned))
        .collect();
    if indexed_evidence != evidence {
        return Err(ReportError::Database);
    }
    entries.push((
        "B".into(),
        Entry {
            kind: EntryKind::Declaration,
            text: format!("本轮操作员提交了以下交付摘要（待证据核实）：「{summary}」"),
            source_ids: vec![declaration_source.to_owned()],
            cutoff_sequence: cutoff.to_string(),
        },
    ));
    let mut sections: Vec<Section> = SECTIONS
        .iter()
        .map(|(code, title)| Section {
            code: (*code).into(),
            title: (*title).into(),
            entries: Vec::new(),
        })
        .collect();
    for (code, mut entry) in entries {
        let Some(section) = sections.iter_mut().find(|s| s.code == code) else {
            return Err(ReportError::Database);
        };
        if entry.text.is_empty()
            || entry.text.len() > 16_384
            || entry.source_ids.len() > MAX_SOURCES
        {
            return Err(ReportError::Limit);
        }
        if !super::public_text(&entry.text, 16_384) {
            return Err(ReportError::Database);
        }
        let sequence = entry
            .cutoff_sequence
            .parse::<i64>()
            .map_err(|_| ReportError::Database)?;
        if sequence < 0 || sequence > cutoff || entry.cutoff_sequence != sequence.to_string() {
            return Err(ReportError::Database);
        }
        entry.source_ids.sort();
        entry.source_ids.dedup();
        if entry.source_ids.iter().any(|id| !sources.contains_key(id))
            || (entry.source_ids.is_empty()
                && !matches!(entry.kind, EntryKind::Gap | EntryKind::Suggestion))
        {
            return Err(ReportError::Database);
        }
        section.entries.push(entry);
    }
    let mut gaps = BTreeSet::new();
    for section in &mut sections {
        if section.entries.is_empty() {
            section.entries.push(Entry {
                kind: EntryKind::Gap,
                text: format!("{} 节尚无可归属到本轮的资料。", section.code),
                source_ids: Vec::new(),
                cutoff_sequence: cutoff.to_string(),
            });
        }
        let mut keyed = Vec::with_capacity(section.entries.len());
        for entry in std::mem::take(&mut section.entries) {
            if matches!(entry.kind, EntryKind::Gap) {
                gaps.insert(entry.text.clone());
            }
            let key = serde_json::to_string(&entry).map_err(|_| ReportError::Database)?;
            keyed.push((key, entry));
        }
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        keyed.dedup_by(|a, b| a.0 == b.0);
        section.entries = keyed.into_iter().map(|(_, entry)| entry).collect();
    }
    let coverage = CoverageIndex {
        sources: sources.into_values().collect(),
        gaps: gaps.into_iter().collect(),
    };
    Ok((sections, coverage, evidence))
}

fn valid_source_id(id: &str) -> bool {
    let Some((kind, raw)) = id.split_once(':') else {
        return false;
    };
    matches!(
        kind,
        "evidence" | "event" | "task" | "session" | "agent-session"
    ) && opaque(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT: &str = "10000000-0000-4000-8000-000000000001";
    const SESSION: &str = "30000000-0000-4000-8000-000000000001";
    const TASK: &str = "50000000-0000-4000-8000-000000000001";

    fn binding() -> Binding {
        Binding {
            project_id: PROJECT.into(),
            source_id: "operator".into(),
            principal_id: "principal".into(),
            task_uuids: vec![TASK.into()],
        }
    }

    #[tokio::test]
    async fn sqlite_full_during_seal_rolls_back_and_retries_after_reopen() {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };

        use crate::{
            Environment, EventSourceKind, InitialTaskStatus, NewEventSource, NewProject, NewTask,
            StoreIdentity,
        };

        const STATE: &str = "SELECT
            (SELECT session_status FROM development_sessions),
            (SELECT COUNT(*) FROM development_events),
            (SELECT COUNT(*) FROM development_reports),
            (SELECT COUNT(*) FROM report_sources),
            (SELECT COUNT(*) FROM qa_capacity_probe),
            (SELECT row_version FROM task_projection)";
        type State = (String, i64, i64, i64, i64, i64);

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("synthetic-capacity.sqlite");
        let identity = StoreIdentity {
            app_identity: "vss.dashboard.development".into(),
            environment: Environment::Development,
            instance_id: "a7400000-0000-4000-8000-000000000001".into(),
            data_generation: "a7500000-0000-4000-8000-000000000001".into(),
        };
        let mut store = RoundStore::create(&path, &identity).await.unwrap();
        let grant = binding();
        store
            .register_project(NewProject {
                project_id: PROJECT,
                repository_id: "synthetic-capacity",
                name: "Synthetic capacity test",
            })
            .await
            .unwrap();
        store
            .register_task(NewTask {
                project_id: PROJECT,
                task_uuid: TASK,
                task_id: "DDP-09-CAPACITY",
                title: "Synthetic report capacity",
                initial_status: InitialTaskStatus::Ready,
            })
            .await
            .unwrap();
        store
            .register_event_source(NewEventSource {
                project_id: PROJECT,
                source_id: &grant.source_id,
                principal_id: &grant.principal_id,
                source_kind: EventSourceKind::Operator,
            })
            .await
            .unwrap();
        create(
            &mut store,
            &grant,
            "create",
            &Create {
                session_id: SESSION.into(),
                task_uuids: vec![TASK.into()],
                goal: "Synthetic bounded storage failure".into(),
            },
        )
        .await
        .unwrap();
        sqlx::raw_sql(
            "CREATE TABLE qa_capacity_probe (marker INTEGER PRIMARY KEY, payload BLOB);
             CREATE TRIGGER qa_limit_seal BEFORE INSERT ON development_reports
             BEGIN
                INSERT INTO qa_capacity_probe(marker) VALUES(1);
                INSERT INTO qa_capacity_probe(marker,payload) VALUES(2,zeroblob(4194304));
             END;",
        )
        .execute(&mut store.connection)
        .await
        .unwrap();
        let before: State = sqlx::query_as(STATE)
            .fetch_one(&mut store.connection)
            .await
            .unwrap();
        let pages: i64 = sqlx::query_scalar("PRAGMA main.page_count")
            .fetch_one(&mut store.connection)
            .await
            .unwrap();
        let page_size: i64 = sqlx::query_scalar("PRAGMA main.page_size")
            .fetch_one(&mut store.connection)
            .await
            .unwrap();
        let limit: i64 = sqlx::query_scalar("PRAGMA main.max_page_count=512")
            .fetch_one(&mut store.connection)
            .await
            .unwrap();
        assert_eq!(limit, 512);
        assert!(pages + 8 < limit && limit * page_size < 4_194_304);
        // Establish the SQLite error on this connection without filling the drive.
        let capacity = sqlx::query("INSERT INTO qa_capacity_probe VALUES(2,zeroblob(4194304))")
            .execute(&mut store.connection)
            .await
            .unwrap_err();
        assert_eq!(
            capacity
                .as_database_error()
                .and_then(|error| error.code())
                .as_deref(),
            Some("13")
        );

        let reached_report_insert = Arc::new(AtomicBool::new(false));
        let marker = Arc::clone(&reached_report_insert);
        store
            .connection
            .lock_handle()
            .await
            .unwrap()
            .set_update_hook(move |event| {
                if event.table == "qa_capacity_probe" && event.rowid == 1 {
                    marker.store(true, Ordering::Relaxed);
                }
            });
        let input = Finalize {
            expected_session_version: 0,
            evidence_ids: vec![],
            summary: "Synthetic report to seal after storage recovery".into(),
            revise: false,
        };
        assert!(matches!(
            finalize(&mut store, &grant, SESSION, "seal", &input).await,
            Err(ReportError::Database)
        ));
        assert!(
            reached_report_insert.load(Ordering::Relaxed),
            "failure must reach the report write"
        );
        store.close().await.unwrap();

        let mut recovered = RoundStore::open(&path, &identity).await.unwrap();
        let after_failure: State = sqlx::query_as(STATE)
            .fetch_one(&mut recovered.connection)
            .await
            .unwrap();
        assert_eq!(after_failure, before, "failed seal leaked durable state");
        sqlx::query("DROP TRIGGER qa_limit_seal")
            .execute(&mut recovered.connection)
            .await
            .unwrap();
        let sealed = finalize(&mut recovered, &grant, SESSION, "seal", &input)
            .await
            .unwrap();
        assert!(!sealed.replayed);
        assert_eq!(sealed.revision, Some(1));
        let after_seal: State = sqlx::query_as(STATE)
            .fetch_one(&mut recovered.connection)
            .await
            .unwrap();
        assert_eq!(after_seal.0, "done");
        assert_eq!(after_seal.1, before.1 + 2);
        assert_eq!(after_seal.2, 1);
        assert_eq!(after_seal.4, before.4);
        assert_eq!(after_seal.5, before.5);
        let replay = finalize(&mut recovered, &grant, SESSION, "seal", &input)
            .await
            .unwrap();
        assert!(replay.replayed);
        assert_eq!(replay.content_hash, sealed.content_hash);
        assert_eq!(
            sqlx::query_as::<_, State>(STATE)
                .fetch_one(&mut recovered.connection)
                .await
                .unwrap(),
            after_seal
        );
        recovered.close().await.unwrap();
    }

    fn fragment(reverse: bool) -> Fragment {
        let mut entries = vec![
            (
                "C".into(),
                Entry {
                    kind: EntryKind::Fact,
                    text: "Observed source version abc.".into(),
                    source_ids: vec!["evidence:first".into(), "event:one".into()],
                    cutoff_sequence: "7".into(),
                },
            ),
            (
                "D".into(),
                Entry {
                    kind: EntryKind::Gap,
                    text: "Tests unavailable.".into(),
                    source_ids: vec!["event:one".into()],
                    cutoff_sequence: "7".into(),
                },
            ),
        ];
        let mut sources = vec![
            Source {
                id: "event:one".into(),
                kind: "event".into(),
                label: "Observation".into(),
            },
            Source {
                id: "evidence:first".into(),
                kind: "evidence".into(),
                label: "Evidence".into(),
            },
        ];
        if reverse {
            entries.reverse();
            entries[0].1.source_ids.reverse();
            entries[1].1.source_ids.reverse();
            sources.reverse();
        }
        Fragment {
            entries,
            sources,
            evidence_ids: vec!["first".into()],
        }
    }

    #[test]
    fn assembly_is_deterministic_complete_and_classified() {
        let (sections, coverage, evidence) = assemble(
            "event:declaration",
            9,
            "Submitted result.",
            fragment(false),
            Fragment::default(),
        )
        .unwrap();
        let (other_sections, other_coverage, other_evidence) = assemble(
            "event:declaration",
            9,
            "Submitted result.",
            Fragment::default(),
            fragment(true),
        )
        .unwrap();
        assert_eq!(
            serde_json::to_vec(&sections).unwrap(),
            serde_json::to_vec(&other_sections).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&coverage).unwrap(),
            serde_json::to_vec(&other_coverage).unwrap()
        );
        assert_eq!(evidence, other_evidence);
        assert_eq!(
            sections.iter().map(|s| s.code.as_str()).collect::<Vec<_>>(),
            vec!["A", "B", "C", "D", "E", "F", "G"]
        );
        assert!(matches!(
            sections[1].entries[0].kind,
            EntryKind::Declaration
        ));
        assert!(sections[1].entries[0].text.contains("待证据核实"));
        assert!(coverage.gaps.iter().any(|g| g == "Tests unavailable."));
        for section in sections {
            for entry in section.entries {
                for id in entry.source_ids {
                    assert!(coverage.sources.iter().any(|s| s.id == id));
                }
            }
        }
    }

    #[test]
    fn assembly_rejects_missing_colliding_and_unindexed_evidence() {
        let mut missing = fragment(false);
        missing.sources.remove(0);
        assert!(matches!(
            assemble(
                "event:declaration",
                9,
                "Summary",
                missing,
                Fragment::default()
            ),
            Err(ReportError::Database)
        ));
        let mut collision = fragment(false);
        collision.sources.push(Source {
            id: "event:one".into(),
            kind: "event".into(),
            label: "Contradiction".into(),
        });
        assert!(matches!(
            assemble(
                "event:declaration",
                9,
                "Summary",
                collision,
                Fragment::default()
            ),
            Err(ReportError::Database)
        ));
        let mut mismatch = fragment(false);
        mismatch.evidence_ids.clear();
        assert!(matches!(
            assemble(
                "event:declaration",
                9,
                "Summary",
                mismatch,
                Fragment::default()
            ),
            Err(ReportError::Database)
        ));
        let mut future = fragment(false);
        future.entries[0].1.cutoff_sequence = "10".into();
        assert!(matches!(
            assemble(
                "event:declaration",
                9,
                "Summary",
                future,
                Fragment::default()
            ),
            Err(ReportError::Database)
        ));
    }

    #[test]
    fn bounded_inputs_and_receipt_scopes() {
        let b = binding();
        assert!(matches!(
            public_text("C:\\Users\\private\\file", 8192),
            Err(ReportError::Invalid)
        ));
        assert!(matches!(
            public_text("Bearer credential", 8192),
            Err(ReportError::Invalid)
        ));
        assert!(matches!(
            public_text(&"x".repeat(8193), 8192),
            Err(ReportError::Limit)
        ));
        assert!(receipt_key(&b, "/api/v1/sessions", "with spaces").is_err());
        let a = receipt_key(&b, "/api/v1/sessions", "stable").unwrap();
        let mut c = binding();
        c.principal_id = "other".into();
        assert_ne!(a, receipt_key(&c, "/api/v1/sessions", "stable").unwrap());
        c = binding();
        c.source_id = "other".into();
        assert_ne!(a, receipt_key(&c, "/api/v1/sessions", "stable").unwrap());
        assert_ne!(
            a,
            receipt_key(&b, "/api/v1/sessions/one/finalize", "stable").unwrap()
        );
        assert_eq!(
            task_set(&[TASK.into(), TASK.into()]).unwrap(),
            task_set(&[TASK.into()]).unwrap()
        );
    }

    async fn fixture() -> RoundStore {
        let mut connection = SqliteConnection::connect("sqlite::memory:").await.unwrap();
        sqlx::query("PRAGMA foreign_keys=ON")
            .execute(&mut connection)
            .await
            .unwrap();
        sqlx::raw_sql(include_str!("../../migrations/0001_round.sql"))
            .execute(&mut connection)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO projects(project_id,repository_id,name) VALUES(?,'synthetic','Synthetic')",
        )
        .bind(PROJECT)
        .execute(&mut connection)
        .await
        .unwrap();
        sqlx::query("INSERT INTO event_sources(project_id,source_id,principal_id,source_kind) VALUES(?,'operator','principal','operator')").bind(PROJECT).execute(&mut connection).await.unwrap();
        sqlx::query("INSERT INTO development_tasks(project_id,task_uuid,task_id,title,initial_status) VALUES(?,?,'SYN-1','Synthetic task','ready')").bind(PROJECT).bind(TASK).execute(&mut connection).await.unwrap();
        RoundStore { connection }
    }

    #[tokio::test]
    async fn create_semantic_replay_rechecks_scope_and_rolls_back_failures() {
        let mut store = fixture().await;
        let b = binding();
        let input = Create {
            session_id: SESSION.into(),
            task_uuids: vec![TASK.into()],
            goal: "Synthetic goal".into(),
        };
        let first = create(&mut store, &b, "create", &input).await.unwrap();
        assert_eq!(first.session_number, "1");
        let duplicate = Create {
            task_uuids: vec![TASK.into(), TASK.into()],
            ..input
        };
        let again = create(&mut store, &b, "create", &duplicate).await.unwrap();
        assert!(again.replayed);
        let changed = Create {
            goal: "Changed goal".into(),
            ..duplicate
        };
        assert!(matches!(
            create(&mut store, &b, "create", &changed).await,
            Err(ReportError::Conflict)
        ));
        sqlx::query("UPDATE event_sources SET enabled=0")
            .execute(&mut store.connection)
            .await
            .unwrap();
        assert!(matches!(
            create(&mut store, &b, "create", &changed).await,
            Err(ReportError::Forbidden)
        ));
        let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM development_sessions")
            .fetch_one(&mut store.connection)
            .await
            .unwrap();
        let events: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM development_events")
            .fetch_one(&mut store.connection)
            .await
            .unwrap();
        assert_eq!((sessions, events), (1, 1));
    }

    #[tokio::test]
    async fn failed_create_event_rolls_back_session_and_number_allocation() {
        let mut store = fixture().await;
        sqlx::raw_sql("CREATE TRIGGER synthetic_failure BEFORE INSERT ON development_events BEGIN SELECT RAISE(ABORT,'synthetic'); END;").execute(&mut store.connection).await.unwrap();
        let input = Create {
            session_id: SESSION.into(),
            task_uuids: vec![TASK.into()],
            goal: "Synthetic goal".into(),
        };
        assert!(
            create(&mut store, &binding(), "create", &input)
                .await
                .is_err()
        );
        let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM development_sessions")
            .fetch_one(&mut store.connection)
            .await
            .unwrap();
        assert_eq!(sessions, 0);
        sqlx::raw_sql("DROP TRIGGER synthetic_failure")
            .execute(&mut store.connection)
            .await
            .unwrap();
        assert_eq!(
            create(&mut store, &binding(), "create", &input)
                .await
                .unwrap()
                .session_number,
            "1"
        );
    }
}
