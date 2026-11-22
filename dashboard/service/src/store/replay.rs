//! Project-scoped, finite reads for the ROUND snapshot and replay protocol.
//!
//! Authorization and generation/scope binding belong to the HTTP layer. Each
//! call finishes its read transaction before returning any owned response data;
//! no stream or slow client can retain a SQLite transaction through these types.

use serde::Serialize;
use sqlx::{Connection, Row, SqliteConnection};

use super::RoundStore;

mod window;
pub(super) use window::ReceiptWindow;

pub(crate) const REPLAY_LIMIT: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ReplayBounds {
    /// Global committed event watermark, including events outside this project.
    pub head: i64,
    /// Minimum valid last-applied cursor for this project's seven-day window.
    pub floor: i64,
}

#[cfg(test)]
#[derive(Debug)]
pub(crate) struct SnapshotReadTiming {
    pub project_ms: f64,
    pub tasks_ms: f64,
    #[cfg(windows)]
    pub github_ms: f64,
}

#[derive(Debug)]
pub(crate) struct RoundSnapshot {
    #[cfg(test)]
    pub read_timing: SnapshotReadTiming,
    pub bounds: ReplayBounds,
    pub observed_at: String,
    pub name: String,
    pub repository_id: String,
    pub tasks: Vec<SnapshotTask>,
    pub sessions: Vec<SnapshotSession>,
    pub evidence: Vec<SnapshotEvidence>,
    #[cfg(windows)]
    pub github_pull_requests: Vec<crate::collectors::github::GitHubView>,
}

/// GitHub-only snapshot avoids loading task/session/evidence collections.
#[cfg(windows)]
#[derive(Debug)]
pub(crate) struct GitHubSnapshot {
    pub bounds: ReplayBounds,
    pub observed_at: String,
    pub pull_requests: Vec<crate::collectors::github::GitHubView>,
}

#[derive(Debug, Serialize)]
pub(crate) struct SnapshotTask {
    pub task_uuid: String,
    pub task_id: String,
    pub title: String,
    pub status: String,
    // Decimal strings preserve SQLite's full i64 range in browser JSON.
    pub row_version: String,
    pub last_event_sequence: Option<String>,
    pub parent_task_uuid: Option<String>,
    pub owner_agent_uuid: Option<String>,
    pub reviewer_agent_uuid: Option<String>,
    pub archived_at: Option<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct SnapshotEvidence {
    pub evidence_id: String,
    pub kind: String,
    pub trust_level: String,
    pub captured_at: String,
    pub exit_code: Option<i64>,
}

#[derive(Debug, Serialize)]
pub(crate) struct SnapshotSession {
    pub session_id: String,
    pub session_number: String,
    pub session_status: String,
    pub started_at: String,
}

#[derive(Debug)]
pub(crate) struct ReplayBatch {
    pub bounds: ReplayBounds,
    pub events: Vec<ReplayRow>,
}

#[derive(Debug)]
pub(crate) struct ReplayRow {
    pub sequence: i64,
    pub event_id: String,
    pub event_type: String,
    pub task_uuid: Option<String>,
    pub row_version: Option<i64>,
}

// This first SELECT establishes the SQLite read snapshot and samples its time.
// The floor uses SQLite receipt time, never the source's occurred_at clock.
// Facts remain append-only: expiry changes the replay boundary, not storage.
type ProjectRead = (String, String, i64, i64, String);

async fn project_read(
    connection: &mut SqliteConnection,
    project: &str,
) -> Result<Option<ProjectRead>, sqlx::Error> {
    sqlx::query_as(
        "SELECT p.name, p.repository_id,
           COALESCE((SELECT MAX(sequence_number) FROM development_events), 0),
           COALESCE((SELECT MAX(sequence_number) FROM development_events
                     WHERE project_id = p.project_id
                       AND julianday(received_at) < julianday('now', '-7 days')), 0),
           strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         FROM projects p WHERE p.project_id = ?",
    )
    .bind(project)
    .fetch_optional(connection)
    .await
}

async fn read_project(
    connection: &mut SqliteConnection,
    window: &mut Option<ReceiptWindow>,
    project: &str,
) -> Result<Option<ProjectRead>, sqlx::Error> {
    let Some(receipts) = window
        .as_mut()
        .filter(|receipts| receipts.project() == project)
    else {
        return project_read(connection, project).await;
    };

    // Anchor both the expiry time and the global head in this same read snapshot.
    let anchor: Option<(String, String, i64, f64, String)> = sqlx::query_as(
        "SELECT p.name, p.repository_id,
           COALESCE((SELECT MAX(sequence_number) FROM development_events), 0),
           julianday('now', '-7 days'),
           strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         FROM projects p WHERE p.project_id = ?",
    )
    .bind(project)
    .fetch_optional(&mut *connection)
    .await?;
    let Some((name, repository_id, head, cutoff, observed_at)) = anchor else {
        return Ok(None);
    };
    match receipts.floor(connection, head, cutoff).await {
        Ok(floor) => Ok(Some((name, repository_id, head, floor, observed_at))),
        Err(_) => {
            // Summaries are optional. An unusable summary cannot prevent an exact read.
            *window = None;
            project_read(connection, project).await
        }
    }
}

impl RoundStore {
    /// Build an optional receipt summary after the scoped runtime has verified the project.
    #[cfg(any(windows, test))]
    pub(crate) async fn prepare_receipt_window(&mut self, project: &str) {
        let prepared = async {
            let mut tx = self.connection.begin().await?;
            let head: i64 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(sequence_number),0) FROM development_events",
            )
            .fetch_one(&mut *tx)
            .await?;
            let mut window = ReceiptWindow::new(project);
            window.advance(&mut tx, head).await?;
            tx.commit().await?;
            Ok::<_, sqlx::Error>(window)
        }
        .await;
        self.receipt_window = prepared.ok();
    }

    /// Reads all implemented ROUND task and development-session collections
    /// and safe GitHub views together with their bounds in one read transaction.
    pub(crate) async fn round_snapshot(
        &mut self,
        project: &str,
    ) -> Result<Option<RoundSnapshot>, sqlx::Error> {
        #[cfg(test)]
        let project_started = std::time::Instant::now();
        let mut transaction = self.connection.begin().await?;
        let Some((name, repository_id, head, floor, observed_at)) =
            read_project(&mut transaction, &mut self.receipt_window, project).await?
        else {
            transaction.commit().await?;
            return Ok(None);
        };

        #[cfg(test)]
        let tasks_started = std::time::Instant::now();
        let tasks = sqlx::query(
            "SELECT t.task_uuid, t.task_id, t.title, p.status,
                    CAST(p.row_version AS TEXT) AS row_version,
                    CAST(p.last_event_sequence AS TEXT) AS last_event_sequence,
                    t.parent_task_uuid, t.owner_agent_uuid,
                    t.reviewer_agent_uuid, t.archived_at
             FROM development_tasks t
             JOIN task_projection p
               ON p.project_id = t.project_id AND p.task_uuid = t.task_uuid
             WHERE t.project_id = ? ORDER BY t.task_id, t.task_uuid",
        )
        .bind(project)
        .fetch_all(&mut *transaction)
        .await?
        .into_iter()
        .map(|row| {
            Ok(SnapshotTask {
                task_uuid: row.try_get("task_uuid")?,
                task_id: row.try_get("task_id")?,
                title: row.try_get("title")?,
                status: row.try_get("status")?,
                row_version: row.try_get("row_version")?,
                last_event_sequence: row.try_get("last_event_sequence")?,
                parent_task_uuid: row.try_get("parent_task_uuid")?,
                owner_agent_uuid: row.try_get("owner_agent_uuid")?,
                reviewer_agent_uuid: row.try_get("reviewer_agent_uuid")?,
                archived_at: row.try_get("archived_at")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()?;

        #[cfg(test)]
        let tasks_ms = tasks_started.elapsed().as_secs_f64() * 1000.0;
        let sessions = sqlx::query(
            "SELECT s.session_id, CAST(s.session_number AS TEXT) AS session_number,
                    s.session_status, s.started_at
             FROM development_sessions s WHERE s.project_id = ?
             ORDER BY s.session_number, s.session_id",
        )
        .bind(project)
        .fetch_all(&mut *transaction)
        .await?
        .into_iter()
        .map(|row| {
            Ok(SnapshotSession {
                session_id: row.try_get("session_id")?,
                session_number: row.try_get("session_number")?,
                session_status: row.try_get("session_status")?,
                started_at: row.try_get("started_at")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()?;

        let evidence = sqlx::query("SELECT evidence_id, kind, trust_level, captured_at, exit_code FROM evidence WHERE project_id = ? ORDER BY captured_at, evidence_id")
            .bind(project).fetch_all(&mut *transaction).await?.into_iter().map(|row| {
                Ok(SnapshotEvidence {
                    evidence_id: row.try_get("evidence_id")?,
                    kind: row.try_get("kind")?,
                    trust_level: row.try_get("trust_level")?,
                    captured_at: row.try_get("captured_at")?,
                    exit_code: row.try_get("exit_code")?,
                })
            }).collect::<Result<Vec<_>, sqlx::Error>>()?;
        #[cfg(all(test, windows))]
        let github_started = std::time::Instant::now();
        #[cfg(windows)]
        let github_pull_requests =
            crate::collectors::github::project_views(&mut transaction, project).await?;
        #[cfg(all(test, windows))]
        let github_ms = github_started.elapsed().as_secs_f64() * 1000.0;
        transaction.commit().await?;
        Ok(Some(RoundSnapshot {
            #[cfg(test)]
            read_timing: SnapshotReadTiming {
                project_ms: tasks_started.duration_since(project_started).as_secs_f64() * 1000.0,
                tasks_ms,
                #[cfg(windows)]
                github_ms,
            },
            bounds: ReplayBounds { head, floor },
            observed_at,
            name,
            repository_id,
            tasks,
            sessions,
            evidence,
            #[cfg(windows)]
            github_pull_requests,
        }))
    }

    /// Reads the same typed GitHub DTOs as overview, with bounds established
    /// before reading observations. The collector runs no network operations here.
    #[cfg(windows)]
    pub(crate) async fn github_snapshot(
        &mut self,
        project: &str,
    ) -> Result<Option<GitHubSnapshot>, sqlx::Error> {
        let mut transaction = self.connection.begin().await?;
        let Some((_, _, head, floor, observed_at)) =
            read_project(&mut transaction, &mut self.receipt_window, project).await?
        else {
            transaction.commit().await?;
            return Ok(None);
        };
        let pull_requests =
            crate::collectors::github::project_views(&mut transaction, project).await?;
        transaction.commit().await?;
        Ok(Some(GitHubSnapshot {
            bounds: ReplayBounds { head, floor },
            observed_at,
            pull_requests,
        }))
    }

    /// Returns at most REPLAY_LIMIT safe rows from one committed read snapshot.
    /// Out-of-window or future cursors return their bounds and no rows so the
    /// caller can distinguish 410 from 400 before starting an SSE response.
    pub(crate) async fn replay_after(
        &mut self,
        project: &str,
        after: i64,
    ) -> Result<Option<ReplayBatch>, sqlx::Error> {
        let mut transaction = self.connection.begin().await?;
        let Some((_, _, head, floor, _)) =
            read_project(&mut transaction, &mut self.receipt_window, project).await?
        else {
            transaction.commit().await?;
            return Ok(None);
        };

        let events = if after < floor || after > head {
            Vec::new()
        } else {
            sqlx::query(
                "SELECT sequence_number, event_id, event_type, task_uuid,
                        result_task_version
                 FROM development_events
                 WHERE project_id = ? AND sequence_number > ? AND sequence_number <= ?
                 ORDER BY sequence_number LIMIT ?",
            )
            .bind(project)
            .bind(after)
            .bind(head)
            .bind(REPLAY_LIMIT as i64)
            .fetch_all(&mut *transaction)
            .await?
            .into_iter()
            .map(|row| {
                Ok(ReplayRow {
                    sequence: row.try_get("sequence_number")?,
                    event_id: row.try_get("event_id")?,
                    event_type: row.try_get("event_type")?,
                    task_uuid: row.try_get("task_uuid")?,
                    row_version: row.try_get("result_task_version")?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?
        };

        transaction.commit().await?;
        Ok(Some(ReplayBatch {
            bounds: ReplayBounds { head, floor },
            events,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{InitialTaskStatus, NewDevelopmentSession, NewProject, NewTask};

    async fn fixture() -> RoundStore {
        let connection = SqliteConnection::connect("sqlite::memory:").await.unwrap();
        fixture_on(connection).await
    }

    async fn fixture_on(connection: SqliteConnection) -> RoundStore {
        let mut store = RoundStore::from_connection(connection);
        sqlx::raw_sql(include_str!("../../migrations/0001_round.sql"))
            .execute(&mut store.connection)
            .await
            .unwrap();
        for project in ["synthetic-a", "synthetic-b"] {
            store
                .register_project(NewProject {
                    project_id: project,
                    repository_id: project,
                    name: project,
                })
                .await
                .unwrap();
            store
                .register_task(NewTask {
                    project_id: project,
                    task_uuid: "00000000-0000-4000-8000-000000000001",
                    task_id: "SYNTHETIC-01",
                    title: project,
                    initial_status: InitialTaskStatus::Ready,
                })
                .await
                .unwrap();
            store
                .register_development_session(NewDevelopmentSession {
                    project_id: project,
                    session_id: "00000000-0000-4000-8000-000000000002",
                    session_number: 9_007_199_254_740_993,
                    initiator: "synthetic-private-principal",
                })
                .await
                .unwrap();
            sqlx::query(
                "INSERT INTO event_sources(project_id, source_id, principal_id, source_kind)
                 VALUES (?, 'synthetic-source', 'synthetic-private-principal', 'operator')",
            )
            .bind(project)
            .execute(&mut store.connection)
            .await
            .unwrap();
        }
        store
    }

    async fn event(store: &mut RoundStore, project: &str, index: i64, receipt: &str) {
        sqlx::query(
            r#"INSERT INTO development_events(
                event_id, project_id, source_id, principal_id, event_type,
                schema_version, idempotency_key, canonical_hash,
                development_session_id, occurred_at, received_at, payload_json)
             VALUES (?, ?, 'synthetic-source', 'synthetic-private-principal',
                     'synthetic.observed', 1, ?, zeroblob(32),
                     '00000000-0000-4000-8000-000000000002',
                     '2000-01-01T00:00:00.000Z', ?,
                     '{"synthetic_private_payload":"must not be exported"}')"#,
        )
        .bind(format!("synthetic-event-{index}"))
        .bind(project)
        .bind(format!("synthetic-key-{index}"))
        .bind(receipt)
        .execute(&mut store.connection)
        .await
        .unwrap();
    }

    async fn now(store: &mut RoundStore) -> String {
        sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')")
            .fetch_one(&mut store.connection)
            .await
            .unwrap()
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn github_read_transaction_keeps_watermark_during_wal_writer_commit() {
        use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode};
        let temp = tempfile::tempdir().unwrap();
        let options = SqliteConnectOptions::new()
            .filename(temp.path().join("synthetic.sqlite"))
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal);
        let mut store = fixture_on(SqliteConnection::connect_with(&options).await.unwrap()).await;
        let mut writer =
            RoundStore::from_connection(SqliteConnection::connect_with(&options).await.unwrap());
        store.prepare_receipt_window("synthetic-a").await;
        assert!(store.receipt_window.is_some());
        let mut tx = store.connection.begin().await.unwrap();
        let before = read_project(&mut tx, &mut store.receipt_window, "synthetic-a")
            .await
            .unwrap()
            .unwrap();
        assert_eq!((before.2, before.3), (0, 0));
        event(&mut writer, "synthetic-a", 1, "2000-01-01T00:00:00.000Z").await;
        // This is the same helper/read transaction sequence used by both endpoints.
        let views = crate::collectors::github::project_views(&mut tx, "synthetic-a")
            .await
            .unwrap();
        assert!(views.is_empty());
        let pinned = read_project(&mut tx, &mut store.receipt_window, "synthetic-a")
            .await
            .unwrap()
            .unwrap();
        assert_eq!((pinned.2, pinned.3), (before.2, before.3));
        tx.commit().await.unwrap();
        let next = store.github_snapshot("synthetic-a").await.unwrap().unwrap();
        assert_eq!(next.bounds, ReplayBounds { head: 1, floor: 1 });
    }

    #[tokio::test]
    async fn snapshot_has_global_head_and_only_project_core_records() {
        let mut store = fixture().await;
        let receipt = now(&mut store).await;
        event(&mut store, "synthetic-b", 1, &receipt).await;
        let snapshot = store.round_snapshot("synthetic-a").await.unwrap().unwrap();
        assert_eq!(snapshot.bounds, ReplayBounds { head: 1, floor: 0 });
        assert_eq!(snapshot.name, "synthetic-a");
        assert_eq!(snapshot.repository_id, "synthetic-a");
        assert!(snapshot.observed_at.ends_with('Z'));
        assert_eq!(snapshot.tasks.len(), 1);
        let task = serde_json::to_value(&snapshot.tasks[0]).unwrap();
        assert_eq!(task["title"], "synthetic-a");
        assert_eq!(task["row_version"], "0");
        assert!(task["last_event_sequence"].is_null());
        assert_eq!(snapshot.sessions.len(), 1);
        let session = serde_json::to_value(&snapshot.sessions[0]).unwrap();
        assert_eq!(session["session_number"], "9007199254740993");
        assert!(session.get("initiator").is_none());
        assert!(store.round_snapshot("absent").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn evidence_snapshot_is_exact_project_and_public_fields_only() {
        let mut store = fixture().await;
        for project in ["synthetic-a", "synthetic-b"] {
            sqlx::query("INSERT INTO evidence(project_id,evidence_id,kind,source_id,principal_id,trust_level,content_hash,controlled_locator,captured_at,command_arguments_json,exit_code) VALUES (?,?,'test','synthetic-source','synthetic-private-principal','observed',zeroblob(32),'private-path','2026-01-01T00:00:00Z','[\"private-argument\"]',7)")
                .bind(project).bind(format!("evidence-{project}"))
                .execute(&mut store.connection).await.unwrap();
        }
        let snapshot = store.round_snapshot("synthetic-a").await.unwrap().unwrap();
        assert_eq!(snapshot.evidence.len(), 1);
        let value = serde_json::to_value(&snapshot.evidence[0]).unwrap();
        assert_eq!(value.as_object().unwrap().len(), 5);
        assert_eq!(value["evidence_id"], "evidence-synthetic-a");
        assert_eq!(value["kind"], "test");
        assert_eq!(value["trust_level"], "observed");
        assert_eq!(value["captured_at"], "2026-01-01T00:00:00Z");
        assert_eq!(value["exit_code"], 7);
        for forbidden in [
            "controlled_locator",
            "principal_id",
            "command_arguments_json",
            "source_id",
        ] {
            assert!(value.get(forbidden).is_none());
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn github_snapshots_are_scoped_and_standalone_matches_full() {
        use crate::collectors::github::{Binding, Target, register};
        let mut store = fixture().await;
        for project in ["synthetic-a", "synthetic-b"] {
            sqlx::query("INSERT INTO development_session_tasks(project_id,development_session_id,task_uuid) VALUES (?,?,?)")
                .bind(project)
                .bind("00000000-0000-4000-8000-000000000002")
                .bind("00000000-0000-4000-8000-000000000001")
                .execute(&mut store.connection).await.unwrap();
            // Opaque repository registrations support a separately verified target.
            sqlx::query("UPDATE projects SET repository_id=? WHERE project_id=?")
                .bind(format!("opaque-{project}"))
                .bind(project)
                .execute(&mut store.connection)
                .await
                .unwrap();
            register(
                &mut store,
                &Binding {
                    project_id: project.into(),
                    source_id: "synthetic-source".into(),
                    principal_id: "synthetic-private-principal".into(),
                    development_session_id: "00000000-0000-4000-8000-000000000002".into(),
                    task_uuid: "00000000-0000-4000-8000-000000000001".into(),
                    pull_number: if project == "synthetic-a" { 27 } else { 28 },
                },
                &Target {
                    repository: "owner/repo".into(),
                    repository_id: 123,
                    base_branch: "main".into(),
                    interval_seconds: 60,
                },
            )
            .await
            .unwrap();
        }
        let full = store.round_snapshot("synthetic-a").await.unwrap().unwrap();
        let only = store.github_snapshot("synthetic-a").await.unwrap().unwrap();
        assert_eq!(full.bounds, only.bounds);
        assert_eq!(full.github_pull_requests, only.pull_requests);
        assert_eq!(only.pull_requests.len(), 1);
        assert_eq!(only.pull_requests[0].pull_number, 27);
        let wire = serde_json::to_string(&only.pull_requests).unwrap();
        assert!(!wire.contains("synthetic-private-principal"));
        assert!(!wire.contains("synthetic-source"));
        assert!(store.github_snapshot("absent").await.unwrap().is_none());
        // The narrow endpoint must remain independent from unrelated collections.
        sqlx::query("DROP TABLE evidence")
            .execute(&mut store.connection)
            .await
            .unwrap();
        assert_eq!(
            store
                .github_snapshot("synthetic-a")
                .await
                .unwrap()
                .unwrap()
                .pull_requests
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn replay_is_bounded_ordered_and_scoped_without_requiring_contiguous_ids() {
        let mut store = fixture().await;
        let receipt = now(&mut store).await;
        for index in 1..=40 {
            let project = if index % 2 == 0 {
                "synthetic-a"
            } else {
                "synthetic-b"
            };
            event(&mut store, project, index, &receipt).await;
        }
        let batch = store.replay_after("synthetic-a", 0).await.unwrap().unwrap();
        assert_eq!(batch.bounds, ReplayBounds { head: 40, floor: 0 });
        assert_eq!(batch.events.len(), REPLAY_LIMIT);
        assert_eq!(batch.events[0].sequence, 2);
        assert_eq!(batch.events[REPLAY_LIMIT - 1].sequence, 32);
        assert!(
            batch
                .events
                .windows(2)
                .all(|pair| pair[0].sequence < pair[1].sequence)
        );
        assert_eq!(batch.events[0].event_id, "synthetic-event-2");
        assert_eq!(batch.events[0].event_type, "synthetic.observed");
        assert!(batch.events[0].task_uuid.is_none());
        assert!(batch.events[0].row_version.is_none());
        let rest = store
            .replay_after("synthetic-a", 32)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            rest.events
                .iter()
                .map(|row| row.sequence)
                .collect::<Vec<_>>(),
            vec![34, 36, 38, 40]
        );
        assert!(store.replay_after("absent", 0).await.unwrap().is_none());
        for cursor in [-1, 40, 41] {
            let batch = store
                .replay_after("synthetic-a", cursor)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(batch.bounds.head, 40);
            assert!(batch.events.is_empty());
        }
    }

    #[tokio::test]
    async fn receipt_ranges_keep_the_exact_floor_across_scope_and_clock_changes() {
        let mut store = fixture().await;
        let expired = "2000-01-02T00:00:00.000Z";
        let current = now(&mut store).await;
        for (sequence, project, receipt) in [
            (4095_i64, "synthetic-a", current.as_str()),
            (4096, "synthetic-a", expired),
            (4097, "synthetic-b", expired),
            (8191, "synthetic-a", "invalid"),
            (8192, "synthetic-a", current.as_str()),
        ] {
            let id = format!("window-test-{sequence}");
            sqlx::query(
                "INSERT INTO development_events(sequence_number,event_id,project_id,source_id,principal_id,
                    event_type,schema_version,idempotency_key,canonical_hash,development_session_id,
                    occurred_at,received_at,payload_json)
                 VALUES (?,?,?,'synthetic-source','synthetic-private-principal','synthetic.observed',
                    1,?,zeroblob(32),'00000000-0000-4000-8000-000000000002',?,?, '{}')",
            )
            .bind(sequence)
            .bind(&id)
            .bind(project)
            .bind(&id)
            .bind(&current)
            .bind(receipt)
            .execute(&mut store.connection)
            .await
            .unwrap();
        }

        store.prepare_receipt_window("synthetic-a").await;
        let mut tx = store.connection.begin().await.unwrap();
        for (clock, expected) in [
            (expired, 0),
            ("2000-01-03T00:00:00.000Z", 4096),
            ("2999-01-01T00:00:00.000Z", 8192),
            (expired, 0),
        ] {
            let cutoff: f64 = sqlx::query_scalar("SELECT julianday(?)")
                .bind(clock)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            let reference: i64 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(sequence_number),0) FROM development_events
                 WHERE project_id='synthetic-a' AND julianday(received_at) < ?",
            )
            .bind(cutoff)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(reference, expected);
            assert_eq!(
                store
                    .receipt_window
                    .as_mut()
                    .unwrap()
                    .floor(&mut tx, 8192, cutoff)
                    .await
                    .unwrap(),
                reference
            );
        }
        tx.commit().await.unwrap();

        let other = store.round_snapshot("synthetic-b").await.unwrap().unwrap();
        assert_eq!(
            other.bounds,
            ReplayBounds {
                head: 8192,
                floor: 4097
            }
        );
        assert_eq!(
            store.receipt_window.as_ref().unwrap().project(),
            "synthetic-a"
        );
        let replay = store
            .replay_after("synthetic-a", 4096)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            replay.bounds,
            ReplayBounds {
                head: 8192,
                floor: 4096
            }
        );
        assert_eq!(
            replay
                .events
                .iter()
                .map(|event| event.sequence)
                .collect::<Vec<_>>(),
            vec![8191, 8192]
        );

        event(&mut store, "synthetic-a", 9, expired).await;
        let view = store.round_snapshot("synthetic-a").await.unwrap().unwrap();
        assert_eq!(
            view.bounds,
            ReplayBounds {
                head: 8193,
                floor: 8193
            }
        );
        let expired_cursor = store
            .replay_after("synthetic-a", 8192)
            .await
            .unwrap()
            .unwrap();
        assert!(expired_cursor.events.is_empty());
    }

    #[tokio::test]
    async fn floor_uses_project_receipts_and_does_not_delete_old_facts() {
        let mut store = fixture().await;
        let receipt = now(&mut store).await;
        event(&mut store, "synthetic-a", 1, "2000-01-01T00:00:00.000Z").await;
        event(&mut store, "synthetic-b", 2, "2000-01-01T00:00:00.000Z").await;
        event(&mut store, "synthetic-a", 3, &receipt).await;
        let expired = store.replay_after("synthetic-a", 0).await.unwrap().unwrap();
        assert_eq!(expired.bounds, ReplayBounds { head: 3, floor: 1 });
        assert!(expired.events.is_empty());
        let valid = store.replay_after("synthetic-a", 1).await.unwrap().unwrap();
        assert_eq!(valid.events.len(), 1);
        assert_eq!(valid.events[0].sequence, 3);
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM development_events")
            .fetch_one(&mut store.connection)
            .await
            .unwrap();
        assert_eq!(count, 3);
    }
}
