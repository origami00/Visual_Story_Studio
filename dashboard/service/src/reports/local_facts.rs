//! Local collection is read-only and uses the caller's report transaction.
use std::collections::{BTreeMap, BTreeSet};

use sqlx::{Row, SqliteConnection, sqlite::SqliteRow};

use super::{EntryKind, Fragment, ReportError, Source, public_text};
use crate::store::is_uuid;

const MAX_TASKS: i64 = 128;
const MAX_SNAPSHOTS: i64 = 128;
const MAX_FILES: i64 = 512;
const MAX_RUNS: i64 = 256;

// The DDP-05 snapshot UUID is also its event and immutable evidence UUID.
// The worktree registry alone provides no attribution to a task or session.
const GIT_SQL: &str = "
    SELECT e.event_id, e.task_uuid, g.worktree_id, g.head_sha, g.branch,
           g.detached, g.clean, g.capture_started_at, g.capture_finished_at,
           json_extract(e.payload_json, '$.file_change_count') AS file_count
    FROM development_events e
    JOIN development_session_tasks st ON st.project_id = e.project_id
     AND st.development_session_id = e.development_session_id AND st.task_uuid = e.task_uuid
    JOIN event_sources s ON s.project_id = e.project_id AND s.source_id = e.source_id
     AND s.principal_id = e.principal_id AND s.source_kind = 'operator'
    JOIN git_snapshots g ON g.project_id = e.project_id AND g.git_snapshot_id = e.event_id
    JOIN evidence a ON a.project_id = e.project_id AND a.evidence_id = e.event_id
     AND a.source_id = e.source_id AND a.principal_id = e.principal_id
     AND a.content_hash = e.canonical_hash AND a.kind = 'git_snapshot'
     AND a.trust_level = 'observed' AND a.captured_at = g.capture_finished_at
    WHERE e.project_id = ? AND e.development_session_id = ? AND e.sequence_number <= ?
      AND e.schema_version = 1 AND e.event_type IN ('project.updated', 'git.working_tree_changed')
      AND e.idempotency_key = 'local:' || e.event_type || ':' || e.event_id
      AND e.occurred_at = g.capture_finished_at
      AND json_extract(e.payload_json, '$.git_snapshot_id') = e.event_id
      AND json_extract(e.payload_json, '$.worktree_id') = g.worktree_id
      AND json_type(e.payload_json, '$.file_change_count') = 'integer'
      AND json_type(e.payload_json, '$.snapshot_atomic') = 'false' AND g.snapshot_atomic = 0
    ORDER BY e.sequence_number LIMIT ?";

// Run tables supply measurements and timestamps. The exact DDP-05 commit
// event supplies cutoff eligibility and the registered worktree identity.
const RUN_SQL: &str = "
    WITH events AS (
        SELECT e.* FROM development_events e
        JOIN development_session_tasks st ON st.project_id = e.project_id
         AND st.development_session_id = e.development_session_id AND st.task_uuid = e.task_uuid
        JOIN event_sources s ON s.project_id = e.project_id AND s.source_id = e.source_id
         AND s.principal_id = e.principal_id AND s.source_kind = 'operator'
        WHERE e.project_id = ? AND e.development_session_id = ? AND e.sequence_number <= ?
          AND e.schema_version = 1
          AND e.event_type IN ('project.updated', 'test.succeeded', 'test.failed',
                               'build.succeeded', 'build.failed')
          AND e.idempotency_key = 'local:' || e.event_type || ':' || e.event_id
          AND json_extract(e.payload_json, '$.run_id') = e.event_id
    ), runs AS (
        SELECT 1 AS is_test, e.*, r.source_sha, r.environment, r.started_at, r.finished_at,
               r.exit_code, r.command_evidence_id, r.log_evidence_id,
               r.total_count, r.failed_count, r.skipped_count
        FROM events e JOIN test_runs r ON r.project_id = e.project_id
         AND r.development_session_id = e.development_session_id AND r.task_uuid = e.task_uuid
         AND r.test_run_id = e.event_id
        WHERE e.event_type IN ('test.succeeded', 'test.failed', 'project.updated')
          AND r.report_format_version = '1'
        UNION ALL
        SELECT 0, e.*, r.source_sha, r.environment, r.started_at, r.finished_at,
               r.exit_code, r.command_evidence_id, r.log_evidence_id, NULL, NULL, NULL
        FROM events e JOIN build_runs r ON r.project_id = e.project_id
         AND r.development_session_id = e.development_session_id AND r.task_uuid = e.task_uuid
         AND r.build_run_id = e.event_id
        WHERE e.event_type IN ('build.succeeded', 'build.failed')
    )
    SELECT r.event_id, r.event_type, r.task_uuid, w.worktree_id, r.is_test, r.source_sha,
           r.started_at, r.finished_at, r.exit_code, r.total_count, r.failed_count, r.skipped_count,
           c.evidence_id AS receipt_id, l.evidence_id AS log_id,
           CASE WHEN length(json_extract(c.command_arguments_json, '$[0]')) <= 4096
                THEN json_extract(c.command_arguments_json, '$[0]') END AS executable,
           CASE WHEN json_type(c.command_arguments_json, '$[1]') = 'text'
                THEN substr(json_extract(c.command_arguments_json, '$[1]'), 1, 32) END AS argument_one,
           CASE WHEN json_type(c.command_arguments_json, '$[2]') = 'text'
                THEN substr(json_extract(c.command_arguments_json, '$[2]'), 1, 32) END AS argument_two
    FROM runs r
    JOIN worktree_registry w ON w.project_id = r.project_id
     AND w.worktree_id = json_extract(r.payload_json, '$.worktree_id')
    LEFT JOIN evidence c ON c.project_id = r.project_id AND c.evidence_id = r.command_evidence_id
     AND c.evidence_id = r.event_id AND c.kind = 'run_receipt' AND c.trust_level = 'reported'
     AND c.source_id = r.source_id AND c.principal_id = r.principal_id
     AND c.content_hash = r.canonical_hash AND c.captured_at = r.finished_at
     AND c.exit_code = r.exit_code AND json_type(c.command_arguments_json, '$[0]') = 'text'
    LEFT JOIN evidence l ON l.project_id = r.project_id AND l.evidence_id = r.log_evidence_id
     AND l.evidence_id = r.event_id || ':log' AND l.kind = 'run_log' AND l.trust_level = 'hash_verified'
     AND l.source_id = r.source_id AND l.principal_id = r.principal_id
     AND l.captured_at = r.finished_at AND c.evidence_id IS NOT NULL
     AND l.controlled_locator IS c.controlled_locator
    WHERE r.environment = 'development' AND r.occurred_at = r.finished_at
      AND json_extract(r.payload_json, '$.environment') = r.environment
      AND json_extract(r.payload_json, '$.source_sha') = r.source_sha
      AND json_extract(r.payload_json, '$.exit_code') = r.exit_code
    ORDER BY r.sequence_number LIMIT ?";

struct GitSnapshot {
    event_id: String,
    task_uuid: String,
    worktree_id: String,
    head_sha: Option<String>,
    branch: Option<String>,
    detached: bool,
    clean: bool,
    started_at: String,
    finished_at: String,
    file_count: i64,
}

type Scope<'a> = (&'a str, &'a str);

impl GitSnapshot {
    fn scope(&self) -> Scope<'_> {
        (&self.task_uuid, &self.worktree_id)
    }
}

pub(super) struct GitHead {
    pub(super) task_uuid: String,
    pub(super) head_sha: String,
    pub(super) event_id: String,
}

/// Shared with the same-session GitHub comparison. Different worktrees can
/// legitimately be on different heads, even when they serve the same task.
pub(super) async fn git_heads(
    db: &mut SqliteConnection,
    project: &str,
    session: &str,
    cutoff: i64,
) -> Result<Vec<GitHead>, ReportError> {
    let snapshots = snapshots(db, project, session, cutoff).await?;
    Ok(latest(&snapshots)
        .into_values()
        .filter_map(|snapshot| {
            Some(GitHead {
                task_uuid: snapshot.task_uuid.clone(),
                head_sha: snapshot
                    .head_sha
                    .as_deref()
                    .filter(|sha| valid_sha(sha))?
                    .into(),
                event_id: snapshot.event_id.clone(),
            })
        })
        .collect())
}

async fn snapshots(
    db: &mut SqliteConnection,
    project: &str,
    session: &str,
    cutoff: i64,
) -> Result<Vec<GitSnapshot>, ReportError> {
    let rows = sqlx::query(GIT_SQL)
        .bind(project)
        .bind(session)
        .bind(cutoff)
        .bind(MAX_SNAPSHOTS + 1)
        .fetch_all(db)
        .await?;
    check_limit(&rows, MAX_SNAPSHOTS)?;
    rows.into_iter()
        .map(|row| {
            Ok(GitSnapshot {
                event_id: checked_id(row.try_get("event_id")?)?,
                task_uuid: row.try_get("task_uuid")?,
                worktree_id: row.try_get("worktree_id")?,
                head_sha: row.try_get("head_sha")?,
                branch: row.try_get("branch")?,
                detached: row.try_get("detached")?,
                clean: row.try_get("clean")?,
                started_at: row.try_get("capture_started_at")?,
                finished_at: row.try_get("capture_finished_at")?,
                file_count: row.try_get("file_count")?,
            })
        })
        .collect()
}

fn latest(snapshots: &[GitSnapshot]) -> BTreeMap<Scope<'_>, &GitSnapshot> {
    // Rows arrive in durable event order. Capture times are source metadata.
    snapshots.iter().map(|g| (g.scope(), g)).collect()
}

pub(super) async fn collect(
    db: &mut SqliteConnection,
    project: &str,
    session: &str,
    cutoff: i64,
) -> Result<Fragment, ReportError> {
    let snapshots = snapshots(db, project, session, cutoff).await?;
    let heads = latest(&snapshots);
    let runs = sqlx::query(RUN_SQL)
        .bind(project)
        .bind(session)
        .bind(cutoff)
        .bind(MAX_RUNS + 1)
        .fetch_all(&mut *db)
        .await?;
    check_limit(&runs, MAX_RUNS)?;
    let runs: Vec<Run> = runs.iter().map(Run::from_row).collect::<Result<_, _>>()?;
    let tasks: Vec<String> = sqlx::query_scalar(
        "SELECT task_uuid FROM development_session_tasks WHERE project_id = ?
         AND development_session_id = ? ORDER BY task_uuid LIMIT ?",
    )
    .bind(project)
    .bind(session)
    .bind(MAX_TASKS + 1)
    .fetch_all(&mut *db)
    .await?;
    check_limit(&tasks, MAX_TASKS)?;

    // Registry IDs are internal. Display a report-local worktree ordinal.
    let worktrees: BTreeMap<_, _> = snapshots
        .iter()
        .map(|g| g.worktree_id.as_str())
        .chain(runs.iter().map(|r| r.worktree_id.as_str()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .enumerate()
        .map(|(index, id)| (id, index + 1))
        .collect();
    let mut fragment = Fragment::default();
    let mut remaining_files = MAX_FILES;
    for snapshot in &snapshots {
        let files: Vec<(String, String)> = sqlx::query_as(
            "SELECT relative_path, git_status FROM file_changes WHERE project_id = ?
             AND git_snapshot_id = ? AND task_uuid = ?
             AND observation_scope = 'registered_git_paths_with_sensitive_exclusions'
             ORDER BY relative_path, git_status LIMIT ?",
        )
        .bind(project)
        .bind(&snapshot.event_id)
        .bind(&snapshot.task_uuid)
        .bind(remaining_files + 1)
        .fetch_all(&mut *db)
        .await?;
        check_limit(&files, remaining_files)?;
        remaining_files -= files.len() as i64;
        add_snapshot(
            &mut fragment,
            snapshot,
            heads[&snapshot.scope()].event_id == snapshot.event_id,
            worktrees[snapshot.worktree_id.as_str()],
            &files,
            cutoff,
        );
    }

    for run in &runs {
        let head = heads.get(&(run.task_uuid.as_str(), run.worktree_id.as_str()));
        add_run(
            &mut fragment,
            run,
            head.copied(),
            worktrees[run.worktree_id.as_str()],
            cutoff,
        );
    }

    for (&(task, worktree_id), snapshot) in &heads {
        let Some(sha) = snapshot.head_sha.as_deref().filter(|sha| valid_sha(sha)) else {
            continue;
        };
        let task = task_label(task);
        let worktree = worktrees[worktree_id];
        for (is_test, kind) in [(true, "test"), (false, "build")] {
            if !runs.iter().any(|run| {
                run.task_uuid == snapshot.task_uuid
                    && run.worktree_id == worktree_id
                    && run.is_test == is_test
                    && run.source_sha == sha
                    && run.log_id.is_some()
                    && run.result().1.is_none()
            }) {
                fragment.line(
                    "D",
                    EntryKind::Gap,
                    format!("{task}, worktree {worktree}, observed HEAD {sha}. Local {kind} outcome for this SHA is unavailable."),
                    vec![format!("event:{}", snapshot.event_id), format!("evidence:{}", snapshot.event_id)],
                    cutoff,
                );
            }
        }
    }

    for task in tasks {
        let label = task_label(&task);
        if !heads.keys().any(|(id, _)| *id == task) {
            fragment.line(
                "C",
                EntryKind::Gap,
                format!("{label} has no attributable local Git observation at this cutoff."),
                vec![],
                cutoff,
            );
        }
        for (is_test, kind) in [(true, "test"), (false, "build")] {
            if !runs
                .iter()
                .any(|run| run.task_uuid == task && run.is_test == is_test)
            {
                fragment.line(
                    "D",
                    EntryKind::Gap,
                    format!("{label} has no source-versioned local {kind} receipt at this cutoff."),
                    vec![],
                    cutoff,
                );
            }
        }
    }
    Ok(fragment)
}

fn check_limit<T>(rows: &[T], limit: i64) -> Result<(), ReportError> {
    if rows.len() as i64 > limit {
        return Err(ReportError::Limit);
    }
    Ok(())
}

fn checked_id(id: String) -> Result<String, ReportError> {
    if !is_uuid(&id) {
        return Err(ReportError::Database);
    }
    Ok(id)
}

fn add_event(fragment: &mut Fragment, id: &str, label: &str) -> String {
    let source_id = format!("event:{id}");
    fragment.sources.push(Source {
        id: source_id.clone(),
        kind: "event".into(),
        label: label.into(),
    });
    source_id
}

fn add_evidence(fragment: &mut Fragment, id: &str, kind: &str, label: &str) -> String {
    let source_id = format!("evidence:{id}");
    fragment.sources.push(Source {
        id: source_id.clone(),
        kind: kind.into(),
        label: label.into(),
    });
    fragment.evidence_ids.push(id.into());
    source_id
}

fn task_label(task: &str) -> String {
    if is_uuid(task) {
        format!("Task {task}")
    } else {
        "Assigned task".into()
    }
}

fn valid_sha(sha: &str) -> bool {
    matches!(sha.len(), 40 | 64)
        && sha
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && sha.bytes().any(|b| b != b'0')
}

fn display_time(value: Option<&str>) -> &str {
    value
        .filter(|s| {
            let b = s.as_bytes();
            (20..=30).contains(&b.len())
                && b.last() == Some(&b'Z')
                && b[..b.len() - 1].iter().enumerate().all(|(i, &c)| match i {
                    4 | 7 => c == b'-',
                    10 => c == b'T',
                    13 | 16 => c == b':',
                    19 => c == b'.' && b.len() > 21,
                    _ => c.is_ascii_digit(),
                })
        })
        .unwrap_or("unknown time")
}

fn public_relative(value: &str) -> bool {
    public_text(value, 512)
        && !value.contains([':', '"', '<', '>', '|', '?', '*'])
        && value.split('/').all(|part| {
            let lower = part.to_ascii_lowercase();
            !part.is_empty()
                && !part.ends_with(['.', ' '])
                && !lower.starts_with(".env")
                && !matches!(
                    lower.as_str(),
                    ".git"
                        | ".ssh"
                        | ".aws"
                        | ".netrc"
                        | ".npmrc"
                        | "private"
                        | "secrets"
                        | "credentials"
                        | "assets"
                        | "backups"
                        | "logs"
                )
                && ![
                    "credential",
                    "password",
                    "secret",
                    "token",
                    "private_key",
                    "private-key",
                ]
                .iter()
                .any(|s| lower.contains(s))
                && ![
                    ".db", ".sqlite", ".sqlite3", ".log", ".pem", ".key", ".pfx", ".p12",
                ]
                .iter()
                .any(|s| lower.ends_with(s))
        })
}

fn change_class(path: &str) -> usize {
    let path = path.to_ascii_lowercase();
    let ext = path.rsplit_once('.').map_or("", |(_, ext)| ext);
    if ext == "sql" {
        0
    } else if path.starts_with("docs/") || matches!(ext, "md" | "mdx" | "rst" | "adoc") {
        1
    } else if matches!(
        ext,
        "rs" | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "py"
            | "ps1"
            | "sh"
            | "css"
            | "html"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
    ) {
        2
    } else {
        3
    }
}

fn add_snapshot(
    fragment: &mut Fragment,
    git: &GitSnapshot,
    latest_for_worktree: bool,
    worktree: usize,
    files: &[(String, String)],
    cutoff: i64,
) {
    let event = add_event(
        fragment,
        &git.event_id,
        "DDP-05 local Git observation event",
    );
    let evidence = add_evidence(
        fragment,
        &git.event_id,
        "git_snapshot",
        "Observed local Git snapshot",
    );
    let sources = vec![event, evidence];
    let task = task_label(&git.task_uuid);
    let timing = if latest_for_worktree {
        "latest scoped observation"
    } else {
        "earlier scoped observation"
    };
    let branch = match (git.detached, git.branch.as_deref()) {
        (true, None) => "detached HEAD".into(),
        (false, Some(branch)) if public_relative(branch) => format!("branch {branch}"),
        _ => "branch unavailable in the public projection".into(),
    };
    let sha = git
        .head_sha
        .as_deref()
        .filter(|v| valid_sha(v))
        .unwrap_or("unknown");
    let state = if git.clean {
        "clean within the collector scope"
    } else {
        "changes recorded within the collector scope"
    };
    fragment.line(
        "C", EntryKind::Fact,
        format!("{task}, worktree {worktree}, {timing}. HEAD {sha}, {branch}, {state}. Non-atomic capture from {} to {}.", display_time(Some(&git.started_at)), display_time(Some(&git.finished_at))),
        sources.clone(), cutoff,
    );

    if git.file_count != files.len() as i64 || git.clean != files.is_empty() {
        fragment.line("F", EntryKind::Gap, format!("{task}, worktree {worktree}: local file rows do not reconcile with the committed observation. File inventory is unavailable for this capture."), sources, cutoff);
        return;
    }

    let (mut staged, mut unstaged, mut untracked, mut conflicts, mut withheld) = (0, 0, 0, 0, 0);
    let mut classes = [0; 4];
    for (path, status) in files {
        let state = match status.as_str() {
            "??" => {
                untracked += 1;
                "untracked"
            }
            "DD" | "AU" | "UD" | "UA" | "DU" | "AA" | "UU" => {
                conflicts += 1;
                "unmerged"
            }
            _ if status.len() == 2 && status.as_bytes().iter().all(|b| b" MADTC".contains(b)) => {
                match status.as_bytes() {
                    [b' ', b' '] => {
                        withheld += 1;
                        continue;
                    }
                    [b' ', _] => {
                        unstaged += 1;
                        "unstaged"
                    }
                    [_, b' '] => {
                        staged += 1;
                        "staged"
                    }
                    _ => {
                        staged += 1;
                        unstaged += 1;
                        "staged and unstaged"
                    }
                }
            }
            _ => {
                withheld += 1;
                continue;
            }
        };
        if !public_relative(path) {
            withheld += 1;
            continue;
        }
        classes[change_class(path)] += 1;
        fragment.line(
            "C",
            EntryKind::Fact,
            format!("Worktree {worktree} observed {path} [{status}, {state}]."),
            sources.clone(),
            cutoff,
        );
    }
    if !files.is_empty() {
        fragment.line("C", EntryKind::Fact, format!("Worktree {worktree} recorded {} changes, with {staged} staged, {unstaged} unstaged, {untracked} untracked and {conflicts} unmerged entries. An entry can be both staged and unstaged.", files.len()), sources.clone(), cutoff);
    }
    if latest_for_worktree && classes.iter().any(|count| *count > 0) {
        let [database, docs, code, other] = classes;
        fragment.line("B", EntryKind::Fact, format!("{task}, worktree {worktree}: local working-tree observations include {database} SQL, {docs} documentation, {code} source or configuration and {other} other change entries. Delivery status requires separate evidence."), sources.clone(), cutoff);
    }
    if withheld > 0 {
        fragment.line("F", EntryKind::Gap, format!("{task}, worktree {worktree}: {withheld} observed file entries cannot be displayed in the public report."), sources.clone(), cutoff);
    }
    if latest_for_worktree && conflicts > 0 {
        fragment.line("F", EntryKind::Fact, format!("{task}, worktree {worktree}: the latest Git observation contains {conflicts} unmerged entries."), sources.clone(), cutoff);
        fragment.line("G", EntryKind::Suggestion, format!("Inspect the unmerged entries on worktree {worktree} before using its changes as delivery evidence."), sources, cutoff);
    }
}

struct Run {
    event_id: String,
    event_type: String,
    task_uuid: String,
    worktree_id: String,
    is_test: bool,
    source_sha: String,
    started_at: String,
    finished_at: String,
    exit_code: i64,
    total: Option<i64>,
    failed: Option<i64>,
    skipped: Option<i64>,
    receipt_id: Option<String>,
    log_id: Option<String>,
    command: &'static str,
}

impl Run {
    fn from_row(row: &SqliteRow) -> Result<Self, ReportError> {
        Ok(Self {
            event_id: checked_id(row.try_get("event_id")?)?,
            event_type: row.try_get("event_type")?,
            task_uuid: row.try_get("task_uuid")?,
            worktree_id: row.try_get("worktree_id")?,
            is_test: row.try_get("is_test")?,
            source_sha: row.try_get("source_sha")?,
            started_at: row.try_get("started_at")?,
            finished_at: row.try_get("finished_at")?,
            exit_code: row.try_get("exit_code")?,
            total: row.try_get("total_count")?,
            failed: row.try_get("failed_count")?,
            skipped: row.try_get("skipped_count")?,
            receipt_id: row.try_get("receipt_id")?,
            log_id: row.try_get("log_id")?,
            command: command_label(
                row.try_get::<Option<&str>, _>("executable")?
                    .unwrap_or_default(),
                row.try_get::<Option<&str>, _>("argument_one")?
                    .unwrap_or_default(),
                row.try_get::<Option<&str>, _>("argument_two")?
                    .unwrap_or_default(),
            ),
        })
    }

    fn kind(&self) -> &'static str {
        if self.is_test { "test" } else { "build" }
    }

    fn result(&self) -> (&'static str, Option<&'static str>) {
        match (
            self.receipt_id.is_some(),
            self.log_id.is_some(),
            self.event_type.as_str(),
        ) {
            (false, _, _) => ("unknown", Some("command receipt evidence is unavailable")),
            (_, _, "test.failed" | "build.failed") if self.exit_code != 0 => {
                ("reported failure", None)
            }
            (_, false, _) => ("unknown", Some("hash-verified log evidence is unavailable")),
            (_, true, "build.succeeded") if self.exit_code == 0 => {
                ("reported build success for the recorded SHA", None)
            }
            (_, true, "test.succeeded")
                if self.exit_code == 0
                    && self.failed == Some(0)
                    && self
                        .total
                        .zip(self.skipped)
                        .is_some_and(|(total, skipped)| total > skipped) =>
            {
                ("reported test success for the recorded SHA", None)
            }
            (_, true, "project.updated")
                if self.is_test
                    && self.exit_code == 0
                    && self.total.is_some()
                    && self.total == self.skipped =>
            {
                (
                    "receipt reports zero executed tests",
                    Some("the receipt reports zero executed tests"),
                )
            }
            (_, true, "project.updated") if self.is_test && self.exit_code == 0 => (
                "unknown",
                Some("the test receipt gives no count of tests executed"),
            ),
            _ => (
                "unknown",
                Some("the run data and committed result do not reconcile"),
            ),
        }
    }
}

// Return literals only. Names outside the approved vocabulary and all
// positional values remain private, including paths to installed toolchains.
fn command_label(executable: &str, one: &str, two: &str) -> &'static str {
    let name = executable
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let tool = name
        .strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".cmd"))
        .unwrap_or(&name);
    match (tool, one, two) {
        ("cargo", "test", _) => "cargo test",
        ("cargo", "build", _) => "cargo build",
        ("cargo", "check", _) => "cargo check",
        ("cargo", "clippy", _) => "cargo clippy",
        ("cargo", "nextest", "run") => "cargo nextest run",
        ("cargo", _, _) => "cargo",
        ("rustc", _, _) => "rustc",
        ("npm", "test", _) | ("npm", "run", "test") => "npm test",
        ("npm", "run", "build") => "npm run build",
        ("pnpm", "test", _) | ("pnpm", "run", "test") => "pnpm test",
        ("pnpm", "build", _) | ("pnpm", "run", "build") => "pnpm run build",
        ("yarn", "test", _) => "yarn test",
        ("yarn", "build", _) => "yarn build",
        ("node", _, _) => "node",
        ("vitest", _, _) => "vitest",
        ("pytest", _, _) => "pytest",
        ("python" | "python3", "-m", "pytest") => "python -m pytest",
        ("python" | "python3", "-m", "unittest") => "python -m unittest",
        ("dotnet", "test", _) => "dotnet test",
        ("dotnet", "build", _) => "dotnet build",
        ("go", "test", _) => "go test",
        ("go", "build", _) => "go build",
        ("cmake", "--build", _) => "cmake --build",
        ("ctest", _, _) => "ctest",
        ("msbuild", _, _) => "msbuild",
        _ => "withheld command executable",
    }
}

fn count_text(count: Option<i64>) -> String {
    count.map_or_else(|| "unknown".into(), |n| n.to_string())
}

fn add_run(
    fragment: &mut Fragment,
    run: &Run,
    head: Option<&GitSnapshot>,
    worktree: usize,
    cutoff: i64,
) {
    let mut sources = vec![add_event(fragment, &run.event_id, "DDP-05 local run event")];
    if let Some(id) = &run.receipt_id {
        sources.push(add_evidence(
            fragment,
            id,
            "run_receipt",
            "Reported local command and result",
        ));
    }
    if let Some(id) = &run.log_id {
        sources.push(add_evidence(
            fragment,
            id,
            "run_log",
            "Local log hash verified at collection",
        ));
    }

    let sha = if valid_sha(&run.source_sha) {
        run.source_sha.as_str()
    } else {
        "unknown"
    };
    let head_sha = head
        .and_then(|g| g.head_sha.as_deref())
        .filter(|v| valid_sha(v));
    if let Some(git) = head {
        sources.push(format!("event:{}", git.event_id));
        sources.push(format!("evidence:{}", git.event_id));
    }
    let (relation, head_gap) = match (sha, head_sha) {
        ("unknown", _) => (
            "Source SHA unavailable.".into(),
            Some("The source SHA is unavailable."),
        ),
        (sha, Some(head)) if sha == head => (
            "Source SHA matches the latest observed HEAD for this task and worktree.".into(),
            None,
        ),
        (_, Some(head)) => (
            format!(
                "The latest observed HEAD for this task and worktree is {head}. The receipt applies to a different SHA."
            ),
            Some("This receipt applies to a different SHA from the latest scoped HEAD."),
        ),
        _ => (
            "HEAD comparison unknown for this task and worktree.".into(),
            Some("A comparable local HEAD observation is unavailable for this task and worktree."),
        ),
    };

    let (result, result_gap) = if sha == "unknown" {
        ("unknown", Some("the receipt lacks a valid source SHA"))
    } else {
        run.result()
    };
    let log = if run.log_id.is_some() {
        "verified hash at collection"
    } else {
        "unavailable"
    };
    let task = task_label(&run.task_uuid);
    let kind = run.kind();
    let command = run.command;
    let counts = if run.is_test {
        format!(
            " Reported counts are {} total, {} failed and {} skipped.",
            count_text(run.total),
            count_text(run.failed),
            count_text(run.skipped)
        )
    } else {
        String::new()
    };
    fragment.line(
        "D", EntryKind::Declaration,
        format!("{task}, worktree {worktree}, local {kind} (development). Recorded SHA {sha}. Reported command family {command}, exit code {}. Run receipt dates {} to {}. Outcome {result}. Log evidence {log}.{counts} {relation}", run.exit_code, display_time(Some(&run.started_at)), display_time(Some(&run.finished_at))),
        sources.clone(), cutoff,
    );
    if let Some(reason) = result_gap {
        fragment.line(
            "F",
            EntryKind::Gap,
            format!("{task}, worktree {worktree}, local {kind} outcome unknown because {reason}."),
            sources.clone(),
            cutoff,
        );
    } else if run.log_id.is_none() {
        fragment.line("F", EntryKind::Gap, format!("{task}, worktree {worktree}, local {kind} reported a failure and its hash-verified log evidence is unavailable."), sources.clone(), cutoff);
    }
    if let Some(reason) = head_gap {
        fragment.line(
            "F",
            EntryKind::Gap,
            format!("{task}, worktree {worktree}, local {kind}. {reason}"),
            sources,
            cutoff,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sqlx::Connection;

    const TASK: &str = "63000000-0000-4000-8000-000000000000";
    const NOW: &str = "2026-11-18T04:00:00.000Z";
    const OLD: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const NEW: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn id(n: u8) -> String {
        format!("61000000-0000-4000-8000-{n:012}")
    }

    async fn fixture() -> SqliteConnection {
        let mut db = SqliteConnection::connect("sqlite::memory:").await.unwrap();
        sqlx::raw_sql(include_str!("../../migrations/0001_round.sql"))
            .execute(&mut db)
            .await
            .unwrap();
        sqlx::raw_sql("
            PRAGMA foreign_keys=ON;
            INSERT INTO projects(project_id,repository_id,name) VALUES ('p','repo','Synthetic');
            INSERT INTO event_sources(project_id,source_id,principal_id,source_kind)
                VALUES ('p','source','operator','operator');
            INSERT INTO development_sessions(project_id,session_id,session_number,initiator)
                VALUES ('p','round',1,'operator'), ('p','other',2,'operator');
            INSERT INTO worktree_registry VALUES ('p','w1','private locator'), ('p','w2','another locator');
        ").execute(&mut db).await.unwrap();
        sqlx::query(
            "INSERT INTO development_tasks(project_id,task_uuid,task_id,title,initial_status)
            VALUES ('p',?,'DDP-07','Synthetic','ready')",
        )
        .bind(TASK)
        .execute(&mut db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO development_session_tasks VALUES ('p','round',?), ('p','other',?)",
        )
        .bind(TASK)
        .bind(TASK)
        .execute(&mut db)
        .await
        .unwrap();
        db
    }

    async fn event(
        db: &mut SqliteConnection,
        event_id: &str,
        session: &str,
        kind: &str,
        payload: serde_json::Value,
    ) -> i64 {
        sqlx::query_scalar("INSERT INTO development_events (
                event_id,project_id,source_id,principal_id,event_type,schema_version,idempotency_key,
                canonical_hash,task_uuid,development_session_id,occurred_at,payload_json
            ) VALUES (?,'p','source','operator',?,1,?,zeroblob(32),?,?,?,?) RETURNING sequence_number")
            .bind(event_id).bind(kind).bind(format!("local:{kind}:{event_id}")).bind(TASK)
            .bind(session).bind(NOW).bind(payload.to_string()).fetch_one(db).await.unwrap()
    }

    async fn git(
        db: &mut SqliteConnection,
        n: u8,
        session: &str,
        worktree: &str,
        sha: &str,
        files: &[(&str, &str)],
    ) -> i64 {
        let snapshot_id = id(n);
        sqlx::query("INSERT INTO git_snapshots VALUES ('p',?,?,?,'codex/report',0,?,?,?,0)")
            .bind(&snapshot_id)
            .bind(worktree)
            .bind(sha)
            .bind(files.is_empty())
            .bind(NOW)
            .bind(NOW)
            .execute(&mut *db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO evidence (project_id,evidence_id,kind,source_id,principal_id,trust_level,content_hash,captured_at)
                VALUES ('p',?,'git_snapshot','source','operator','observed',zeroblob(32),?)")
            .bind(&snapshot_id).bind(NOW).execute(&mut *db).await.unwrap();
        for (index, (path, status)) in files.iter().enumerate() {
            sqlx::query("INSERT INTO file_changes VALUES ('p',?,?,?,?,?,'registered_git_paths_with_sensitive_exclusions')")
                .bind(format!("{snapshot_id}:{index}")).bind(&snapshot_id).bind(TASK).bind(path).bind(status)
                .execute(&mut *db).await.unwrap();
        }
        event(db, &snapshot_id, session, "project.updated", json!({
            "git_snapshot_id": snapshot_id, "worktree_id": worktree, "file_change_count": files.len(), "snapshot_atomic": false,
        })).await
    }

    async fn test_run(db: &mut SqliteConnection, n: u8, worktree: &str, measured: bool) -> i64 {
        let run_id = id(n);
        let log_id = format!("{run_id}:log");
        sqlx::query("INSERT INTO evidence (project_id,evidence_id,kind,source_id,principal_id,trust_level,content_hash,captured_at,command_arguments_json,exit_code)
                      VALUES ('p',?,'run_receipt','source','operator','reported',zeroblob(32),?,?,0)")
            .bind(&run_id).bind(NOW).bind(json!([r"C:\Users\private\cargo.exe", "test", "private-positional-argument"]).to_string())
            .execute(&mut *db).await.unwrap();
        sqlx::query("INSERT INTO evidence (project_id,evidence_id,kind,source_id,principal_id,trust_level,content_hash,captured_at)
                      VALUES ('p',?,'run_log','source','operator','hash_verified',zeroblob(32),?)")
            .bind(&log_id).bind(NOW).execute(&mut *db).await.unwrap();
        sqlx::query(
            "INSERT INTO test_runs VALUES ('p',?,?, 'round',?,'development',?,?,?,0,?,?,?,?,'1')",
        )
        .bind(&run_id)
        .bind(TASK)
        .bind(OLD)
        .bind(NOW)
        .bind(NOW)
        .bind(&run_id)
        .bind(&log_id)
        .bind(measured.then_some(3))
        .bind(measured.then_some(0))
        .bind(measured.then_some(1))
        .execute(&mut *db)
        .await
        .unwrap();
        event(db, &run_id, "round", if measured { "test.succeeded" } else { "project.updated" }, json!({
            "run_id": run_id, "worktree_id": worktree, "source_sha": OLD, "environment": "development", "exit_code": 0,
        })).await
    }

    #[tokio::test]
    async fn local_results_reconcile_by_task_worktree_and_revision_cutoff() {
        let mut db = fixture().await;
        git(
            &mut db,
            1,
            "round",
            "w1",
            OLD,
            &[("docs/中文.md", "M "), ("db/migration.sql", " M")],
        )
        .await;
        git(&mut db, 2, "round", "w2", OLD, &[]).await;
        test_run(&mut db, 3, "w1", true).await;
        test_run(&mut db, 4, "w2", true).await;
        let first_cutoff = test_run(&mut db, 5, "w2", false).await;
        git(
            &mut db,
            6,
            "round",
            "w1",
            NEW,
            &[("src/lib.rs", "MM"), (r"C:\private\hidden.txt", "??")],
        )
        .await;
        let second_cutoff = git(&mut db, 7, "other", "w2", NEW, &[]).await;

        let first = collect(&mut db, "p", "round", first_cutoff).await.unwrap();
        let second = collect(&mut db, "p", "round", second_cutoff).await.unwrap();
        let heads = git_heads(&mut db, "p", "round", second_cutoff)
            .await
            .unwrap();
        assert_eq!(
            heads
                .iter()
                .map(|head| head.head_sha.as_str())
                .collect::<Vec<_>>(),
            [NEW, OLD]
        );
        assert!(heads.iter().all(|head| head.task_uuid == TASK));
        assert_eq!(heads[0].event_id, id(6));

        let run_text = |fragment: &Fragment, n| {
            let source_id = format!("evidence:{}", id(n));
            fragment
                .entries
                .iter()
                .find(|(section, entry)| section == "D" && entry.source_ids.contains(&source_id))
                .unwrap()
                .1
                .text
                .clone()
        };
        assert!(run_text(&first, 3).contains("matches the latest observed HEAD"));
        assert!(run_text(&second, 3).contains("applies to a different SHA"));
        assert!(run_text(&second, 4).contains("matches the latest observed HEAD"));
        assert!(run_text(&second, 4).contains("3 total, 0 failed and 1 skipped"));
        assert!(run_text(&second, 4).contains("cargo test"));
        assert!(run_text(&second, 5).contains("Outcome unknown"));
        assert!(run_text(&second, 5).contains("unknown total, unknown failed and unknown skipped"));
        assert!(second.entries.iter().any(|(section, entry)| {
            section == "D"
                && matches!(entry.kind, EntryKind::Gap)
                && entry.text.contains(NEW)
                && entry.text.contains("Local test outcome")
        }));
        assert!(!first.evidence_ids.contains(&id(6)));
        assert!(!second.evidence_ids.contains(&id(7)));
        assert!(second.evidence_ids.contains(&format!("{}:log", id(3))));

        let all_text = second
            .entries
            .iter()
            .map(|(_, entry)| entry.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(all_text.contains("docs/中文.md [M , staged]"));
        assert!(all_text.contains("db/migration.sql [ M, unstaged]"));
        assert!(all_text.contains("src/lib.rs [MM, staged and unstaged]"));
        assert!(!all_text.contains("private"));
        for (_, entry) in &second.entries {
            assert_eq!(entry.cutoff_sequence, second_cutoff.to_string());
            assert!(
                entry
                    .source_ids
                    .iter()
                    .all(|id| second.sources.iter().any(|source| source.id == *id))
            );
        }
        for raw in &second.evidence_ids {
            assert!(
                second
                    .sources
                    .iter()
                    .any(|source| source.id == format!("evidence:{raw}"))
            );
        }
    }
}
