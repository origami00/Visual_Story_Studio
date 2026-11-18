//! Transaction-scoped context. External packages remain declarations; CI never
//! supplies human review, architecture decisions, or owner authorization.
use super::{EntryKind, Fragment, ReportError, Source};
use crate::collectors::github::{CiState, GitHubView};
use serde_json::Value;
use sqlx::{Row, SqliteConnection};

const LIMIT: i64 = 256;
const PAYLOAD_LIMIT: i64 = 262_144;

fn reference(kind: &str, id: &str) -> Result<String, ReportError> {
    let checked = if kind == "evidence" {
        id.strip_suffix(":log").unwrap_or(id)
    } else {
        id
    };
    if id.is_empty()
        || id.len() > 128
        || !checked
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return Err(ReportError::Invalid);
    }
    Ok(format!("{kind}:{id}"))
}

// Goals and labels are caller-supplied data, not browser-safe identifiers. Do
// not publish path-like, credential-like, or markup-bearing tokens from them.
fn public_text(text: &str) -> String {
    if !super::public_text(text, 8192) {
        return "[redacted: public text validation failed]".into();
    }
    let mut out = Vec::new();
    for token in text.split_whitespace() {
        let lower = token.to_ascii_lowercase();
        if token.contains(['\\', '<', '>', '`'])
            || lower.contains("token")
            || lower.contains("password")
            || lower.contains("secret")
            || lower.contains("principal")
            || lower.starts_with("sk-")
            || lower.starts_with("ghp_")
            || lower.starts_with("github_pat_")
            || token.chars().any(char::is_control)
        {
            out.push("[redacted]");
        } else {
            out.push(token);
        }
    }
    out.join(" ")
}

fn source(f: &mut Fragment, id: String, kind: &str, label: &str) -> String {
    if !f.sources.iter().any(|s| s.id == id) {
        f.sources.push(Source {
            id: id.clone(),
            kind: kind.into(),
            label: label.into(),
        });
    }
    id
}

fn gap(f: &mut Fragment, section: &str, text: &str, cutoff: i64) {
    f.line(section, EntryKind::Gap, text, vec![], cutoff);
}

pub(super) async fn collect(
    db: &mut SqliteConnection,
    project: &str,
    session: &str,
    cutoff: i64,
) -> Result<Fragment, ReportError> {
    if cutoff < 0 {
        return Err(ReportError::Invalid);
    }
    let mut f = Fragment::default();
    let row = sqlx::query(
        "SELECT s.session_number,s.session_status,s.started_at,p.name,
         EXISTS(SELECT 1 FROM event_sources es WHERE es.project_id=s.project_id AND es.principal_id=s.initiator AND es.source_kind='operator' AND es.enabled=1) AS operator_initiator
         FROM development_sessions s JOIN projects p ON p.project_id=s.project_id
         WHERE s.project_id=? AND s.session_id=? AND p.archived_at IS NULL",
    )
    .bind(project)
    .bind(session)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(ReportError::NotFound)?;
    let sr = source(
        &mut f,
        reference("session", session)?,
        "session",
        "Development session",
    );
    f.line("A", EntryKind::Fact, format!(
        "Project {}; session number {}; session state {}; started {}; initiator: {} (private identity withheld). Session state is separate from task acceptance.",
        public_text(row.try_get::<&str,_>("name")?), row.try_get::<i64,_>("session_number")?,
        row.try_get::<&str,_>("session_status")?, public_text(row.try_get::<&str,_>("started_at")?),
        if row.try_get::<bool,_>("operator_initiator")? {"registered operator"} else {"unverified stored initiator"}
    ), vec![sr.clone()], cutoff);

    let goals: Vec<(String,Option<String>)> = sqlx::query_as(
        "SELECT e.event_id,CASE WHEN length(e.payload_json)<=? THEN json_extract(e.payload_json,'$.goal') END FROM development_events e
         JOIN event_sources s ON s.project_id=e.project_id AND s.source_id=e.source_id AND s.principal_id=e.principal_id
         JOIN development_sessions ds ON ds.project_id=e.project_id AND ds.session_id=e.development_session_id AND ds.initiator=e.principal_id
         WHERE e.project_id=? AND e.development_session_id=? AND e.sequence_number<=?
         AND e.schema_version=1 AND e.event_type='project.updated' AND s.source_kind='operator' AND s.enabled=1
         AND json_extract(e.payload_json,'$.component')='round_report_v1'
         AND json_extract(e.payload_json,'$.action') IN ('create','created')
         AND json_type(e.payload_json,'$.goal')='text'
         ORDER BY e.sequence_number LIMIT 2",
    ).bind(PAYLOAD_LIMIT).bind(project).bind(session).bind(cutoff).fetch_all(&mut *db).await?;
    match goals.as_slice() {
        [(id, goal)] => {
            let goal = goal.as_deref().ok_or(ReportError::Limit)?;
            let er = source(
                &mut f,
                reference("event", id)?,
                "event",
                "Operator session creation",
            );
            f.line(
                "A",
                EntryKind::Declaration,
                format!("Operator-declared goal: {}", public_text(goal)),
                vec![er],
                cutoff,
            );
        }
        [] => gap(
            &mut f,
            "A",
            "No eligible operator-declared goal was captured for this session at the cutoff.",
            cutoff,
        ),
        _ => return Err(ReportError::Conflict),
    }
    let tasks = sqlx::query(
        "SELECT t.task_uuid,t.task_id,p.status,p.row_version,p.last_event_sequence
         FROM development_session_tasks st JOIN development_tasks t ON t.project_id=st.project_id AND t.task_uuid=st.task_uuid
         JOIN task_projection p ON p.project_id=t.project_id AND p.task_uuid=t.task_uuid
         WHERE st.project_id=? AND st.development_session_id=? ORDER BY t.task_uuid LIMIT ?",
    ).bind(project).bind(session).bind(LIMIT+1).fetch_all(&mut *db).await?;
    if tasks.len() > LIMIT as usize {
        return Err(ReportError::Limit);
    }
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    for t in &tasks {
        let id: &str = t.try_get("task_uuid")?;
        let tr = source(
            &mut f,
            reference("task", id)?,
            "task",
            "Assigned session task",
        );
        let last: Option<i64> = t.try_get("last_event_sequence")?;
        if last.is_some_and(|n| n > cutoff) {
            f.line("E", EntryKind::Gap, format!("Task {} has a newer projection than this cutoff; its state/version are unavailable here.", public_text(t.try_get("task_id")?)), vec![tr], cutoff);
            continue;
        }
        let status: String = t.try_get("status")?;
        if !matches!(
            status.as_str(),
            "proposed"
                | "ready"
                | "in_progress"
                | "blocked"
                | "review"
                | "validation"
                | "accepted"
                | "done"
                | "deferred"
        ) {
            return Err(ReportError::Invalid);
        }
        *counts.entry(status.clone()).or_default() += 1;
        f.line(
            "A",
            EntryKind::Fact,
            format!(
                "Assigned task {}: state {}, version {}.",
                public_text(t.try_get("task_id")?),
                status,
                t.try_get::<i64, _>("row_version")?
            ),
            vec![tr],
            cutoff,
        );
    }
    f.line("E", EntryKind::Fact, format!("Session scope contains {} assigned tasks; visible state counts: {}. These counts describe the assigned scope and are not a project completion percentage.", tasks.len(), counts.iter().map(|(k,v)| format!("{k}={v}")).collect::<Vec<_>>().join(", ")), vec![sr.clone()], cutoff);
    gap(
        &mut f,
        "E",
        "Project-wide phase, completion percentage, and overall delivery acceptance were not collected by this session report.",
        cutoff,
    );
    agents(db, project, session, cutoff, &mut f).await?;
    github(db, project, session, cutoff, &mut f).await?;
    bridge(db, project, session, cutoff, &mut f).await?;
    quality(db, project, session, cutoff, &mut f).await?;
    gap(
        &mut f,
        "F",
        "Risk coverage is incomplete. Missing observations and empty imported risk lists do not establish that this session or project is risk-free.",
        cutoff,
    );
    f.line("G", EntryKind::Suggestion, "Resolve the recorded evidence gaps and review scoped changes, tests, architecture decisions, and owner authorization before advancing task acceptance. This suggestion is not a task assignment or approval.", vec![], cutoff);
    if f.entries.len() > 4096 {
        return Err(ReportError::Limit);
    }
    Ok(f)
}

async fn agents(
    db: &mut SqliteConnection,
    project: &str,
    session: &str,
    cutoff: i64,
    f: &mut Fragment,
) -> Result<(), ReportError> {
    let rows = sqlx::query(
        "SELECT a.agent_session_id,g.agent_id,e.event_id,e.event_type,e.task_uuid
         FROM agent_sessions a JOIN agents g ON g.agent_uuid=a.agent_uuid
         JOIN development_events e ON e.project_id=a.project_id AND e.development_session_id=a.development_session_id AND e.agent_session_id=a.agent_session_id AND e.agent_uuid=a.agent_uuid AND e.principal_id=a.principal_id
         JOIN event_sources s ON s.project_id=e.project_id AND s.source_id=e.source_id AND s.principal_id=e.principal_id
         WHERE a.project_id=? AND a.development_session_id=? AND e.sequence_number<=? AND s.enabled=1
         AND e.schema_version=1 AND e.event_type IN ('agent.started','agent.task_started') ORDER BY e.sequence_number LIMIT ?",
    ).bind(project).bind(session).bind(cutoff).bind(LIMIT+1).fetch_all(&mut *db).await?;
    if rows.len() > LIMIT as usize {
        return Err(ReportError::Limit);
    }
    for row in &rows {
        let ar = source(
            f,
            reference("agent-session", row.try_get("agent_session_id")?)?,
            "agent_session",
            "Recorded AgentSession",
        );
        let er = source(
            f,
            reference("event", row.try_get("event_id")?)?,
            "event",
            "Agent lifecycle observation",
        );
        let task: Option<&str> = row.try_get("task_uuid")?;
        let mut refs = vec![ar, er];
        if let Some(t) = task {
            refs.push(source(
                f,
                reference("task", t)?,
                "task",
                "Assigned session task",
            ));
        }
        f.line("A",EntryKind::Fact,format!("Role {} has an actual AgentSession observation: {}{}. This records an execution observation only; current running and connection states are unknown.",public_text(row.try_get("agent_id")?),row.try_get::<&str,_>("event_type")?, if task.is_some(){" for an assigned task"}else{""}),refs,cutoff);
    }
    if rows.is_empty() {
        gap(
            f,
            "A",
            "No eligible actual AgentSession start observation exists for this session; task assignment does not establish an AgentSession.",
            cutoff,
        );
    }
    gap(
        f,
        "E",
        "No supported heartbeat/current connection observation was collected. Agent activity, running state and disconnection cannot be inferred from task state or role assignment.",
        cutoff,
    );
    Ok(())
}

async fn github(
    db: &mut SqliteConnection,
    project: &str,
    session: &str,
    cutoff: i64,
    f: &mut Fragment,
) -> Result<(), ReportError> {
    // project_views has no cutoff parameter and intentionally selects all sessions.
    // Select the same approved GitHubView wire type from immutable scoped history
    // here so a late observation/other session can never replace this report's fact.
    let rows=sqlx::query(
        "WITH ranked AS (SELECT e.event_id,e.task_uuid,e.payload_json,e.source_id,e.principal_id,s.enabled,p.repository_id,
         row_number() OVER (PARTITION BY e.task_uuid,json_extract(e.payload_json,'$.view.pull_number') ORDER BY e.sequence_number DESC) AS rank
         FROM development_events e JOIN event_sources s ON s.project_id=e.project_id AND s.source_id=e.source_id AND s.principal_id=e.principal_id
         JOIN projects p ON p.project_id=e.project_id JOIN development_session_tasks st ON st.project_id=e.project_id AND st.development_session_id=e.development_session_id AND st.task_uuid=e.task_uuid
         JOIN development_tasks t ON t.project_id=st.project_id AND t.task_uuid=st.task_uuid
         WHERE e.project_id=? AND e.development_session_id=? AND e.sequence_number<=? AND e.schema_version=1 AND e.event_type='project.updated'
         AND s.source_kind='operator' AND t.archived_at IS NULL AND json_extract(e.payload_json,'$.component')='github_collector_round_v1')
         SELECT event_id,task_uuid,CASE WHEN length(payload_json)<=? THEN payload_json END AS payload_json,source_id,principal_id,enabled,repository_id FROM ranked WHERE rank=1 ORDER BY task_uuid,event_id LIMIT ?",
    ).bind(project).bind(session).bind(cutoff).bind(PAYLOAD_LIMIT).bind(LIMIT+1).fetch_all(&mut *db).await?;
    if rows.len() > LIMIT as usize {
        return Err(ReportError::Limit);
    }
    let at: i64 = sqlx::query_scalar("SELECT unixepoch('now')")
        .fetch_one(&mut *db)
        .await?;
    let heads = super::local_facts::git_heads(db, project, session, cutoff).await?;
    for row in &rows {
        let payload: Option<String> = row.try_get("payload_json")?;
        let p: Value = serde_json::from_str(&payload.ok_or(ReportError::Limit)?)
            .map_err(|_| ReportError::Invalid)?;
        let v: GitHubView =
            serde_json::from_value(p.get("view").cloned().ok_or(ReportError::Invalid)?)
                .map_err(|_| ReportError::Invalid)?;
        let task: &str = row.try_get("task_uuid")?;
        if v.task_uuid != task
            || v.development_session_id != session
            || p.get("source_id").and_then(Value::as_str) != Some(row.try_get("source_id")?)
            || p.get("principal_id").and_then(Value::as_str) != Some(row.try_get("principal_id")?)
            || p.get("registered_repository_id").and_then(Value::as_str)
                != Some(row.try_get("repository_id")?)
            || v.checks.len() > 256
        {
            return Err(ReportError::Invalid);
        }
        let er = source(
            f,
            reference("event", row.try_get("event_id")?)?,
            "github_observation",
            "Registered GitHub observation",
        );
        let tr = source(f, reference("task", task)?, "task", "Assigned session task");
        let refs = vec![er, tr];
        let fresh = row.try_get::<bool, _>("enabled")?
            && v.sync_status == "fresh"
            && v.fresh_until.is_some_and(|n| n > at)
            && v.issue.is_none()
            && v.pr
                .as_ref()
                .is_some_and(|pr| v.last_success_head.as_ref() == Some(&pr.head_sha));
        let ci = if fresh {
            match v.ci {
                CiState::Success => "success",
                CiState::Failure => "failure",
                CiState::Pending => "pending",
                CiState::Unknown => "unknown",
            }
        } else {
            "unknown"
        };
        let head =
            v.pr.as_ref()
                .map(|p| p.head_sha.as_str())
                .unwrap_or("unknown");
        if head != "unknown"
            && !([40, 64].contains(&head.len()) && head.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(ReportError::Invalid);
        }
        let issue = v
            .issue
            .map(|i| format!("{i}"))
            .unwrap_or_else(|| "none recorded".into());
        f.line("C",EntryKind::Fact,format!("Registered GitHub PR #{} for this session/task: observed head {}; PR state {}; freshness {}; last attempt {:?}; last success {:?}; issue {}.",v.pull_number,head,v.pr.as_ref().map(|p|public_text(&p.state)).unwrap_or_else(||"unknown".into()),if fresh{"current"}else{"stale or unavailable"},v.last_attempt_at,v.last_success_at,issue),refs.clone(),cutoff);
        f.line("D",EntryKind::Fact,format!("PR #{} required-check CI for head {}: {}. Freshness is evaluated when sealing; stale success is unavailable. Required-check observations do not establish independent QA, an approved ADR, owner approval, or merge eligibility.",v.pull_number,head,ci),refs.clone(),cutoff);
        if !fresh || ci == "unknown" {
            f.line("F",EntryKind::Gap,format!("PR #{} has no current conclusive required-check CI observation for this session.",v.pull_number),refs.clone(),cutoff);
        }
        let local: Vec<_> = heads.iter().filter(|h| h.task_uuid == task).collect();
        if local.is_empty() || head == "unknown" {
            f.line(
                "F",
                EntryKind::Gap,
                "A local/remote head comparison is unavailable for this task at the cutoff.",
                refs.clone(),
                cutoff,
            );
        }
        for h in local {
            let mut compare = refs.clone();
            compare.push(source(
                f,
                reference("event", &h.event_id)?,
                "event",
                "DDP-05 local Git observation event",
            ));
            f.line("F",if h.head_sha==head {EntryKind::Fact}else{EntryKind::Gap},format!("Task-scoped local observed head {} and PR #{} observed head {}: {}. Separate worktrees remain separate observations.",h.head_sha,v.pull_number,head,if h.head_sha==head{"same SHA"}else{"mismatch; remote CI cannot validate this local head"}),compare,cutoff);
        }
    }
    if rows.is_empty() {
        gap(
            f,
            "C",
            "No registered same-session GitHub PR observation is available at the cutoff.",
            cutoff,
        );
        gap(
            f,
            "D",
            "Required remote CI is unknown; no eligible same-session GitHub observation was collected.",
            cutoff,
        );
    }
    Ok(())
}

async fn bridge(
    db: &mut SqliteConnection,
    project: &str,
    session: &str,
    cutoff: i64,
    f: &mut Fragment,
) -> Result<(), ReportError> {
    let rows=sqlx::query(
        "SELECT e.event_id,CASE WHEN length(e.payload_json)<=? THEN e.payload_json END AS payload_json,v.evidence_id,lower(hex(v.content_hash)) AS package_hash
         FROM development_events e JOIN event_sources s ON s.project_id=e.project_id AND s.source_id=e.source_id AND s.principal_id=e.principal_id
         JOIN evidence v ON v.project_id=e.project_id AND v.evidence_id=json_extract(e.payload_json,'$.evidence_id') AND v.source_id=e.source_id AND v.principal_id=e.principal_id
         JOIN development_session_tasks st ON st.project_id=e.project_id AND st.development_session_id=e.development_session_id AND st.task_uuid=json_extract(e.payload_json,'$.task_uuid')
         WHERE e.project_id=? AND e.development_session_id=? AND e.sequence_number<=? AND e.schema_version=1 AND e.event_type='project.updated'
         AND s.source_kind='operator' AND s.enabled=1 AND v.kind='bridge_v01' AND v.trust_level='external_declaration'
         AND json_extract(e.payload_json,'$.component')='round_report_v1' AND json_extract(e.payload_json,'$.action')='bridge_import'
         ORDER BY e.sequence_number LIMIT ?",
    ).bind(PAYLOAD_LIMIT).bind(project).bind(session).bind(cutoff).bind(LIMIT+1).fetch_all(&mut *db).await?;
    if rows.len() > LIMIT as usize {
        return Err(ReportError::Limit);
    }
    for row in rows {
        if f.entries.len() > 4096 {
            return Err(ReportError::Limit);
        }
        let text: Option<String> = row.try_get("payload_json")?;
        let p: Value = serde_json::from_str(&text.ok_or(ReportError::Limit)?)
            .map_err(|_| ReportError::Invalid)?;
        let hash: &str = row.try_get("package_hash")?;
        if p["schema"] != "vss.development-session.bridge"
            || p["schema_version"] != "0.1"
            || p["mapping_version"] != 1
            || p["package_hash"] != hash
            || p["request_hash"] != hash
            || p["snapshot_atomic"] != false
        {
            return Err(ReportError::Invalid);
        }
        let detached = p["detached"].as_bool().ok_or(ReportError::Invalid)?;
        let clean = p["clean"].as_bool().ok_or(ReportError::Invalid)?;
        let changes = p["change_count"].as_u64().ok_or(ReportError::Invalid)?;
        let queries = p["git_command_count"]
            .as_u64()
            .ok_or(ReportError::Invalid)?;
        if changes > 4096 || queries > 256 {
            return Err(ReportError::Limit);
        }
        let id: String = row.try_get("evidence_id")?;
        let er = source(
            f,
            reference("event", row.try_get("event_id")?)?,
            "event",
            "External bridge import",
        );
        let ev = source(
            f,
            reference("evidence", &id)?,
            "bridge_v01",
            "INT-002 v0.1 external declaration",
        );
        let refs = vec![er, ev];
        f.evidence_ids.push(id);
        f.line("A",EntryKind::Declaration,format!("Imported INT-002 v0.1 declaration (mapping 1, package SHA-256 {}), declared task {}, role {}. It does not create an AgentSession or heartbeat.",hash,public_text(p["task_id"].as_str().unwrap_or("unknown")),public_text(p["role_id"].as_str().unwrap_or("unknown"))),refs.clone(),cutoff);
        f.line("A",EntryKind::Declaration,format!("Imported package capture interval: {} through {} (externally declared timestamps).",public_text(p["capture_started_at"].as_str().unwrap_or("unknown")),public_text(p["capture_ended_at"].as_str().unwrap_or("unknown"))),refs.clone(),cutoff);
        if let Some(summary) = p["summary"].as_str() {
            f.line(
                "B",
                EntryKind::Declaration,
                format!(
                    "Imported operator-declared summary: {}",
                    public_text(summary)
                ),
                refs.clone(),
                cutoff,
            );
        }
        let head = p["head"].as_str().unwrap_or("unknown");
        if head != "unknown"
            && !([40, 64].contains(&head.len()) && head.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(ReportError::Invalid);
        }
        f.line("C",EntryKind::Declaration,format!("Imported Git declaration: head {}; branch {}; detached {}; clean {}; snapshot_atomic=false; declared changed paths {}. Historical package values are not replaced by current local HEAD.",head,public_text(p["branch"].as_str().unwrap_or("unknown")),detached,clean,changes),refs.clone(),cutoff);
        for field in ["changes", "staged_paths", "unstaged_paths"] {
            let items = p[field].as_array().ok_or(ReportError::Invalid)?;
            if items.len() > 4096 {
                return Err(ReportError::Limit);
            }
            for item in items {
                let path = if field == "changes" {
                    item["path"].as_str()
                } else {
                    item.as_str()
                }
                .ok_or(ReportError::Invalid)?;
                f.line(
                    "C",
                    EntryKind::Declaration,
                    format!(
                        "Imported {field} path: {} (external declaration).",
                        public_text(path)
                    ),
                    refs.clone(),
                    cutoff,
                );
            }
        }
        f.line("D",EntryKind::Declaration,format!("Imported package declares {} Git-query commands. They are Git query evidence, not test/build execution or a QA review. No commands were executed by import.",queries),refs.clone(),cutoff);
        if let Some(items) = p["git_queries"].as_array() {
            if items.len() > 256 {
                return Err(ReportError::Limit);
            }
            for item in items {
                let operation = item["operation"].as_str().ok_or(ReportError::Invalid)?;
                let exit = item["exit_code"].as_i64().ok_or(ReportError::Invalid)?;
                f.line("D",EntryKind::Declaration,format!("Imported Git query {}: declared interval {} through {}; declared exit code {}.",public_text(operation),public_text(item["started_at"].as_str().unwrap_or("unknown")),public_text(item["ended_at"].as_str().unwrap_or("unknown")),exit),refs.clone(),cutoff);
            }
        }
        for (section, text) in [
            (
                "E",
                "Imported progress and heartbeat coverage is unknown; no percentage or task transition is inferred.",
            ),
            (
                "F",
                "Imported risk coverage is unassessed; an empty risk collection does not establish absence of risk.",
            ),
            (
                "G",
                "Imported next-action coverage is uncollected; no action assignment is inferred.",
            ),
        ] {
            f.line(section, EntryKind::Declaration, text, refs.clone(), cutoff);
        }
        if let Some(coverage) = p["coverage"].as_array() {
            if coverage.len() > 64 {
                return Err(ReportError::Limit);
            }
            for item in coverage {
                if let Some(text) = item.as_str() {
                    f.line(
                        "F",
                        EntryKind::Declaration,
                        format!("Imported coverage: {}", public_text(text)),
                        refs.clone(),
                        cutoff,
                    );
                }
            }
        }
    }
    Ok(())
}

async fn quality(
    db: &mut SqliteConnection,
    project: &str,
    session: &str,
    cutoff: i64,
    f: &mut Fragment,
) -> Result<(), ReportError> {
    // Quality rows alone have no session FK. Only include them when the exact
    // evidence/source identity also has an immutable event in this session.
    let rows=sqlx::query(
        "SELECT DISTINCT q.check_kind,q.source_sha,q.conclusion,v.evidence_id,v.kind,e.event_id
         FROM quality_checks q JOIN evidence v ON v.project_id=q.project_id AND v.evidence_id=q.evidence_id
         JOIN development_events e ON e.project_id=q.project_id AND e.task_uuid=q.task_uuid AND (e.event_id=v.evidence_id OR json_extract(e.payload_json,'$.evidence_id')=v.evidence_id) AND e.source_id=v.source_id AND e.principal_id=v.principal_id
         JOIN event_sources s ON s.project_id=e.project_id AND s.source_id=e.source_id AND s.principal_id=e.principal_id
         WHERE q.project_id=? AND e.development_session_id=? AND e.sequence_number<=? AND e.schema_version=1 AND s.enabled=1
         AND json_extract(e.payload_json,'$.quality_check_id')=q.quality_check_id
         AND json_extract(e.payload_json,'$.check_kind')=q.check_kind
         AND json_extract(e.payload_json,'$.source_sha')=q.source_sha
         AND json_extract(e.payload_json,'$.conclusion')=q.conclusion
         ORDER BY v.evidence_id,e.event_id LIMIT ?",
    ).bind(project).bind(session).bind(cutoff).bind(LIMIT+1).fetch_all(&mut *db).await?;
    if rows.len() > LIMIT as usize {
        return Err(ReportError::Limit);
    }
    for row in rows {
        let id: String = row.try_get("evidence_id")?;
        let evidence_kind: &str = row.try_get("kind")?;
        let (kind, label, event_label) = match evidence_kind {
            "git_snapshot" => (
                "git_snapshot",
                "Observed local Git snapshot",
                "DDP-05 local Git observation event",
            ),
            "run_receipt" => (
                "run_receipt",
                "Reported local command and result",
                "DDP-05 local run event",
            ),
            "run_log" => (
                "run_log",
                "Local log hash verified at collection",
                "DDP-05 local run event",
            ),
            "bridge_v01" => (
                "bridge_v01",
                "INT-002 v0.1 external declaration",
                "External bridge import",
            ),
            _ => (
                "quality_evidence",
                "Recorded quality-check evidence",
                "Scoped quality evidence attribution",
            ),
        };
        let er = source(
            f,
            reference("event", row.try_get("event_id")?)?,
            "event",
            event_label,
        );
        let ev = source(f, reference("evidence", &id)?, kind, label);
        f.evidence_ids.push(id);
        f.line("D",EntryKind::Declaration,format!("Recorded quality-check declaration: kind {}; source {}; conclusion {}. Reviewer independence, architecture approval, and owner authorization require separate identity and scope verification.",public_text(row.try_get("check_kind")?),public_text(row.try_get("source_sha")?),public_text(row.try_get("conclusion")?)),vec![er,ev],cutoff);
    }
    gap(
        f,
        "D",
        "This collector does not establish independent QA approval, an approved ADR, or explicit owner approval. Required-check CI and imported declarations are separate evidence classes.",
        cutoff,
    );
    gap(
        f,
        "F",
        "Review independence, ADR applicability, and owner approval remain unverified by this report collector.",
        cutoff,
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Connection;

    async fn database() -> SqliteConnection {
        let mut db = SqliteConnection::connect(":memory:").await.unwrap();
        sqlx::raw_sql(include_str!("../../migrations/0001_round.sql"))
            .execute(&mut db)
            .await
            .unwrap();
        sqlx::raw_sql("INSERT INTO projects VALUES('p','example/repo','Synthetic project',NULL);
            INSERT INTO development_tasks(project_id,task_uuid,task_id,title,initial_status) VALUES('p','task','T01','Synthetic','ready');
            INSERT INTO task_projection VALUES('p','task','ready',0,NULL);
            INSERT INTO development_sessions(project_id,session_id,session_number,initiator) VALUES('p','round',1,'private-operator'),('p','other',2,'private-operator');
            INSERT INTO development_session_tasks VALUES('p','round','task'),('p','other','task');
            INSERT INTO event_sources VALUES('p','operator-source','private-operator','operator',1);")
            .execute(&mut db).await.unwrap();
        db
    }

    async fn remote(db: &mut SqliteConnection, id: &str, session: &str, head: &str) -> i64 {
        let at: i64 = sqlx::query_scalar("SELECT unixepoch('now')")
            .fetch_one(&mut *db)
            .await
            .unwrap();
        let view = GitHubView {
            task_uuid: "task".into(),
            development_session_id: session.into(),
            repository: "example/repo".into(),
            pull_number: 12,
            pr: Some(crate::collectors::github::PrFact {
                head_sha: head.into(),
                base_branch: "main".into(),
                state: "open".into(),
                updated_at: "2026-11-18T01:00:00Z".into(),
            }),
            ci: CiState::Success,
            checks: vec![],
            sync_status: "fresh".into(),
            last_attempt_at: Some(at),
            last_success_at: Some(at),
            last_success_head: Some(head.into()),
            issue: None,
            fresh_until: Some(at + 3600),
            next_sync_at: at + 3600,
        };
        let payload = serde_json::json!({"component":"github_collector_round_v1","source_id":"operator-source","principal_id":"private-operator","registered_repository_id":"example/repo","view":view});
        sqlx::query("INSERT INTO development_events(event_id,project_id,source_id,principal_id,event_type,schema_version,idempotency_key,canonical_hash,task_uuid,development_session_id,occurred_at,payload_json) VALUES(?,'p','operator-source','private-operator','project.updated',1,?,zeroblob(32),'task',?,'2026-11-18T01:00:00Z',?)")
            .bind(id).bind(id).bind(session).bind(payload.to_string()).execute(&mut *db).await.unwrap().last_insert_rowid()
    }

    #[tokio::test]
    async fn scoped_github_history_excludes_other_session_and_late_head() {
        let mut db = database().await;
        remote(&mut db, "other-event", "other", &"c".repeat(40)).await;
        let cutoff = remote(&mut db, "included-event", "round", &"a".repeat(40)).await;
        remote(&mut db, "late-event", "round", &"b".repeat(40)).await;
        let f = collect(&mut db, "p", "round", cutoff).await.unwrap();
        assert!(f.entries.iter().any(|(_, e)| {
            e.text
                .contains(&format!("head {}: success", "a".repeat(40)))
        }));
        assert!(
            !f.entries
                .iter()
                .any(|(_, e)| e.text.contains(&"b".repeat(40))
                    || e.text.contains(&"c".repeat(40))
                    || e.text.contains("private-operator"))
        );
        assert!(f.sources.iter().any(|s| s.id == "event:included-event"));
        assert!(
            !f.sources
                .iter()
                .any(|s| matches!(s.id.as_str(), "event:late-event" | "event:other-event"))
        );
    }

    #[tokio::test]
    async fn revoked_github_success_is_unknown() {
        let mut db = database().await;
        let cutoff = remote(&mut db, "included-event", "round", &"a".repeat(40)).await;
        sqlx::query("UPDATE event_sources SET enabled=0 WHERE project_id='p'")
            .execute(&mut db)
            .await
            .unwrap();
        let f = collect(&mut db, "p", "round", cutoff).await.unwrap();
        assert!(f.entries.iter().any(|(_, e)| {
            e.text
                .contains(&format!("head {}: unknown", "a".repeat(40)))
        }));
        assert!(!f.entries.iter().any(|(_, e)| {
            e.text
                .contains(&format!("head {}: success", "a".repeat(40)))
        }));
    }

    #[tokio::test]
    async fn imported_sha256_git_stays_an_attributed_declaration() {
        let mut db = database().await;
        let hash = "00".repeat(32);
        let sha = "a".repeat(64);
        let p = serde_json::json!({
            "component":"round_report_v1","action":"bridge_import","evidence_id":"bridge-id",
            "schema":"vss.development-session.bridge","schema_version":"0.1","mapping_version":1,
            "package_hash":hash,"request_hash":hash,"task_uuid":"task","task_id":"T01","role_id":"E03",
            "capture_started_at":"2026-11-18T01:00:00+00:00","capture_ended_at":"2026-11-18T01:01:00+00:00",
            "head":sha,"branch":"main","detached":false,"clean":false,"snapshot_atomic":false,
            "changes":[{"path":"src/example.rs","status":" M"}],"staged_paths":[],"unstaged_paths":["src/example.rs"],
            "change_count":1,"git_command_count":1,"git_queries":[],"summary":"Declared change","coverage":["Tests were not collected."]
        });
        sqlx::query("INSERT INTO evidence(project_id,evidence_id,kind,source_id,principal_id,trust_level,content_hash,captured_at) VALUES('p','bridge-id','bridge_v01','operator-source','private-operator','external_declaration',zeroblob(32),'2026-11-18T01:00:00Z')").execute(&mut db).await.unwrap();
        let cutoff=sqlx::query("INSERT INTO development_events(event_id,project_id,source_id,principal_id,event_type,schema_version,idempotency_key,canonical_hash,development_session_id,occurred_at,payload_json) VALUES('bridge-event','p','operator-source','private-operator','project.updated',1,'bridge-key',zeroblob(32),'round','2026-11-18T01:00:00Z',?)")
            .bind(p.to_string()).execute(&mut db).await.unwrap().last_insert_rowid();
        let mut f = Fragment::default();
        bridge(&mut db, "p", "round", cutoff, &mut f).await.unwrap();
        assert!(
            f.entries
                .iter()
                .all(|(_, e)| matches!(e.kind, EntryKind::Declaration))
        );
        assert!(f.entries.iter().any(|(_, e)| e.text.contains(&sha)));
        assert!(
            f.entries
                .iter()
                .any(|(_, e)| e.text.contains("src/example.rs"))
        );
        assert_eq!(f.evidence_ids, vec!["bridge-id"]);
        assert!(
            !f.entries
                .iter()
                .any(|(_, e)| e.text.contains("private-operator"))
        );
        let mut before = Fragment::default();
        bridge(&mut db, "p", "round", cutoff - 1, &mut before)
            .await
            .unwrap();
        assert!(before.entries.is_empty());
    }

    #[test]
    fn public_labels_do_not_publish_private_paths_or_credentials() {
        let text = public_text(
            r"goal C:\Users\private /home/private token=123 ghp_123 sk-secret <script> normal",
        );
        assert!(!text.contains("Users"));
        assert!(!text.contains("private"));
        assert!(!text.contains("123"));
        assert!(text.contains("redacted"));
        assert_eq!(
            public_text("normal repository/file.rs"),
            "normal repository/file.rs"
        );
    }
    #[test]
    fn source_references_require_public_bounded_identifiers() {
        assert!(reference("event", "a-b_c.1").is_ok());
        assert!(reference("event", r"C:\private").is_err());
        assert!(reference("event", &"x".repeat(129)).is_err());
    }
}
