//! Transaction-scoped context. External packages remain declarations; CI never
//! supplies human review, architecture decisions, or owner authorization.
use super::{EntryKind, Fragment, ReportError, Source};
use crate::collectors::github::{CiState, GitHubView, SyncIssue};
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
        return "[已隐去不适合公开的内容]".into();
    }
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
            return "[已隐去不适合公开的内容]".into();
        }
    }
    text.to_owned()
}

fn sync_issue(issue: Option<SyncIssue>) -> &'static str {
    match issue {
        None => "未记录",
        Some(SyncIssue::Offline) => "GitHub 不可用（offline）",
        Some(SyncIssue::Forbidden) => "读取权限不足（forbidden）",
        Some(SyncIssue::RateLimited) => "请求受限（rate_limited）",
        Some(SyncIssue::NotFound) => "远端资源不可用（not_found）",
        Some(SyncIssue::Incomplete) => "观测不完整（incomplete）",
        Some(SyncIssue::HeadChanged) => "采集期间 HEAD 变化（head_changed）",
        Some(SyncIssue::Protocol) => "响应格式不受支持（protocol）",
    }
}

fn observed_time(at: Option<i64>) -> String {
    at.map(|value| value.to_string())
        .unwrap_or_else(|| "未记录".into())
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

fn declaration_line(
    f: &mut Fragment,
    section: &str,
    prefix: &str,
    text: &str,
    refs: Vec<String>,
    cutoff: i64,
) {
    if super::public_declaration(text, 8192) {
        f.line(
            section,
            EntryKind::Declaration,
            format!("{prefix}{text}"),
            refs,
            cutoff,
        );
    } else {
        f.line(
            section,
            EntryKind::Gap,
            "声明内容未通过公开展示校验，已隐去；需提供适合公开的声明。",
            refs,
            cutoff,
        );
    }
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
    f.line(
        "A",
        EntryKind::Fact,
        format!(
            "项目 {}，第 {} 轮。取证时的会话状态为 {}，开始时间为 {}，发起者为{}。",
            public_text(row.try_get::<&str, _>("name")?),
            row.try_get::<i64, _>("session_number")?,
            row.try_get::<&str, _>("session_status")?,
            public_text(row.try_get::<&str, _>("started_at")?),
            if row.try_get::<bool, _>("operator_initiator")? {
                "已登记的操作者"
            } else {
                "登记身份尚未核验"
            }
        ),
        vec![sr.clone()],
        cutoff,
    );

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
            declaration_line(&mut f, "A", "操作者申报目标：", goal, vec![er], cutoff);
        }
        [] => gap(
            &mut f,
            "A",
            "截至报告水位，本会话没有可引用的操作者目标声明。",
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
            f.line(
                "E",
                EntryKind::Gap,
                format!(
                    "任务 {} 的当前投影晚于报告水位，本报告无法确定其状态和版本。",
                    public_text(t.try_get("task_id")?)
                ),
                vec![tr],
                cutoff,
            );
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
                "本会话任务 {}：状态 {}，版本 {}。",
                public_text(t.try_get("task_id")?),
                status,
                t.try_get::<i64, _>("row_version")?
            ),
            vec![tr],
            cutoff,
        );
    }
    f.line("E", EntryKind::Fact, format!("本会话分配了 {} 项任务；可见状态计数：{}。计数仅覆盖本会话分配范围，不代表项目完成比例。", tasks.len(), counts.iter().map(|(k,v)| format!("{k}={v}")).collect::<Vec<_>>().join("，")), vec![sr.clone()], cutoff);
    gap(
        &mut f,
        "E",
        "本会话未采集项目整体阶段、完成比例或整体交付验收结果。",
        cutoff,
    );
    agents(db, project, session, cutoff, &mut f).await?;
    github(db, project, session, cutoff, &mut f).await?;
    bridge(db, project, session, cutoff, &mut f).await?;
    quality(db, project, session, cutoff, &mut f).await?;
    gap(
        &mut f,
        "F",
        "风险评估覆盖不完整；缺失观测或导入包的空风险清单不能证明没有风险。",
        cutoff,
    );
    f.line(
        "G",
        EntryKind::Suggestion,
        "建议先补齐已列出的证据缺口，核对本轮变更、测试、架构决策和所有者授权，再推进任务验收。",
        vec![],
        cutoff,
    );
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
        f.line(
            "A",
            EntryKind::Fact,
            format!(
                "岗位 {} 的实际 AgentSession 已记录事件 {}{}；当前运行和连接状态未知。",
                public_text(row.try_get("agent_id")?),
                row.try_get::<&str, _>("event_type")?,
                if task.is_some() {
                    "，关联本会话分配的任务"
                } else {
                    ""
                }
            ),
            refs,
            cutoff,
        );
    }
    if rows.is_empty() {
        gap(
            f,
            "A",
            "本会话没有可引用的实际 AgentSession 启动观测；任务分配记录不足以确认运行会话。",
            cutoff,
        );
    }
    gap(
        f,
        "E",
        "未采集心跳或当前连接观测，无法据此判断 Agent 是否活跃、运行或失联。",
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
        let issue = sync_issue(v.issue);
        f.line("C",EntryKind::Fact,format!("本会话任务的 GitHub PR #{}：观测 HEAD {}；PR 状态 {}；观测{}；最近尝试/成功（Unix 秒）{}/{}；问题：{}。",v.pull_number,head,v.pr.as_ref().map(|p|public_text(&p.state)).unwrap_or_else(||"unknown".into()),if fresh{"仍在有效期内"}else{"已过期或不可用"},observed_time(v.last_attempt_at),observed_time(v.last_success_at),issue),refs.clone(),cutoff);
        f.line(
            "D",
            EntryKind::Fact,
            format!(
                "PR #{} 必需检查 CI（HEAD {}）：{}。以报告封存时的有效期为准。",
                v.pull_number, head, ci
            ),
            refs.clone(),
            cutoff,
        );
        if !fresh || ci == "unknown" {
            f.line(
                "F",
                EntryKind::Gap,
                format!(
                    "PR #{} 在本会话中没有仍有效且结论明确的必需检查 CI 观测。",
                    v.pull_number
                ),
                refs.clone(),
                cutoff,
            );
        }
        let local: Vec<_> = heads.iter().filter(|h| h.task_uuid == task).collect();
        if local.is_empty() || head == "unknown" {
            f.line(
                "F",
                EntryKind::Gap,
                "截至报告水位，本任务缺少可用于比对的本地或远端 HEAD。",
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
            f.line(
                "F",
                if h.head_sha == head {
                    EntryKind::Fact
                } else {
                    EntryKind::Gap
                },
                format!(
                    "本任务的本地观测 HEAD {}，PR #{} 观测 HEAD {}：{}。各工作树分别比对。",
                    h.head_sha,
                    v.pull_number,
                    head,
                    if h.head_sha == head {
                        "SHA 相同"
                    } else {
                        "SHA 不一致，远端 CI 不适用于该本地 HEAD"
                    }
                ),
                compare,
                cutoff,
            );
        }
    }
    if rows.is_empty() {
        gap(
            f,
            "C",
            "截至报告水位，本会话没有可引用的已登记 GitHub PR 观测。",
            cutoff,
        );
        gap(
            f,
            "D",
            "缺少本会话的有效 GitHub 观测，远端必需检查 CI 未知。",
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
        f.line(
            "A",
            EntryKind::Declaration,
            format!(
                "已导入 INT-002 v0.1 外部声明，映射版本 1；包 SHA-256 {}；申报任务 {}、岗位 {}。",
                hash,
                public_text(p["task_id"].as_str().unwrap_or("unknown")),
                public_text(p["role_id"].as_str().unwrap_or("unknown"))
            ),
            refs.clone(),
            cutoff,
        );
        f.line(
            "A",
            EntryKind::Declaration,
            format!(
                "导入包申报的采集时间：{} 至 {}。",
                public_text(p["capture_started_at"].as_str().unwrap_or("unknown")),
                public_text(p["capture_ended_at"].as_str().unwrap_or("unknown"))
            ),
            refs.clone(),
            cutoff,
        );
        if let Some(summary) = p["summary"].as_str() {
            declaration_line(
                f,
                "B",
                "导入包中的操作者摘要：",
                summary,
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
        f.line("C",EntryKind::Declaration,format!("导入包 Git 声明：HEAD {}；分支 {}；detached={}；clean={}；snapshot_atomic=false；申报 {} 条路径变更。保留包内历史值。",head,public_text(p["branch"].as_str().unwrap_or("unknown")),detached,clean,changes),refs.clone(),cutoff);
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
                let label = match field {
                    "changes" => "变更",
                    "staged_paths" => "已暂存",
                    _ => "未暂存",
                };
                f.line(
                    "C",
                    EntryKind::Declaration,
                    format!("导入包申报的{label}路径：{}。", public_text(path)),
                    refs.clone(),
                    cutoff,
                );
            }
        }
        f.line("D",EntryKind::Declaration,format!("导入包申报了 {} 次 Git 查询；这些记录不属于测试、构建或 QA 审查，导入过程未执行命令。",queries),refs.clone(),cutoff);
        if let Some(items) = p["git_queries"].as_array() {
            if items.len() > 256 {
                return Err(ReportError::Limit);
            }
            for item in items {
                let operation = item["operation"].as_str().ok_or(ReportError::Invalid)?;
                let exit = item["exit_code"].as_i64().ok_or(ReportError::Invalid)?;
                f.line(
                    "D",
                    EntryKind::Declaration,
                    format!(
                        "导入包申报的 Git 查询 {}：{} 至 {}；退出码 {}。",
                        public_text(operation),
                        public_text(item["started_at"].as_str().unwrap_or("unknown")),
                        public_text(item["ended_at"].as_str().unwrap_or("unknown")),
                        exit
                    ),
                    refs.clone(),
                    cutoff,
                );
            }
        }
        for (section, text) in [
            (
                "E",
                "导入包未采集项目进度或心跳，无法提供完成比例或任务状态转换。",
            ),
            ("F", "导入包未评估风险；空风险清单不代表没有风险。"),
            ("G", "导入包未采集下一步计划，没有可据此确认的任务派发。"),
        ] {
            f.line(section, EntryKind::Declaration, text, refs.clone(), cutoff);
        }
        if let Some(coverage) = p["coverage"].as_array() {
            if coverage.len() > 64 {
                return Err(ReportError::Limit);
            }
            for item in coverage {
                if let Some(text) = item.as_str() {
                    declaration_line(f, "F", "导入包覆盖说明：", text, refs.clone(), cutoff);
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
        let conclusion: &str = row.try_get("conclusion")?;
        if !super::public_declaration(conclusion, 8192) {
            f.line(
                "D",
                EntryKind::Gap,
                "质量检查的声明结论未通过公开展示校验，已隐去。",
                vec![er, ev],
                cutoff,
            );
            continue;
        }
        f.line("D",EntryKind::Declaration,format!("已记录的质量检查声明：类型 {}；源码 SHA {}；结论 {}。审查独立性、架构批准和所有者授权尚需核对身份及范围。",public_text(row.try_get("check_kind")?),public_text(row.try_get("source_sha")?),conclusion),vec![er,ev],cutoff);
    }
    gap(
        f,
        "D",
        "当前来源不足以确认独立 QA 批准、已批准的 ADR 或所有者明确批准；必需检查 CI 和导入声明另行记录。",
        cutoff,
    );
    gap(
        f,
        "F",
        "审查独立性、ADR 适用范围和所有者批准尚未核验。",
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
                .contains(&format!("HEAD {}）：success", "a".repeat(40)))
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
                .contains(&format!("HEAD {}）：unknown", "a".repeat(40)))
        }));
        assert!(!f.entries.iter().any(|(_, e)| {
            e.text
                .contains(&format!("HEAD {}）：success", "a".repeat(40)))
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
        assert!(text.contains("已隐去"));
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

    #[test]
    fn supplied_declarations_keep_their_wording_and_spacing() {
        let mut f = Fragment::default();
        declaration_line(
            &mut f,
            "B",
            "导入包中的操作者摘要：",
            "原文  keep wording。",
            vec![],
            1,
        );
        assert_eq!(
            f.entries[0].1.text,
            "导入包中的操作者摘要：原文  keep wording。"
        );
        assert_eq!(f.entries[0].1.kind, EntryKind::Declaration);
        declaration_line(
            &mut f,
            "B",
            "导入包中的操作者摘要：",
            r"output=C:\private\result",
            vec![],
            1,
        );
        assert_eq!(f.entries[1].1.kind, EntryKind::Gap);
        assert!(!f.entries[1].1.text.contains("private"));
    }
}
