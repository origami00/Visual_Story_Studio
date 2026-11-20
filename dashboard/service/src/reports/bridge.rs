//! INT-002 v0.1 import. A package is an external declaration from a registered operator.

use super::{Binding, BridgeResult, ReportError, append, authorized_session, hash_hex, uuid};
use crate::collectors::local::{excluded_path, is_relative_windows_path};
use crate::store::{RoundStore, is_uuid, parse_payload};
use serde_json::{Map, Value, json};
use sqlx::{Connection, SqliteConnection};
use std::{collections::BTreeSet, path::Path};

const SCHEMA: &str = "vss.development-session.bridge";
const VERSION: &str = "0.1";
const MAPPING_VERSION: u32 = 1;
const MAX_PACKAGE_BYTES: usize = 1024 * 1024;
const MAX_EVENT_BYTES: usize = 60 * 1024;
const MAX_OBSERVATIONS_PER_COLLECTION: usize = 4096;
const MAX_PUBLIC_PATH_ENTRIES: usize = 2048;

pub async fn import(
    store: &mut RoundStore,
    binding: &Binding,
    session_id: &str,
    raw: &[u8],
) -> Result<BridgeResult, ReportError> {
    if !is_uuid(session_id) {
        return Err(ReportError::Invalid);
    }
    if raw.len() > MAX_PACKAGE_BYTES {
        return Err(ReportError::Limit);
    }

    let mut db = store.connection.begin_with("BEGIN IMMEDIATE").await?;
    authorized_session(&mut db, binding, session_id).await?;

    let package = parse_payload(std::str::from_utf8(raw).map_err(|_| ReportError::Invalid)?)
        .map_err(|_| ReportError::Invalid)?;
    let mut projection = project(&package, session_id)?;
    let task_id = string(&projection["task_id"])?;
    let task_uuid: String = sqlx::query_scalar(
        "SELECT t.task_uuid FROM development_session_tasks AS st
         JOIN development_tasks AS t USING (project_id, task_uuid)
         WHERE st.project_id = ? AND st.development_session_id = ? AND t.task_id = ?",
    )
    .bind(&binding.project_id)
    .bind(session_id)
    .bind(task_id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(ReportError::Forbidden)?;
    let package_hash = hash_hex(raw);

    let key = format!("round-bridge:v1:{session_id}");
    let previous = previous_import(&mut db, binding, session_id, &key).await?;
    let replayed = previous.is_some();
    let evidence_id = if let Some((evidence_id, previous_hash)) = previous {
        if previous_hash != package_hash {
            return Err(ReportError::Conflict);
        }
        evidence_id
    } else {
        let evidence_id = uuid()?;
        projection["component"] = json!("round_report_v1");
        projection["action"] = json!("bridge_import");
        projection["request_hash"] = json!(package_hash);
        projection["package_hash"] = json!(package_hash);
        projection["task_uuid"] = json!(task_uuid);
        projection["evidence_id"] = json!(evidence_id);
        if projection.to_string().len() > MAX_EVENT_BYTES {
            return Err(ReportError::Limit);
        }

        sqlx::query(
            "INSERT INTO evidence
             (project_id, evidence_id, kind, source_id, principal_id, trust_level,
              content_hash, captured_at)
             VALUES (?, ?, 'bridge_v01', ?, ?, 'external_declaration', ?, ?)",
        )
        .bind(&binding.project_id)
        .bind(&evidence_id)
        .bind(&binding.source_id)
        .bind(&binding.principal_id)
        .bind(hex::decode(&package_hash).map_err(|_| ReportError::Database)?)
        .bind(string(&projection["capture_ended_at"])?)
        .execute(&mut *db)
        .await?;
        append(&mut db, binding, session_id, &key, &projection).await?;
        evidence_id
    };

    db.commit().await?;
    Ok(BridgeResult {
        session_id: session_id.to_owned(),
        evidence_id,
        package_hash,
        replayed,
    })
}

async fn previous_import(
    db: &mut SqliteConnection,
    binding: &Binding,
    session_id: &str,
    key: &str,
) -> Result<Option<(String, String)>, ReportError> {
    // The durable import identity is project + schema + export UUID. A new
    // registered source cannot recreate an earlier import under its own grant.
    let rows: Vec<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT e.source_id, e.principal_id, v.evidence_id, lower(hex(v.content_hash))
         FROM development_events AS e
         LEFT JOIN evidence AS v ON v.project_id = e.project_id
           AND v.evidence_id = json_extract(e.payload_json, '$.evidence_id')
           AND v.source_id = e.source_id AND v.principal_id = e.principal_id
           AND v.kind = 'bridge_v01' AND v.trust_level = 'external_declaration'
           AND lower(hex(v.content_hash)) = json_extract(e.payload_json, '$.package_hash')
         WHERE e.project_id = ? AND e.development_session_id = ?
           AND e.idempotency_key = ? AND e.event_type = 'project.updated'
           AND json_extract(e.payload_json, '$.component') = 'round_report_v1'
           AND json_extract(e.payload_json, '$.action') = 'bridge_import'
         LIMIT 2",
    )
    .bind(&binding.project_id)
    .bind(session_id)
    .bind(key)
    .fetch_all(db)
    .await?;
    match rows.as_slice() {
        [] => Ok(None),
        [(source, principal, id, hash)] => {
            if source != &binding.source_id || principal != &binding.principal_id {
                return Err(ReportError::Forbidden);
            }
            let (Some(id), Some(hash)) = (id, hash) else {
                return Err(ReportError::Database);
            };
            if !is_uuid(id) || hash.len() != 64 {
                return Err(ReportError::Database);
            }
            Ok(Some((id.clone(), hash.clone())))
        }
        _ => Err(ReportError::Database),
    }
}

fn fields<'a>(value: &'a Value, names: &[&str]) -> Result<&'a Map<String, Value>, ReportError> {
    value
        .as_object()
        .filter(|map| map.len() == names.len() && names.iter().all(|name| map.contains_key(*name)))
        .ok_or(ReportError::Invalid)
}

fn string(value: &Value) -> Result<&str, ReportError> {
    value.as_str().ok_or(ReportError::Invalid)
}

fn boolean(value: &Value) -> Result<bool, ReportError> {
    value.as_bool().ok_or(ReportError::Invalid)
}

fn array(value: &Value) -> Result<&[Value], ReportError> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or(ReportError::Invalid)
}

fn optional_string(value: &Value) -> Result<Option<&str>, ReportError> {
    if value.is_null() {
        return Ok(None);
    }
    string(value).map(Some)
}

fn public_task_id(value: &str) -> bool {
    let mut parts = value.split('-');
    let prefix = parts.next().unwrap_or_default();
    let number = parts.next().unwrap_or_default();
    let token = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric());
    value.len() <= 64
        && prefix.starts_with(|ch: char| ch.is_ascii_alphabetic())
        && token(prefix)
        && !number.is_empty()
        && number.bytes().all(|b| b.is_ascii_digit())
        && parts.all(token)
}

fn public_role_id(value: &str) -> bool {
    matches!(
        value.as_bytes(),
        [b'A'..=b'Z' | b'a'..=b'z', b'0'..=b'9', b'0'..=b'9']
    )
}

// PowerShell exports a zero offset and seven fractional digits. Normalize only
// for comparisons so the submitted timestamps can be published verbatim.
fn utc(value: &str) -> Result<(&str, u32), ReportError> {
    let utc = value
        .strip_suffix("+00:00")
        .or_else(|| value.strip_suffix('Z'))
        .ok_or(ReportError::Invalid)?;
    let bytes = utc.as_bytes();
    if bytes.len() < 19
        || !bytes[..19].iter().enumerate().all(|(i, b)| match i {
            4 | 7 => *b == b'-',
            10 => *b == b'T',
            13 | 16 => *b == b':',
            _ => b.is_ascii_digit(),
        })
    {
        return Err(ReportError::Invalid);
    }
    let main = &utc[..19];
    let number = |start, end| main[start..end].parse::<u32>().unwrap_or_default();
    let year = number(0, 4);
    let month = number(5, 7);
    let last_day = match month {
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    };
    if year == 0
        || !(1..=last_day).contains(&number(8, 10))
        || number(11, 13) > 23
        || number(14, 16) > 59
        || number(17, 19) > 59
    {
        return Err(ReportError::Invalid);
    }
    let suffix = &utc[19..];
    if suffix.is_empty() {
        return Ok((main, 0));
    }
    let fraction = suffix.strip_prefix('.').ok_or(ReportError::Invalid)?;
    if !(1..=9).contains(&fraction.len()) || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ReportError::Invalid);
    }
    let nanos = fraction.parse::<u32>().map_err(|_| ReportError::Invalid)?
        * 10_u32.pow(9 - fraction.len() as u32);
    Ok((main, nanos))
}

fn hidden_character(ch: char) -> bool {
    ch.is_control()
        || matches!(ch, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

fn private_name(value: &str) -> bool {
    if excluded_path(Path::new(value)) {
        return true;
    }
    let lower = value.to_ascii_lowercase();
    credential_marker(&lower)
        || lower
            .as_bytes()
            .windows(2)
            .any(|pair| pair[0] == b'~' && pair[1].is_ascii_digit())
}

fn credential_marker(lower: &str) -> bool {
    [
        "ghp_",
        "gho_",
        "ghs_",
        "ghu_",
        "ghr_",
        "github_pat_",
        "sk-proj-",
        "sk-ant-",
        "xoxb-",
        "xoxp-",
    ]
    .iter()
    .any(|prefix| lower.contains(prefix))
        || lower
            .split(|ch: char| !ch.is_ascii_alphanumeric())
            .any(|word| word.len() >= 20 && (word.starts_with("akia") || word.starts_with("asia")))
}

fn safe_relative_name(value: &str) -> Result<bool, ReportError> {
    if !is_relative_windows_path(value) || value.chars().any(hidden_character) {
        return Err(ReportError::Invalid);
    }
    Ok(!private_name(value))
}

fn public_declaration(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    !value.trim().is_empty()
        && super::public_declaration(value, 2000)
        && !value.chars().any(hidden_character)
        && !value.contains(['/', '=', '@', '%'])
        && !credential_marker(&lower)
        && ![
            "credential",
            "password",
            "passwd",
            "passphrase",
            "private key",
            "api key",
            "secret",
            "token",
            "authorization",
            "basic ",
            "密码",
            "密钥",
            "口令",
            "凭据",
        ]
        .iter()
        .any(|marker| lower.contains(marker))
        && !lower
            .split_whitespace()
            .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()))
            .any(|word| {
                word.len() >= 24 && word.is_ascii() && word.bytes().any(|b| b.is_ascii_digit())
            })
}

fn public_branch(value: &str) -> bool {
    value.len() <= 255
        && !value.starts_with('-')
        && !value.ends_with('.')
        && !value.contains("..")
        && value
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock"))
        && value
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, '/' | '-' | '_' | '.'))
        && !private_name(value)
}

fn names(value: &Value) -> Result<(usize, Vec<&str>), ReportError> {
    let input = observations(value)?;
    let mut seen = BTreeSet::new();
    let mut paths = Vec::new();
    for path in input {
        let path = string(path)?;
        if !seen.insert(path) {
            return Err(ReportError::Invalid);
        }
        if safe_relative_name(path)? {
            paths.push(path);
        }
    }
    Ok((input.len(), paths))
}

fn observations(value: &Value) -> Result<&[Value], ReportError> {
    let entries = array(value)?;
    if entries.len() > MAX_OBSERVATIONS_PER_COLLECTION {
        return Err(ReportError::Limit);
    }
    Ok(entries)
}

const QUERIES: &[(&str, &[&str])] = &[
    (
        "worktree membership",
        &["rev-parse", "--is-inside-work-tree"],
    ),
    ("repository root", &["rev-parse", "--show-toplevel"]),
    ("HEAD commit", &["rev-parse", "--verify", "HEAD^{commit}"]),
    ("branch", &["rev-parse", "--abbrev-ref", "HEAD"]),
    ("worktree list", &["worktree", "list", "--porcelain", "-z"]),
    (
        "configuration names",
        &["config", "--null", "--name-only", "--list"],
    ),
    (
        "working tree status",
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--no-renames",
            "--ignore-submodules=dirty",
        ],
    ),
    (
        "staged names",
        &[
            "diff",
            "--cached",
            "--name-only",
            "-z",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--ignore-submodules=dirty",
            "--",
        ],
    ),
    (
        "unstaged names",
        &[
            "diff",
            "--name-only",
            "-z",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--ignore-submodules=dirty",
            "--",
        ],
    ),
];

fn filter_override(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    let name = lower.strip_prefix("filter.").unwrap_or_default();
    [".clean=", ".smudge=", ".process=", ".required=false"]
        .iter()
        .any(|suffix| {
            name.strip_suffix(suffix)
                .is_some_and(|prefix| !prefix.is_empty())
        })
}

fn git_queries(
    value: &Value,
    capture_started: &str,
    capture_ended: &str,
) -> Result<Vec<Value>, ReportError> {
    let input = array(value)?;
    if input.len() != QUERIES.len() {
        return Err(ReportError::Invalid);
    }
    let mut previous = utc(capture_started)?;
    let last = utc(capture_ended)?;
    let mut result = Vec::new();
    for (index, (item, (operation, fixed))) in input.iter().zip(QUERIES).enumerate() {
        let item = fields(
            item,
            &[
                "kind",
                "executable",
                "arguments",
                "startedUtc",
                "endedUtc",
                "exitCode",
            ],
        )?;
        if item["kind"] != "git_command" || item["executable"] != "git" || item["exitCode"] != 0 {
            return Err(ReportError::Invalid);
        }
        let args: Vec<&str> = array(&item["arguments"])?
            .iter()
            .map(string)
            .collect::<Result<_, _>>()?;
        let overrides = args
            .strip_prefix(&["-c", "core.fsmonitor=false"])
            .and_then(|args| args.strip_suffix(*fixed))
            .ok_or(ReportError::Invalid)?;
        let (option_pairs, tail) = overrides.as_chunks::<2>();
        if (index < 6 && !option_pairs.is_empty())
            || !tail.is_empty()
            || !option_pairs
                .iter()
                .all(|[flag, value]| *flag == "-c" && filter_override(value))
        {
            return Err(ReportError::Invalid);
        }
        let start = string(&item["startedUtc"])?;
        let end = string(&item["endedUtc"])?;
        let started = utc(start)?;
        let ended = utc(end)?;
        if started < previous || ended < started || ended > last {
            return Err(ReportError::Invalid);
        }
        previous = ended;
        result.push(json!({
            "operation": operation, "started_at": start, "ended_at": end, "exit_code": 0,
        }));
    }
    Ok(result)
}

fn project(input: &Value, session_id: &str) -> Result<Value, ReportError> {
    if string(&input["schema"])? != SCHEMA
        || string(&input["version"])? != VERSION
        || string(&input["schemaStatus"])? != "proposed"
    {
        return Err(ReportError::Unsupported);
    }
    let package = fields(
        input,
        &[
            "schema",
            "version",
            "schemaStatus",
            "DevelopmentSession",
            "GitSnapshot",
            "FileChange",
            "Evidence",
            "DevelopmentReport",
        ],
    )?;
    let session = fields(
        &package["DevelopmentSession"],
        &[
            "sessionId",
            "taskId",
            "roleId",
            "repositoryPath",
            "captureStartedUtc",
            "captureEndedUtc",
        ],
    )?;
    let supplied_session = string(&session["sessionId"])?;
    let task = string(&session["taskId"])?;
    let role = string(&session["roleId"])?;
    if !is_uuid(supplied_session)
        || supplied_session == "00000000-0000-0000-0000-000000000000"
        || !public_task_id(task)
        || !public_role_id(role)
        || string(&session["repositoryPath"])?.is_empty()
    {
        return Err(ReportError::Invalid);
    }
    if supplied_session != session_id {
        return Err(ReportError::Forbidden);
    }
    let start = string(&session["captureStartedUtc"])?;
    let end = string(&session["captureEndedUtc"])?;

    let snapshot = fields(
        &package["GitSnapshot"],
        &[
            "head",
            "branch",
            "detached",
            "clean",
            "worktreePorcelainRecords",
            "stagedDiffNames",
            "unstagedDiffNames",
        ],
    )?;
    let head = string(&snapshot["head"])?;
    if !matches!(head.len(), 40 | 64)
        || !head
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || head.bytes().all(|b| b == b'0')
    {
        return Err(ReportError::Invalid);
    }
    let branch = optional_string(&snapshot["branch"])?;
    let detached = boolean(&snapshot["detached"])?;
    if branch.is_none() != detached || branch == Some("HEAD") {
        return Err(ReportError::Invalid);
    }
    let clean = boolean(&snapshot["clean"])?;
    for record in array(&snapshot["worktreePorcelainRecords"])? {
        string(record)?;
    }
    let (staged_count, staged_paths) = names(&snapshot["stagedDiffNames"])?;
    let (unstaged_count, unstaged_paths) = names(&snapshot["unstagedDiffNames"])?;

    let input_changes = observations(&package["FileChange"])?;
    if clean != input_changes.is_empty() {
        return Err(ReportError::Invalid);
    }
    let mut changes = Vec::new();
    let mut seen = BTreeSet::new();
    for change in input_changes {
        let change = fields(change, &["path", "status"])?;
        let path = string(&change["path"])?;
        let status = string(&change["status"])?;
        if !seen.insert(path)
            || !(status == "??"
                || (status.len() == 2
                    && status != "  "
                    && status.bytes().all(|b| b" MTADUCR".contains(&b))))
        {
            return Err(ReportError::Invalid);
        }
        if safe_relative_name(path)? {
            changes.push(json!({"path": path, "status": status}));
        }
    }
    if changes.len() + staged_paths.len() + unstaged_paths.len() > MAX_PUBLIC_PATH_ENTRIES {
        return Err(ReportError::Limit);
    }
    let git_queries = git_queries(&package["Evidence"], start, end)?;
    let report = &package["DevelopmentReport"];
    let declared = optional_string(&report["B"]["summary"])?;
    validate_report(
        report,
        session,
        head,
        input_changes.len(),
        git_queries.len(),
        declared,
    )?;

    let mut coverage = vec![
        "The imported Git observations were collected sequentially.",
        "Repository and worktree locations and raw Git arguments were withheld.",
        "Pull request and remote synchronization were not collected.",
        "Test, build and independent review results were not collected.",
        "Project progress and heartbeat were not observed.",
        "Risks and issues were not assessed.",
        "No next actions were collected.",
    ];
    let summary = declared.filter(|value| public_declaration(value));
    if summary.is_none() && declared.is_some_and(|value| !value.trim().is_empty()) {
        coverage.push("The operator declaration contains text outside the public evidence policy.");
    }
    let public_branch = branch.filter(|value| public_branch(value));
    if public_branch.is_none() && branch.is_some() {
        coverage.push("The branch label was withheld by the public evidence policy.");
    }
    if changes.len() != input_changes.len()
        || staged_paths.len() != staged_count
        || unstaged_paths.len() != unstaged_count
    {
        coverage.push("Some relative Git names were withheld by the public evidence policy.");
    }
    Ok(json!({
        "schema": SCHEMA, "schema_version": VERSION, "schema_status": "proposed", "mapping_version": MAPPING_VERSION,
        "task_id": task, "role_id": role, "capture_started_at": start, "capture_ended_at": end,
        "head": head, "branch": public_branch, "detached": detached, "clean": clean,
        "snapshot_atomic": false, "changes": changes, "staged_paths": staged_paths,
        "unstaged_paths": unstaged_paths, "change_count": input_changes.len(),
        "staged_count": staged_count, "unstaged_count": unstaged_count,
        "git_command_count": git_queries.len(), "git_queries": git_queries,
        "summary": summary, "coverage": coverage,
    }))
}

fn validate_report(
    report: &Value,
    session: &Map<String, Value>,
    head: &str,
    changes: usize,
    queries: usize,
    summary: Option<&str>,
) -> Result<(), ReportError> {
    let expected = json!({
        "A": {"label": "本轮概览", "type": "session_overview", "taskId": session["taskId"],
            "roleId": session["roleId"], "sessionId": session["sessionId"]},
        "B": {"label": "开发成果", "type": "development_outcomes", "source": "operator_declaration", "summary": summary},
        "C": {"label": "Git变更", "type": "git_changes", "observedHead": head, "pullRequest": null,
            "remoteSync": null, "snapshotAtomic": false, "observedWorkingTreeChangeCount": changes,
            "source": ["GitSnapshot", "FileChange"]},
        "D": {"label": "质量验证", "type": "quality_validation", "gitEvidenceSource": "Evidence",
            "executedGitCommandCount": queries, "testResults": [], "review": null,
            "coverage": "No test or independent review results collected by this invocation."},
        "E": {"label": "项目进度", "type": "project_progress", "progress": [], "heartbeat": null,
            "coverage": "Project status and heartbeat were not observed."},
        "F": {"label": "风险问题", "type": "risks_and_issues", "risks": [], "issues": [],
            "coverage": "Risks and issues were not assessed."},
        "G": {"label": "下一步", "type": "next_steps", "next_actions": [],
            "coverage": "No next actions were collected."},
    });
    if report != &expected {
        return Err(ReportError::Invalid);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Environment, StoreIdentity};
    use std::{fs, process::Command};

    const SESSION: &str = "10000000-0000-4000-8000-000000000001";
    const TASK: &str = "10000000-0000-4000-8000-000000000002";
    const OTHER_SESSION: &str = "10000000-0000-4000-8000-000000000003";

    #[test]
    fn relative_names_and_summaries_fail_closed() {
        assert!(public_task_id("DDP-07-round"));
        assert!(public_role_id("e03"));
        assert!(!public_task_id("DDP-07-ROUND\n"));
        for name in [
            "../outside",
            "C:/absolute",
            "//host/share",
            "a\\b",
            "x/CON.txt",
            "a/",
        ] {
            assert_eq!(
                safe_relative_name(name),
                Err(ReportError::Invalid),
                "{name}"
            );
        }
        assert_eq!(safe_relative_name("docs/中文 文件.md"), Ok(true));
        assert_eq!(safe_relative_name("docs/.env"), Ok(false));
        assert_eq!(safe_relative_name("docs/id_ed25519"), Ok(false));
        assert!(public_declaration(
            "Local implementation ready for independent review."
        ));
        assert!(public_declaration("实现完成，待独立审查。"));
        assert!(!public_declaration("Exported from C:\\private\\source"));
        assert!(!public_declaration("Bearer example"));
        assert!(!public_declaration("The password is example."));
    }

    #[test]
    fn utc_requires_a_real_date_and_compares_powershell_precision() {
        assert!(
            utc("2026-11-18T02:15:31.1234567+00:00").unwrap()
                < utc("2026-11-18T02:15:31.1234568Z").unwrap()
        );
        assert_eq!(
            utc("2000-02-29T01:02:03+00:00"),
            utc("2000-02-29T01:02:03.000Z")
        );
        for invalid in [
            "1900-02-29T01:02:03Z",
            "2026-11-18T24:00:00Z",
            "2026-11-18T23:59:59-01:00",
        ] {
            assert_eq!(utc(invalid), Err(ReportError::Invalid));
        }
    }

    fn fixture_git(repo: &Path, args: &[&str]) {
        let mut git = Command::new("git");
        git.current_dir(repo).args(args);
        for (key, _) in std::env::vars_os() {
            if key
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("GIT_")
            {
                git.env_remove(key);
            }
        }
        git.env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", repo.join("absent-global-config"))
            .env("GIT_TERMINAL_PROMPT", "0");
        assert!(git.status().unwrap().success(), "{args:?}");
    }

    #[tokio::test]
    #[ignore = "requires local Git and PowerShell 7.4+"]
    async fn actual_exporter_imports_atomically_and_reuses_exact_bytes() {
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("synthetic repository");
        fs::create_dir(&repo).unwrap();
        fixture_git(
            &repo,
            &[
                "init",
                "--quiet",
                "--initial-branch=fixture-branch",
                "--template=",
            ],
        );
        fs::write(repo.join("tracked.txt"), "fixture base\n").unwrap();
        fixture_git(&repo, &["add", "--", "tracked.txt"]);
        fixture_git(
            &repo,
            &[
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "-c",
                "commit.gpgSign=false",
                "commit",
                "--quiet",
                "-m",
                "Synthetic base",
            ],
        );
        fs::write(repo.join("tracked.txt"), "staged fixture\n").unwrap();
        fixture_git(&repo, &["add", "--", "tracked.txt"]);
        fs::write(repo.join("tracked.txt"), "unstaged fixture\n").unwrap();
        fs::write(repo.join("中文 文件.md"), "fixture only\n").unwrap();
        fs::write(repo.join(".env"), "synthetic material\n").unwrap();
        fixture_git(&repo, &["config", "filter.fixture.process", "false"]);

        let export = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scripts/development/Export-DevelopmentSession.ps1");
        let path = temp.path().join("synthetic export.json");
        let result = Command::new("pwsh")
            .args(["-NoProfile", "-File"])
            .arg(export)
            .args([
                "-TaskId",
                "DDP-07-ROUND",
                "-RoleId",
                "E03",
                "-SessionId",
                SESSION,
                "-RepositoryPath",
            ])
            .arg(&repo)
            .arg("-OutputPath")
            .arg(&path)
            .args(["-DeclaredSummary", "Synthetic fixture ready for review."])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let raw = fs::read(path).unwrap();

        let mut store = RoundStore::create(
            &temp.path().join("dashboard.sqlite"),
            &StoreIdentity {
                app_identity: "vss.dashboard.development".into(),
                environment: Environment::Development,
                instance_id: "20000000-0000-4000-8000-000000000001".into(),
                data_generation: "20000000-0000-4000-8000-000000000002".into(),
            },
        )
        .await
        .unwrap();
        sqlx::raw_sql(
            "INSERT INTO projects(project_id, repository_id, name) VALUES
               ('p', 'synthetic-repo', 'Fixture');
             INSERT INTO event_sources(project_id, source_id, principal_id, source_kind) VALUES
               ('p', 'op', 'principal', 'operator'),
               ('p', 'other', 'principal', 'operator'),
               ('p', 'agent', 'principal', 'agent');
             INSERT INTO development_tasks(project_id, task_uuid, task_id, title, initial_status) VALUES
               ('p', '10000000-0000-4000-8000-000000000002', 'DDP-07-ROUND', 'Fixture task', 'ready');
             INSERT INTO development_sessions(project_id, session_id, session_number, initiator) VALUES
               ('p', '10000000-0000-4000-8000-000000000001', 1, 'principal'),
               ('p', '10000000-0000-4000-8000-000000000003', 2, 'principal');
             INSERT INTO development_session_tasks VALUES
               ('p', '10000000-0000-4000-8000-000000000001', '10000000-0000-4000-8000-000000000002'),
               ('p', '10000000-0000-4000-8000-000000000003', '10000000-0000-4000-8000-000000000002');
             CREATE TRIGGER synthetic_fail_event BEFORE INSERT ON development_events
                BEGIN SELECT RAISE(ABORT, 'synthetic failure'); END;",
        ).execute(&mut store.connection).await.unwrap();
        let binding = Binding {
            project_id: "p".into(),
            source_id: "op".into(),
            principal_id: "principal".into(),
            task_uuids: vec![TASK.into()],
        };
        assert_eq!(
            import(&mut store, &binding, SESSION, &raw).await,
            Err(ReportError::Database)
        );
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM evidence")
            .fetch_one(&mut store.connection)
            .await
            .unwrap();
        assert_eq!(count, 0);
        sqlx::query("DROP TRIGGER synthetic_fail_event")
            .execute(&mut store.connection)
            .await
            .unwrap();

        assert_eq!(
            import(&mut store, &binding, OTHER_SESSION, &raw).await,
            Err(ReportError::Forbidden)
        );
        let mut mismatched_task: Value = serde_json::from_slice(&raw).unwrap();
        mismatched_task["DevelopmentSession"]["taskId"] = json!("DDP-08-ROUND");
        mismatched_task["DevelopmentReport"]["A"]["taskId"] = json!("DDP-08-ROUND");
        assert_eq!(
            import(
                &mut store,
                &binding,
                SESSION,
                &serde_json::to_vec(&mismatched_task).unwrap()
            )
            .await,
            Err(ReportError::Forbidden)
        );
        let duplicate_key = std::str::from_utf8(&raw).unwrap().replacen(
            "\"roleId\":",
            "\"roleId\": \"E03\", \"roleId\":",
            1,
        );
        assert_eq!(
            import(&mut store, &binding, SESSION, duplicate_key.as_bytes()).await,
            Err(ReportError::Invalid)
        );
        assert_eq!(
            import(&mut store, &binding, SESSION, br#"{"schema":"vss.development-session.bridge","version":"0.2","schemaStatus":"proposed"}"#).await,
            Err(ReportError::Unsupported),
        );
        assert_eq!(
            import(
                &mut store,
                &binding,
                SESSION,
                &vec![0; MAX_PACKAGE_BYTES + 1]
            )
            .await,
            Err(ReportError::Limit)
        );
        for source in ["agent", "unregistered"] {
            let alternate = Binding {
                source_id: source.into(),
                ..binding.clone()
            };
            assert_eq!(
                import(&mut store, &alternate, SESSION, &raw).await,
                Err(ReportError::Forbidden)
            );
        }

        let first = import(&mut store, &binding, SESSION, &raw).await.unwrap();
        assert!(!first.replayed);
        assert_eq!(first.package_hash, hash_hex(&raw));
        let retry = import(&mut store, &binding, SESSION, &raw).await.unwrap();
        assert_eq!(
            retry,
            BridgeResult {
                replayed: true,
                ..first.clone()
            }
        );
        let mut different = raw.clone();
        different.push(b'\n');
        assert_eq!(
            import(&mut store, &binding, SESSION, &different).await,
            Err(ReportError::Conflict)
        );
        let alternate = Binding {
            source_id: "other".into(),
            ..binding.clone()
        };
        assert_eq!(
            import(&mut store, &alternate, SESSION, &raw).await,
            Err(ReportError::Forbidden)
        );

        let evidence: (String, String, String, Option<String>, Option<String>) = sqlx::query_as(
            "SELECT kind, trust_level, lower(hex(content_hash)), controlled_locator, command_arguments_json
             FROM evidence WHERE evidence_id = ?",
        ).bind(&first.evidence_id).fetch_one(&mut store.connection).await.unwrap();
        assert_eq!(
            evidence,
            (
                "bridge_v01".into(),
                "external_declaration".into(),
                first.package_hash,
                None,
                None
            )
        );
        let rows: Vec<String> = sqlx::query_scalar("SELECT payload_json FROM development_events")
            .fetch_all(&mut store.connection)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        let event = &rows[0];
        for hidden in [
            "synthetic repository",
            "filter.fixture.process",
            ".env",
            "--no-ext-diff",
        ] {
            assert!(!event.contains(hidden), "{hidden}");
        }
        let body: Value = serde_json::from_str(event).unwrap();
        assert_eq!(body["task_uuid"], TASK);
        assert_eq!(body["role_id"], "E03");
        assert_eq!(body["change_count"], 3);
        assert_eq!(body["changes"].as_array().unwrap().len(), 2);
        assert_eq!(body["staged_paths"], json!(["tracked.txt"]));
        assert_eq!(body["unstaged_paths"], json!(["tracked.txt"]));
        assert_eq!(body["git_command_count"], 9);
        assert_eq!(body["summary"], "Synthetic fixture ready for review.");
        assert!(event.contains("Test, build and independent review results were not collected."));

        sqlx::query("UPDATE event_sources SET enabled = 0 WHERE source_id = 'op'")
            .execute(&mut store.connection)
            .await
            .unwrap();
        assert_eq!(
            import(&mut store, &binding, SESSION, &raw).await,
            Err(ReportError::Forbidden)
        );
        store.close().await.unwrap();
    }
}
