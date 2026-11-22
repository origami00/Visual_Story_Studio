//! Local facts are appended only while the registered authority is held by a
//! BEGIN IMMEDIATE transaction. Private locators and argv never enter events.
use super::{
    LocalBinding,
    git::GitObservation,
    receipt::{RunKind, RunReceipt},
};
use crate::store::RoundStore;
use sha2::{Digest, Sha256};
use sqlx::{Connection, SqliteConnection};
use thiserror::Error;

#[derive(Debug, Error)]
pub(crate) enum PersistError {
    #[error("local collector scope is not authorized")]
    Forbidden,
    #[error("local collector identity conflicts with an existing fact")]
    Conflict,
    #[error("local collector fact is invalid")]
    Invalid,
    #[error("local collector database operation failed")]
    Database,
}
impl From<sqlx::Error> for PersistError {
    fn from(_: sqlx::Error) -> Self {
        Self::Database
    }
}

async fn operator(db: &mut SqliteConnection, b: &LocalBinding) -> Result<(), PersistError> {
    let allowed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1
            FROM projects p
            JOIN event_sources s
            ON s.project_id=p.project_id
            JOIN development_tasks t
            ON t.project_id=p.project_id
            JOIN development_session_tasks st
            ON st.project_id=t.project_id
            AND st.task_uuid=t.task_uuid
            JOIN development_sessions ds
            ON ds.project_id=st.project_id
            AND ds.session_id=st.development_session_id
            WHERE p.project_id=?
            AND p.archived_at IS NULL
            AND s.source_id=?
            AND s.principal_id=?
            AND s.source_kind='operator'
            AND s.enabled=1
            AND t.task_uuid=?
            AND t.archived_at IS NULL
            AND st.development_session_id=?)",
    )
    .bind(&b.project_id)
    .bind(&b.source_id)
    .bind(&b.principal_id)
    .bind(&b.task_uuid)
    .bind(&b.development_session_id)
    .fetch_one(db)
    .await?;
    if !allowed {
        return Err(PersistError::Forbidden);
    }
    Ok(())
}
pub(crate) async fn check_operator(
    store: &mut RoundStore,
    b: &LocalBinding,
) -> Result<(), PersistError> {
    let mut tx = store.connection.begin_with("BEGIN IMMEDIATE").await?;
    operator(&mut tx, b).await?;
    tx.commit().await?;
    Ok(())
}
pub(crate) async fn register_worktree(
    store: &mut RoundStore,
    b: &LocalBinding,
    locator: &str,
) -> Result<(), PersistError> {
    if b.worktree_id.is_empty() || locator.is_empty() {
        return Err(PersistError::Invalid);
    }
    let mut tx = store.connection.begin_with("BEGIN IMMEDIATE").await?;
    operator(&mut tx, b).await?;
    let prior: Option<String> = sqlx::query_scalar(
        "SELECT controlled_locator FROM worktree_registry WHERE project_id=? AND worktree_id=?",
    )
    .bind(&b.project_id)
    .bind(&b.worktree_id)
    .fetch_optional(&mut *tx)
    .await?;
    match prior {
        Some(value) if value != locator => return Err(PersistError::Conflict),
        Some(_) => {}
        None => {
            sqlx::query("INSERT INTO worktree_registry(project_id,worktree_id,controlled_locator) VALUES(?,?,?)")
        .bind(&b.project_id)
        .bind(&b.worktree_id)
        .bind(locator)
        .execute(&mut *tx)
        .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

async fn scope(db: &mut SqliteConnection, b: &LocalBinding) -> Result<String, PersistError> {
    let locator: Option<String> = sqlx::query_scalar(
        "SELECT w.controlled_locator
            FROM worktree_registry w
            JOIN projects p
            ON p.project_id=w.project_id
            JOIN event_sources s
            ON s.project_id=p.project_id
            JOIN development_tasks t
            ON t.project_id=p.project_id
            JOIN development_session_tasks st
            ON st.project_id=t.project_id
            AND st.task_uuid=t.task_uuid
            JOIN development_sessions ds
            ON ds.project_id=st.project_id
            AND ds.session_id=st.development_session_id
            WHERE w.project_id=?
            AND w.worktree_id=?
            AND s.source_id=?
            AND s.principal_id=?
            AND s.enabled=1
            AND s.source_kind='operator'
            AND p.archived_at IS NULL
            AND t.task_uuid=?
            AND t.archived_at IS NULL
            AND st.development_session_id=?",
    )
    .bind(&b.project_id)
    .bind(&b.worktree_id)
    .bind(&b.source_id)
    .bind(&b.principal_id)
    .bind(&b.task_uuid)
    .bind(&b.development_session_id)
    .fetch_optional(db)
    .await?;
    locator.ok_or(PersistError::Forbidden)
}
pub(crate) async fn registered_locator(
    store: &mut RoundStore,
    b: &LocalBinding,
) -> Result<String, PersistError> {
    let mut tx = store.connection.begin_with("BEGIN IMMEDIATE").await?;
    let locator = scope(&mut tx, b).await?;
    tx.commit().await?;
    Ok(locator)
}
fn hash(
    b: &LocalBinding,
    locator: &str,
    value: serde_json::Value,
) -> Result<Vec<u8>, PersistError> {
    let bytes = serde_json::to_vec(&serde_json::json!([
        1,
        b.project_id,
        b.source_id,
        b.principal_id,
        b.development_session_id,
        b.task_uuid,
        b.worktree_id,
        locator,
        value
    ]))
    .map_err(|_| PersistError::Invalid)?;
    Ok(Sha256::digest(bytes).to_vec())
}
async fn prior(
    db: &mut SqliteConnection,
    b: &LocalBinding,
    id: &str,
    hash: &[u8],
) -> Result<bool, PersistError> {
    let stored: Option<(String, String, Vec<u8>)>=sqlx::query_as("SELECT source_id,principal_id,content_hash FROM evidence WHERE project_id=? AND evidence_id=?")
        .bind(&b.project_id)
        .bind(id)
        .fetch_optional(db)
        .await?;
    match stored {
        None => Ok(false),
        Some((s, p, h)) if s == b.source_id && p == b.principal_id && h == hash => Ok(true),
        Some(_) => Err(PersistError::Conflict),
    }
}
struct EvidenceRecord<'a> {
    id: &'a str,
    kind: &'a str,
    trust_level: &'a str,
    hash: &'a [u8],
    at: &'a str,
    command: Option<String>,
    exit: Option<i32>,
    locator: &'a str,
}
async fn evidence(
    db: &mut SqliteConnection,
    b: &LocalBinding,
    record: EvidenceRecord<'_>,
) -> Result<(), PersistError> {
    sqlx::query(
        "INSERT INTO evidence(
        project_id,evidence_id,kind,source_id,principal_id,trust_level,
        content_hash,captured_at,command_arguments_json,exit_code,controlled_locator)
        VALUES(?,?,?,?,?,?,?,?,?,?,?)",
    )
    .bind(&b.project_id)
    .bind(record.id)
    .bind(record.kind)
    .bind(&b.source_id)
    .bind(&b.principal_id)
    .bind(record.trust_level)
    .bind(record.hash)
    .bind(record.at)
    .bind(record.command)
    .bind(record.exit)
    .bind(scope_seal(b, record.locator))
    .execute(db)
    .await?;
    Ok(())
}
async fn event(
    db: &mut SqliteConnection,
    b: &LocalBinding,
    id: &str,
    kind: &str,
    hash: &[u8],
    at: &str,
    payload: serde_json::Value,
) -> Result<(), PersistError> {
    // UUID fact IDs are globally stable; the namespaced key also prevents a
    // receipt from silently colliding with a capture from the same source.
    sqlx::query("INSERT INTO development_events(event_id,project_id,source_id,principal_id,event_type,schema_version,idempotency_key,canonical_hash,task_uuid,development_session_id,occurred_at,payload_json) VALUES(?,?,?,?,?,1,?,?,?,?,?,?)")
        .bind(id)
        .bind(&b.project_id)
        .bind(&b.source_id)
        .bind(&b.principal_id)
        .bind(kind)
        .bind(format!("local:{kind}:{id}"))
        .bind(hash)
        .bind(&b.task_uuid)
        .bind(&b.development_session_id)
        .bind(at)
        .bind(payload.to_string())
        .execute(db)
        .await?;
    Ok(())
}

pub(crate) async fn save_observation(
    store: &mut RoundStore,
    b: &LocalBinding,
    locator: &str,
    snapshot_id: &str,
    started: &str,
    finished: &str,
    obs: &GitObservation,
) -> Result<(), PersistError> {
    let mut tx = store.connection.begin_with("BEGIN IMMEDIATE").await?;
    if scope(&mut tx, b).await? != locator {
        return Err(PersistError::Forbidden);
    }
    if !crate::store::is_uuid(snapshot_id) || started.is_empty() || finished.is_empty() {
        return Err(PersistError::Invalid);
    }
    let content = hash(
        b,
        locator,
        serde_json::json!(["git", snapshot_id, started, finished, obs]),
    )?;
    if prior(&mut tx, b, snapshot_id, &content).await? {
        tx.commit().await?;
        return Ok(());
    }
    type PreviousSnapshot = (String, Option<String>, Option<String>);
    let previous: Option<PreviousSnapshot> = sqlx::query_as("SELECT git_snapshot_id,head_sha,branch FROM git_snapshots WHERE project_id=? AND worktree_id=? ORDER BY rowid DESC LIMIT 1")
        .bind(&b.project_id)
        .bind(&b.worktree_id)
        .fetch_optional(&mut *tx)
        .await?;
    let changed = if let Some((id, head, branch)) = previous {
        let old: Vec<(String,String)> = sqlx::query_as("SELECT relative_path,git_status FROM file_changes WHERE project_id=? AND git_snapshot_id=? ORDER BY relative_path,git_status")
            .bind(&b.project_id)
        .bind(id)
        .fetch_all(&mut *tx)
        .await?;
        let mut current: Vec<(String, String)> = obs
            .changes
            .iter()
            .map(|c| (c.relative_path.clone(), c.git_status.clone()))
            .collect();
        current.sort();
        head.as_deref() != Some(obs.head_sha.as_str()) || branch != obs.branch || old != current
    } else {
        false
    };
    evidence(
        &mut tx,
        b,
        EvidenceRecord {
            id: snapshot_id,
            kind: "git_snapshot",
            trust_level: "observed",
            hash: &content,
            at: finished,
            command: None,
            exit: None,
            locator,
        },
    )
    .await?;
    sqlx::query("INSERT INTO git_snapshots(project_id,git_snapshot_id,worktree_id,head_sha,branch,detached,clean,capture_started_at,capture_finished_at,snapshot_atomic) VALUES(?,?,?,?,?,?,?,?,?,0)")
        .bind(&b.project_id)
        .bind(snapshot_id)
        .bind(&b.worktree_id)
        .bind(&obs.head_sha)
        .bind(&obs.branch)
        .bind(obs.branch.is_none())
        .bind(obs.changes.is_empty())
        .bind(started)
        .bind(finished)
        .execute(&mut *tx)
        .await?;
    for (index, change) in obs.changes.iter().enumerate() {
        sqlx::query(
            "INSERT INTO file_changes(
                project_id,file_change_id,git_snapshot_id,task_uuid,relative_path,git_status,observation_scope)
             VALUES(?,?,?,?,?,?,'registered_git_paths_with_sensitive_exclusions')",
        )
        .bind(&b.project_id)
        .bind(format!("{snapshot_id}:{index}"))
        .bind(snapshot_id)
        .bind(&b.task_uuid)
        .bind(&change.relative_path)
        .bind(&change.git_status)
        .execute(&mut *tx)
        .await?;
    }
    // Every new evidence row changes the project snapshot. Only an observed
    // difference from a prior capture is a Git working-tree change.
    event(
        &mut tx,
        b,
        snapshot_id,
        if changed {
            "git.working_tree_changed"
        } else {
            "project.updated"
        },
        &content,
        finished,
        serde_json::json!({
            "git_snapshot_id": snapshot_id,
            "worktree_id": b.worktree_id,
            "snapshot_atomic": false,
            "file_change_count": obs.changes.len()
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn save_receipt(
    store: &mut RoundStore,
    b: &LocalBinding,
    locator: &str,
    r: &RunReceipt,
) -> Result<(), PersistError> {
    let mut tx = store.connection.begin_with("BEGIN IMMEDIATE").await?;
    if scope(&mut tx, b).await? != locator {
        return Err(PersistError::Forbidden);
    }
    let environment: String =
        sqlx::query_scalar("SELECT environment FROM storage_identity WHERE singleton=1")
            .fetch_one(&mut *tx)
            .await?;
    if r.project_id != b.project_id
        || r.worktree_id != b.worktree_id
        || r.source_id != b.source_id
        || r.development_session_id != b.development_session_id
        || r.task_uuid != b.task_uuid
        || r.environment != environment
    {
        return Err(PersistError::Forbidden);
    }
    if !crate::store::is_uuid(&r.run_id)
        || r.schema_version != 1
        || r.command.is_empty()
        || r.started_at.is_empty()
        || r.finished_at.is_empty()
    {
        return Err(PersistError::Invalid);
    }
    let content = hash(
        b,
        locator,
        serde_json::to_value(r).map_err(|_| PersistError::Invalid)?,
    )?;
    if prior(&mut tx, b, &r.run_id, &content).await? {
        tx.commit().await?;
        return Ok(());
    }
    let command = serde_json::to_string(&r.command).map_err(|_| PersistError::Invalid)?;
    evidence(
        &mut tx,
        b,
        EvidenceRecord {
            id: &r.run_id,
            kind: "run_receipt",
            trust_level: "reported",
            hash: &content,
            at: &r.finished_at,
            command: Some(command),
            exit: Some(r.exit_code),
            locator,
        },
    )
    .await?;
    let log_id = format!("{}:log", r.run_id);
    let log_hash = hex::decode(&r.log_sha256).map_err(|_| PersistError::Invalid)?;
    if log_hash.len() != 32 {
        return Err(PersistError::Invalid);
    }
    evidence(
        &mut tx,
        b,
        EvidenceRecord {
            id: &log_id,
            kind: "run_log",
            trust_level: "hash_verified",
            hash: &log_hash,
            at: &r.finished_at,
            command: None,
            exit: None,
            locator,
        },
    )
    .await?;
    let kind = match r.kind {
        RunKind::Test => {
            if r.exit_code != 0 || r.failed_count.is_some_and(|n| n > 0) {
                "test.failed"
            } else {
                "test.succeeded"
            }
        }
        RunKind::Build => {
            if r.exit_code != 0 {
                "build.failed"
            } else {
                "build.succeeded"
            }
        }
    };
    match r.kind {
        RunKind::Test => {
            sqlx::query(
                "INSERT INTO test_runs(
                project_id,test_run_id,task_uuid,development_session_id,source_sha,
                environment,started_at,finished_at,command_evidence_id,exit_code,
                log_evidence_id,total_count,failed_count,skipped_count,report_format_version)
                VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            )
            .bind(&b.project_id)
            .bind(&r.run_id)
            .bind(&b.task_uuid)
            .bind(&b.development_session_id)
            .bind(&r.source_sha)
            .bind(&environment)
            .bind(&r.started_at)
            .bind(&r.finished_at)
            .bind(&r.run_id)
            .bind(r.exit_code)
            .bind(&log_id)
            .bind(r.total_count)
            .bind(r.failed_count)
            .bind(r.skipped_count)
            .bind(r.schema_version.to_string())
            .execute(&mut *tx)
            .await?;
        }
        RunKind::Build => {
            sqlx::query(
                "INSERT INTO build_runs(
                project_id,build_run_id,task_uuid,development_session_id,source_sha,
                environment,started_at,finished_at,command_evidence_id,exit_code,log_evidence_id)
                VALUES(?,?,?,?,?,?,?,?,?,?,?)",
            )
            .bind(&b.project_id)
            .bind(&r.run_id)
            .bind(&b.task_uuid)
            .bind(&b.development_session_id)
            .bind(&r.source_sha)
            .bind(&environment)
            .bind(&r.started_at)
            .bind(&r.finished_at)
            .bind(&r.run_id)
            .bind(r.exit_code)
            .bind(&log_id)
            .execute(&mut *tx)
            .await?;
        }
    }
    let has_result = !matches!(r.kind, RunKind::Test)
        || r.exit_code != 0
        || r.failed_count.is_some_and(|n| n > 0)
        || (r
            .total_count
            .zip(r.skipped_count)
            .is_some_and(|(total, skipped)| total > skipped)
            && r.failed_count.is_some());
    event(
        &mut tx,
        b,
        &r.run_id,
        if has_result { kind } else { "project.updated" },
        &content,
        &r.finished_at,
        serde_json::json!({
            "run_id": r.run_id,
            "worktree_id": b.worktree_id,
            "source_sha": r.source_sha,
            "environment": r.environment,
            "exit_code": r.exit_code
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Resolve a prior capture before touching the private worktree. Its immutable
/// evidence seals the binding; a new observation requires a new capture ID.
pub(crate) async fn known_snapshot(
    store: &mut RoundStore,
    b: &LocalBinding,
    locator: &str,
    snapshot_id: &str,
) -> Result<bool, PersistError> {
    let mut tx = store.connection.begin_with("BEGIN IMMEDIATE").await?;
    if scope(&mut tx, b).await? != locator {
        return Err(PersistError::Forbidden);
    }
    type SnapshotScope = (String, String, String, Option<String>);
    let row: Option<SnapshotScope> = sqlx::query_as(
        "SELECT e.kind,e.source_id,e.principal_id,g.worktree_id
            FROM evidence e
            LEFT JOIN git_snapshots g
            ON g.project_id=e.project_id
            AND g.git_snapshot_id=e.evidence_id
            WHERE e.project_id=?
            AND e.evidence_id=?",
    )
    .bind(&b.project_id)
    .bind(snapshot_id)
    .fetch_optional(&mut *tx)
    .await?;
    let found = match row {
        None => false,
        Some((kind, source, principal, worktree))
            if kind == "git_snapshot"
                && source == b.source_id
                && principal == b.principal_id
                && worktree.as_deref() == Some(b.worktree_id.as_str()) =>
        {
            // The immutable evidence seals the task and session as well.
            let expected = scope_seal(b, locator);
            let seal: Option<String> = sqlx::query_scalar(
                "SELECT controlled_locator FROM evidence WHERE project_id=? AND evidence_id=?",
            )
            .bind(&b.project_id)
            .bind(snapshot_id)
            .fetch_one(&mut *tx)
            .await?;
            if seal.as_deref() != Some(expected.as_str()) {
                return Err(PersistError::Conflict);
            }
            true
        }
        Some(_) => return Err(PersistError::Conflict),
    };
    tx.commit().await?;
    Ok(found)
}
fn scope_seal(b: &LocalBinding, locator: &str) -> String {
    let value = serde_json::json!([
        b.project_id,
        b.worktree_id,
        b.source_id,
        b.principal_id,
        b.task_uuid,
        b.development_session_id,
        locator
    ]);
    // A JSON array preserves field boundaries, escaping quotes and separators.
    format!(
        "scope-sha256:{}",
        hex::encode(Sha256::digest(value.to_string().as_bytes()))
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    async fn fixture() -> (RoundStore, LocalBinding) {
        let mut connection = SqliteConnection::connect("sqlite::memory:").await.unwrap();
        sqlx::raw_sql(include_str!("../../../migrations/0001_round.sql"))
            .execute(&mut connection)
            .await
            .unwrap();
        sqlx::raw_sql("PRAGMA foreign_keys=ON;
          INSERT INTO storage_identity VALUES(1,'test','development','instance','generation');
          INSERT INTO projects(project_id,repository_id,name) VALUES('p','r','fixture');
          INSERT INTO development_tasks(project_id,task_uuid,task_id,title,initial_status) VALUES('p','t','T','test','ready');
          INSERT INTO development_sessions(project_id,session_id,session_number,initiator) VALUES('p','d',1,'operator');
          INSERT INTO development_session_tasks VALUES('p','d','t');
          INSERT INTO event_sources(project_id,source_id,principal_id,source_kind) VALUES('p','s','u','operator');")
            .execute(&mut connection).await.unwrap();
        (
            RoundStore::from_connection(connection),
            LocalBinding {
                project_id: "p".into(),
                source_id: "s".into(),
                principal_id: "u".into(),
                development_session_id: "d".into(),
                task_uuid: "t".into(),
                worktree_id: "w".into(),
            },
        )
    }
    #[tokio::test]
    async fn scope_seal_preserves_field_boundaries() {
        let (_, mut b) = fixture().await;
        b.task_uuid = "task|session".into();
        b.development_session_id = "suffix".into();
        let original = scope_seal(&b, "locator");
        assert_eq!(original, scope_seal(&b, "locator"));
        b.task_uuid = "task".into();
        b.development_session_id = "session|suffix".into();
        assert_ne!(original, scope_seal(&b, "locator"));
        assert_ne!(scope_seal(&b, "locator"), scope_seal(&b, "locator\"|\\"));
        assert_eq!(original.len(), "scope-sha256:".len() + 64);
    }
    #[tokio::test]
    async fn registration_is_immutable_and_revocation_precedes_private_access() {
        let (mut store, b) = fixture().await;
        register_worktree(&mut store, &b, "private locator")
            .await
            .unwrap();
        register_worktree(&mut store, &b, "private locator")
            .await
            .unwrap();
        assert!(matches!(
            register_worktree(&mut store, &b, "replacement").await,
            Err(PersistError::Conflict)
        ));
        assert_eq!(
            registered_locator(&mut store, &b).await.unwrap(),
            "private locator"
        );
        sqlx::query("UPDATE event_sources SET enabled=0")
            .execute(&mut store.connection)
            .await
            .unwrap();
        assert!(matches!(
            registered_locator(&mut store, &b).await,
            Err(PersistError::Forbidden)
        ));
        assert!(matches!(
            check_operator(&mut store, &b).await,
            Err(PersistError::Forbidden)
        ));
    }
    #[tokio::test]
    async fn captures_are_sealed_and_changed_events_are_atomic() {
        let (mut store, mut b) = fixture().await;
        register_worktree(&mut store, &b, "private").await.unwrap();
        let mut obs = GitObservation {
            head_sha: "a".repeat(40),
            branch: Some("main".into()),
            changes: vec![],
        };
        let id = "10000000-0000-0000-0000-000000000001";
        save_observation(&mut store, &b, "private", id, "start", "finish", &obs)
            .await
            .unwrap();
        assert!(known_snapshot(&mut store, &b, "private", id).await.unwrap());
        save_observation(&mut store, &b, "private", id, "start", "finish", &obs)
            .await
            .unwrap();
        let events: Vec<String> = sqlx::query_scalar(
            "SELECT event_type FROM development_events ORDER BY sequence_number",
        )
        .fetch_all(&mut store.connection)
        .await
        .unwrap();
        assert_eq!(events, ["project.updated"]);
        assert!(matches!(
            save_observation(&mut store, &b, "private", id, "different", "finish", &obs).await,
            Err(PersistError::Conflict)
        ));
        obs.head_sha = "b".repeat(40);
        save_observation(
            &mut store,
            &b,
            "private",
            "10000000-0000-0000-0000-000000000002",
            "start",
            "finish",
            &obs,
        )
        .await
        .unwrap();
        let kind: String = sqlx::query_scalar(
            "SELECT event_type FROM development_events ORDER BY sequence_number DESC LIMIT 1",
        )
        .fetch_one(&mut store.connection)
        .await
        .unwrap();
        assert_eq!(kind, "git.working_tree_changed");
        sqlx::raw_sql("INSERT INTO development_sessions(project_id,session_id,session_number,initiator) VALUES('p','d2',2,'operator'); INSERT INTO development_session_tasks VALUES('p','d2','t');")
        .execute(&mut store.connection).await.unwrap();
        b.development_session_id = "d2".into();
        assert!(matches!(
            known_snapshot(&mut store, &b, "private", id).await,
            Err(PersistError::Conflict)
        ));
    }
}
