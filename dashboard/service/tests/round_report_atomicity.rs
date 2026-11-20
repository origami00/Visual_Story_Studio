//! G02 DDP-07: independent connection races and synthetic SQLite failure recovery.
//! Every database, source, task and fault trigger belongs to this test's TempDir.
#![cfg(windows)]

use std::path::PathBuf;

use sha2::{Digest, Sha256};
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};
use tokio::sync::Barrier;
use vss_dashboard_service::{
    Environment, EventSourceKind, InitialTaskStatus, NewEventSource, NewProject, NewTask,
    RoundStore, StoreIdentity,
    reports::{self, Binding, Create, Finalize, ReportError, WriteResult},
};

const PROJECT: &str = "a7000000-0000-4000-8000-000000000001";
const OTHER_PROJECT: &str = "a7000000-0000-4000-8000-000000000002";
const TASK: &str = "a7100000-0000-4000-8000-000000000001";
const SESSION: &str = "a7200000-0000-4000-8000-000000000001";
const SECOND_SESSION: &str = "a7200000-0000-4000-8000-000000000002";
const EVIDENCE: &str = "a7300000-0000-4000-8000-000000000001";
const OTHER_EVIDENCE: &str = "a7300000-0000-4000-8000-000000000002";
const SOURCE: &str = "g02-synthetic-operator";
const PRINCIPAL: &str = "g02-synthetic-owner";

struct Fixture {
    _directory: tempfile::TempDir,
    database: PathBuf,
    identity: StoreIdentity,
}

impl Fixture {
    async fn new() -> (Self, RoundStore) {
        let directory = tempfile::tempdir().unwrap();
        let fixture = Self {
            database: directory.path().join("g02-round-report.sqlite"),
            _directory: directory,
            identity: StoreIdentity {
                app_identity: "vss.dashboard.development".into(),
                environment: Environment::Development,
                instance_id: "a7400000-0000-4000-8000-000000000001".into(),
                data_generation: "a7500000-0000-4000-8000-000000000001".into(),
            },
        };
        let mut store = RoundStore::create(&fixture.database, &fixture.identity)
            .await
            .unwrap();
        for project in [PROJECT, OTHER_PROJECT] {
            store
                .register_project(NewProject {
                    project_id: project,
                    repository_id: if project == PROJECT { "g02-a" } else { "g02-b" },
                    name: "Synthetic G02 project",
                })
                .await
                .unwrap();
            // Deliberately reuse internal task, source and principal IDs across projects.
            store
                .register_task(NewTask {
                    project_id: project,
                    task_uuid: TASK,
                    task_id: "G02-SYNTHETIC",
                    title: "Synthetic race verification",
                    initial_status: InitialTaskStatus::Ready,
                })
                .await
                .unwrap();
            store
                .register_event_source(NewEventSource {
                    project_id: project,
                    source_id: SOURCE,
                    principal_id: PRINCIPAL,
                    source_kind: EventSourceKind::Operator,
                })
                .await
                .unwrap();
        }
        (fixture, store)
    }

    async fn open(&self) -> RoundStore {
        RoundStore::open(&self.database, &self.identity)
            .await
            .unwrap()
    }

    async fn inspect(&self) -> SqliteConnection {
        SqliteConnection::connect_with(
            &SqliteConnectOptions::new()
                .filename(&self.database)
                .foreign_keys(true),
        )
        .await
        .unwrap()
    }

    async fn evidence(&self, project: &str, session: &str) {
        let mut db = self.inspect().await;
        let id = evidence_id(project);
        let log_id = format!("{id}:log");
        let worktree = "g02-synthetic-worktree";
        let locator = self._directory.path().to_str().unwrap();
        let seal =
            serde_json::json!([project, worktree, SOURCE, PRINCIPAL, TASK, session, locator]);
        let seal = format!(
            "scope-sha256:{}",
            hex::encode(Sha256::digest(seal.to_string().as_bytes()))
        );
        sqlx::query("INSERT INTO worktree_registry(project_id,worktree_id,controlled_locator) VALUES(?,?,?)")
            .bind(project).bind(worktree).bind(locator).execute(&mut db).await.unwrap();
        for (evidence_id, kind, trust, command, exit) in [
            (
                id,
                "run_receipt",
                "reported",
                Some("[\"g02-synthetic-test\"]"),
                Some(0_i32),
            ),
            (log_id.as_str(), "run_log", "hash_verified", None, None),
        ] {
            sqlx::query("INSERT INTO evidence(project_id,evidence_id,kind,source_id,principal_id,trust_level,content_hash,captured_at,command_arguments_json,exit_code,controlled_locator) VALUES(?,?,?,?,?,?,zeroblob(32),'2026-11-18T00:00:01Z',?,?,?)")
                .bind(project).bind(evidence_id).bind(kind).bind(SOURCE).bind(PRINCIPAL).bind(trust)
                .bind(command).bind(exit).bind(&seal).execute(&mut db).await.unwrap();
        }
        sqlx::query("INSERT INTO test_runs(project_id,test_run_id,task_uuid,development_session_id,source_sha,environment,started_at,finished_at,command_evidence_id,log_evidence_id,exit_code,total_count,failed_count,skipped_count,report_format_version) VALUES(?,?,?,?,'1111111111111111111111111111111111111111','development','2026-11-18T00:00:00Z','2026-11-18T00:00:01Z',?,?,0,1,0,0,'1')")
            .bind(project).bind(id).bind(TASK).bind(session).bind(id).bind(&log_id)
            .execute(&mut db).await.unwrap();
        let payload = serde_json::json!({
            "run_id": id, "worktree_id": worktree,
            "source_sha": "1111111111111111111111111111111111111111",
            "environment": "development", "exit_code": 0,
        });
        sqlx::query("INSERT INTO development_events(event_id,project_id,source_id,principal_id,event_type,schema_version,idempotency_key,canonical_hash,task_uuid,development_session_id,occurred_at,payload_json) VALUES(?,?,?,?,'test.succeeded',1,?,zeroblob(32),?,?,'2026-11-18T00:00:01Z',?)")
            .bind(id).bind(project).bind(SOURCE).bind(PRINCIPAL).bind(format!("local:test.succeeded:{id}"))
            .bind(TASK).bind(session).bind(payload.to_string()).execute(&mut db).await.unwrap();
    }
}

fn evidence_id(project: &str) -> &'static str {
    if project == PROJECT {
        EVIDENCE
    } else {
        OTHER_EVIDENCE
    }
}

fn binding(project: &str) -> Binding {
    Binding {
        project_id: project.into(),
        source_id: SOURCE.into(),
        principal_id: PRINCIPAL.into(),
        task_uuids: vec![TASK.into()],
    }
}

fn create_input(session: &str) -> Create {
    Create {
        session_id: session.into(),
        task_uuids: vec![TASK.into()],
        goal: "Synthetic G02 round".into(),
    }
}

fn finalize_input(version: u32) -> Finalize {
    Finalize {
        expected_session_version: version,
        summary: format!("Synthetic revision {} declaration", version + 1),
        evidence_ids: vec![],
        revise: version > 0,
    }
}

fn business(result: &WriteResult) -> serde_json::Value {
    // Explicit fields keep the test independent of optional Serialize derives.
    serde_json::json!({
        "session_id": result.session_id,
        "session_number": result.session_number,
        "session_version": result.session_version,
        "report_id": result.report_id,
        "revision": result.revision,
        "content_hash": result.content_hash,
    })
}

#[derive(Debug, PartialEq)]
struct Snapshot {
    sessions: Vec<(String, String, i64, String)>,
    reports: Vec<(String, String, i64, String, String, Vec<u8>)>,
    sources: Vec<(String, String, i64, String)>,
    events: Vec<(i64, String, String, String, Vec<u8>, String)>,
    assignments: Vec<(String, String, String)>,
    tasks: Vec<(String, String, String, i64)>,
}

async fn snapshot(fixture: &Fixture) -> Snapshot {
    let mut db = fixture.inspect().await;
    Snapshot {
        sessions: sqlx::query_as("SELECT project_id,session_id,session_number,session_status FROM development_sessions ORDER BY project_id,session_id").fetch_all(&mut db).await.unwrap(),
        reports: sqlx::query_as("SELECT project_id,report_id,revision,sections_json,coverage_json,content_hash FROM development_reports ORDER BY project_id,report_id,revision").fetch_all(&mut db).await.unwrap(),
        sources: sqlx::query_as("SELECT project_id,report_id,revision,evidence_id FROM report_sources ORDER BY project_id,report_id,revision,evidence_id").fetch_all(&mut db).await.unwrap(),
        // The durable project.updated record is both the replay receipt and notification.
        events: sqlx::query_as("SELECT sequence_number,event_id,project_id,idempotency_key,canonical_hash,payload_json FROM development_events ORDER BY sequence_number").fetch_all(&mut db).await.unwrap(),
        assignments: sqlx::query_as("SELECT project_id,development_session_id,task_uuid FROM development_session_tasks ORDER BY project_id,development_session_id,task_uuid").fetch_all(&mut db).await.unwrap(),
        tasks: sqlx::query_as("SELECT project_id,task_uuid,status,row_version FROM task_projection ORDER BY project_id,task_uuid").fetch_all(&mut db).await.unwrap(),
    }
}

fn assert_tasks_untouched(state: &Snapshot) {
    assert_eq!(state.tasks.len(), 2);
    assert!(
        state
            .tasks
            .iter()
            .all(|(_, _, status, version)| status == "ready" && *version == 0)
    );
}

#[tokio::test]
async fn separate_connections_race_same_create_key_and_publish_one_session_and_receipt() {
    let (fixture, mut first) = Fixture::new().await;
    let mut second = fixture.open().await;
    let b = binding(PROJECT);
    let input = create_input(SESSION);
    let gate = Barrier::new(2);
    let (left, right) = tokio::join!(
        async {
            gate.wait().await;
            reports::create(&mut first, &b, "same-create", &input).await
        },
        async {
            gate.wait().await;
            reports::create(&mut second, &b, "same-create", &input).await
        }
    );
    let left = left.unwrap();
    let right = right.unwrap();
    assert_eq!(business(&left), business(&right));
    assert_ne!(left.replayed, right.replayed);
    let state = snapshot(&fixture).await;
    assert_eq!(
        (
            state.sessions.len(),
            state.assignments.len(),
            state.events.len()
        ),
        (1, 1, 1)
    );
    assert_tasks_untouched(&state);
}

#[tokio::test]
async fn separate_connections_allocate_distinct_project_local_session_numbers_atomically() {
    let (fixture, mut first) = Fixture::new().await;
    let mut second = fixture.open().await;
    let b = binding(PROJECT);
    let a = create_input(SESSION);
    let c = create_input(SECOND_SESSION);
    let gate = Barrier::new(2);
    let (left, right) = tokio::join!(
        async {
            gate.wait().await;
            reports::create(&mut first, &b, "allocate-a", &a).await
        },
        async {
            gate.wait().await;
            reports::create(&mut second, &b, "allocate-b", &c).await
        }
    );
    let mut numbers = [left.unwrap().session_number, right.unwrap().session_number];
    numbers.sort();
    assert_eq!(numbers, ["1", "2"]);
    // The second project starts independently even after two first-project sessions.
    let other = reports::create(&mut first, &binding(OTHER_PROJECT), "allocate-a", &a)
        .await
        .unwrap();
    assert_eq!(other.session_number, "1");
    let state = snapshot(&fixture).await;
    assert_eq!((state.sessions.len(), state.events.len()), (3, 3));
    assert_tasks_untouched(&state);
}

#[tokio::test]
async fn same_finalize_key_race_replays_one_immutable_revision() {
    let (fixture, mut first) = Fixture::new().await;
    let mut second = fixture.open().await;
    let b = binding(PROJECT);
    reports::create(&mut first, &b, "create", &create_input(SESSION))
        .await
        .unwrap();
    let input = finalize_input(0);
    let gate = Barrier::new(2);
    let (left, right) = tokio::join!(
        async {
            gate.wait().await;
            reports::finalize(&mut first, &b, SESSION, "same-seal", &input).await
        },
        async {
            gate.wait().await;
            reports::finalize(&mut second, &b, SESSION, "same-seal", &input).await
        }
    );
    let left = left.unwrap();
    let right = right.unwrap();
    assert_eq!(business(&left), business(&right));
    assert_ne!(left.replayed, right.replayed);
    let state = snapshot(&fixture).await;
    assert_eq!((state.reports.len(), state.events.len()), (1, 3));
    assert_eq!(state.sessions[0].3, "done");
    assert_tasks_untouched(&state);
}

#[tokio::test]
async fn different_finalize_keys_race_has_one_winner_and_one_version_conflict() {
    let (fixture, mut first) = Fixture::new().await;
    let mut second = fixture.open().await;
    let b = binding(PROJECT);
    reports::create(&mut first, &b, "create", &create_input(SESSION))
        .await
        .unwrap();
    let input = finalize_input(0);
    let gate = Barrier::new(2);
    let (left, right) = tokio::join!(
        async {
            gate.wait().await;
            reports::finalize(&mut first, &b, SESSION, "seal-a", &input).await
        },
        async {
            gate.wait().await;
            reports::finalize(&mut second, &b, SESSION, "seal-b", &input).await
        }
    );
    let loser_key = match (left, right) {
        (Ok(result), Err(ReportError::Conflict)) => {
            assert!(!result.replayed);
            "seal-b"
        }
        (Err(ReportError::Conflict), Ok(result)) => {
            assert!(!result.replayed);
            "seal-a"
        }
        pair => panic!("expected one fresh revision and one conflict: {pair:?}"),
    };
    let before = snapshot(&fixture).await;
    assert_eq!((before.reports.len(), before.events.len()), (1, 3));
    assert!(matches!(
        reports::finalize(&mut second, &b, SESSION, loser_key, &input).await,
        Err(ReportError::Conflict)
    ));
    assert_eq!(snapshot(&fixture).await, before);
    // A conflicting attempt must not consume its key: an explicit current revision works.
    let next = reports::finalize(&mut second, &b, SESSION, loser_key, &finalize_input(1))
        .await
        .unwrap();
    assert_eq!(next.revision, Some(2));
    assert_tasks_untouched(&snapshot(&fixture).await);
}

#[tokio::test]
async fn lost_responses_reopen_and_old_key_after_new_revision_return_original_business_result() {
    let (fixture, mut store) = Fixture::new().await;
    let b = binding(PROJECT);
    let create = create_input(SESSION);
    // Persist the successful business result as an oracle, then discard the connection.
    let original_create = business(
        &reports::create(&mut store, &b, "lost-create", &create)
            .await
            .unwrap(),
    );
    store.close().await.unwrap();
    let mut store = fixture.open().await;
    let retry_create = reports::create(&mut store, &b, "lost-create", &create)
        .await
        .unwrap();
    assert!(retry_create.replayed);
    assert_eq!(business(&retry_create), original_create);
    let input = finalize_input(0);
    let first = business(
        &reports::finalize(&mut store, &b, SESSION, "lost-seal", &input)
            .await
            .unwrap(),
    );
    let original = snapshot(&fixture).await;
    store.close().await.unwrap();
    let mut store = fixture.open().await;
    let retry = reports::finalize(&mut store, &b, SESSION, "lost-seal", &input)
        .await
        .unwrap();
    assert!(retry.replayed);
    assert_eq!(business(&retry), first);
    assert_eq!(snapshot(&fixture).await, original);
    reports::finalize(&mut store, &b, SESSION, "new-revision", &finalize_input(1))
        .await
        .unwrap();
    store.close().await.unwrap();
    let mut store = fixture.open().await;
    let before_replay = snapshot(&fixture).await;
    let old = reports::finalize(&mut store, &b, SESSION, "lost-seal", &input)
        .await
        .unwrap();
    assert!(old.replayed);
    assert_eq!(business(&old), first);
    assert_eq!(snapshot(&fixture).await, before_replay);
    assert_eq!(before_replay.reports.len(), 2);
    for old_row in &original.reports {
        assert!(
            before_replay.reports.contains(old_row),
            "old sealed bytes changed"
        );
    }
    let mut changed = input;
    changed.summary.push_str(" changed");
    assert!(matches!(
        reports::finalize(&mut store, &b, SESSION, "lost-seal", &changed).await,
        Err(ReportError::Conflict)
    ));
    assert!(matches!(
        reports::finalize(&mut store, &b, SESSION, "stale-new-key", &finalize_input(1)).await,
        Err(ReportError::Conflict)
    ));
    assert_eq!(snapshot(&fixture).await, before_replay);
    assert_tasks_untouched(&before_replay);
}

#[tokio::test]
async fn used_keys_recheck_revoked_operator_and_narrowed_task_capability() {
    let (fixture, mut store) = Fixture::new().await;
    let unrelated_task = "a7100000-0000-4000-8000-000000000002";
    store
        .register_task(NewTask {
            project_id: PROJECT,
            task_uuid: unrelated_task,
            task_id: "G02-UNRELATED",
            title: "A separate valid task grant",
            initial_status: InitialTaskStatus::Ready,
        })
        .await
        .unwrap();
    let b = binding(PROJECT);
    let create = create_input(SESSION);
    let seal = finalize_input(0);
    reports::create(&mut store, &b, "used-create", &create)
        .await
        .unwrap();
    reports::finalize(&mut store, &b, SESSION, "used-seal", &seal)
        .await
        .unwrap();
    let before = snapshot(&fixture).await;
    let mut narrowed = binding(PROJECT);
    // Keep a valid nonempty capability while removing the session's assigned task.
    narrowed.task_uuids = vec![unrelated_task.into()];
    assert!(matches!(
        reports::create(&mut store, &narrowed, "used-create", &create).await,
        Err(ReportError::Forbidden)
    ));
    assert!(matches!(
        reports::finalize(&mut store, &narrowed, SESSION, "used-seal", &seal).await,
        Err(ReportError::Forbidden)
    ));
    store.revoke_event_source(PROJECT, SOURCE).await.unwrap();
    store.close().await.unwrap();
    let mut store = fixture.open().await;
    assert!(matches!(
        reports::create(&mut store, &b, "used-create", &create).await,
        Err(ReportError::Forbidden)
    ));
    assert!(matches!(
        reports::finalize(&mut store, &b, SESSION, "used-seal", &seal).await,
        Err(ReportError::Forbidden)
    ));
    assert_eq!(snapshot(&fixture).await, before);
}

#[tokio::test]
async fn identical_ids_and_keys_in_two_projects_keep_reports_and_revocation_separate() {
    let (fixture, mut store) = Fixture::new().await;
    let a = binding(PROJECT);
    let b = binding(OTHER_PROJECT);
    let input = create_input(SESSION);
    let seal = finalize_input(0);
    for binding in [&a, &b] {
        let created = reports::create(&mut store, binding, "shared-create", &input)
            .await
            .unwrap();
        assert_eq!(created.session_number, "1");
        fixture.evidence(&binding.project_id, SESSION).await;
        let mut with_evidence = finalize_input(0);
        with_evidence
            .evidence_ids
            .push(evidence_id(&binding.project_id).into());
        reports::finalize(&mut store, binding, SESSION, "shared-seal", &with_evidence)
            .await
            .unwrap();
    }
    let state = snapshot(&fixture).await;
    assert_eq!(
        (
            state.sessions.len(),
            state.reports.len(),
            state.events.len()
        ),
        (2, 2, 8)
    );
    assert_eq!(
        state
            .sources
            .iter()
            .filter(|row| row.0 == PROJECT && row.3 == EVIDENCE)
            .count(),
        1
    );
    assert_eq!(
        state
            .sources
            .iter()
            .filter(|row| row.0 == OTHER_PROJECT && row.3 == OTHER_EVIDENCE)
            .count(),
        1
    );
    let report_a = reports::report(&mut store, PROJECT, SESSION, Some(1))
        .await
        .unwrap();
    let report_b = reports::report(&mut store, OTHER_PROJECT, SESSION, Some(1))
        .await
        .unwrap();
    assert_ne!(report_a.content_hash, report_b.content_hash);
    store.revoke_event_source(PROJECT, SOURCE).await.unwrap();
    assert!(matches!(
        reports::create(&mut store, &a, "shared-create", &input).await,
        Err(ReportError::Forbidden)
    ));
    let replay = reports::create(&mut store, &b, "shared-create", &input)
        .await
        .unwrap();
    assert!(replay.replayed);
    let mut with_evidence = seal;
    with_evidence.evidence_ids.push(OTHER_EVIDENCE.into());
    assert!(
        reports::finalize(&mut store, &b, SESSION, "shared-seal", &with_evidence)
            .await
            .unwrap()
            .replayed
    );
    assert_eq!(snapshot(&fixture).await, state);
    assert_tasks_untouched(&state);
}

async fn fail_seal_then_retry(fault_sql: &'static str) {
    let (fixture, mut store) = Fixture::new().await;
    let b = binding(PROJECT);
    reports::create(&mut store, &b, "create", &create_input(SESSION))
        .await
        .unwrap();
    fixture.evidence(PROJECT, SESSION).await;
    let mut input = finalize_input(0);
    input.evidence_ids.push(EVIDENCE.into());
    let before = snapshot(&fixture).await;
    let mut db = fixture.inspect().await;
    // Test-only DDL is confined to the disposable synthetic database; production DDL is unchanged.
    sqlx::query(fault_sql).execute(&mut db).await.unwrap();
    let failed = reports::finalize(&mut store, &b, SESSION, "retry-after-fault", &input).await;
    assert!(
        matches!(failed, Err(ReportError::Database)),
        "fault must be reached: {failed:?}"
    );
    assert_eq!(
        snapshot(&fixture).await,
        before,
        "failed seal leaked durable state"
    );
    store.close().await.unwrap();
    let mut store = fixture.open().await;
    assert_eq!(
        snapshot(&fixture).await,
        before,
        "reopen revealed partial commit"
    );
    sqlx::query("DROP TRIGGER g02_fail_seal")
        .execute(&mut db)
        .await
        .unwrap();
    let result = reports::finalize(&mut store, &b, SESSION, "retry-after-fault", &input)
        .await
        .unwrap();
    assert!(
        !result.replayed,
        "failed transaction must not reserve its key"
    );
    assert_eq!(result.revision, Some(1));
    let committed = snapshot(&fixture).await;
    assert_eq!(committed.reports.len(), before.reports.len() + 1);
    // Sealing records the submitted declaration and the final receipt/notification.
    assert_eq!(committed.events.len(), before.events.len() + 2);
    assert_eq!(committed.sources.len(), before.sources.len() + 2);
    assert_eq!(committed.sessions[0].3, "done");
    let replay = reports::finalize(&mut store, &b, SESSION, "retry-after-fault", &input)
        .await
        .unwrap();
    assert!(replay.replayed);
    assert_eq!(business(&replay), business(&result));
    assert_eq!(snapshot(&fixture).await, committed);
    assert_tasks_untouched(&committed);
}

#[tokio::test]
async fn failure_after_sources_staged_rolls_back_sources_report_status_receipt_and_notification() {
    fail_seal_then_retry(
        "CREATE TRIGGER g02_fail_seal BEFORE INSERT ON development_reports
         WHEN EXISTS(SELECT 1 FROM report_sources WHERE project_id=NEW.project_id AND report_id=NEW.report_id AND revision=NEW.revision)
         BEGIN SELECT RAISE(ABORT,'G02 synthetic staged-source failure'); END",
    ).await;
}

#[tokio::test]
async fn failure_after_report_and_status_before_notification_rolls_back_entire_seal() {
    fail_seal_then_retry(
        "CREATE TRIGGER g02_fail_seal BEFORE INSERT ON development_events
         WHEN NEW.event_type='project.updated'
           AND EXISTS(SELECT 1 FROM development_reports WHERE project_id=NEW.project_id AND development_session_id=NEW.development_session_id)
           AND EXISTS(SELECT 1 FROM development_sessions WHERE project_id=NEW.project_id AND session_id=NEW.development_session_id AND session_status='done')
         BEGIN SELECT RAISE(ABORT,'G02 synthetic final-notification failure'); END",
    ).await;
}
