use std::path::PathBuf;

use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};

use vss_dashboard_service::{
    AgentExecution, Environment, EventInput, EventKind, EventScope, EventSourceKind,
    EventWriteError, InitialTaskStatus, NewAgent, NewAgentSession, NewDevelopmentSession,
    NewEventSource, NewProject, NewTask, ProjectionError, RoundStore, StoreIdentity,
};

const PROJECT: &str = "10000000-0000-4000-8000-000000000001";
const OTHER_PROJECT: &str = "10000000-0000-4000-8000-000000000002";
const ROLE: &str = "20000000-0000-4000-8000-000000000001";
const SESSION: &str = "30000000-0000-4000-8000-000000000001";
const AGENT_SESSION: &str = "40000000-0000-4000-8000-000000000001";
const FIRST: &str = "50000000-0000-4000-8000-000000000001";
const SECOND: &str = "50000000-0000-4000-8000-000000000002";
const THIRD: &str = "50000000-0000-4000-8000-000000000003";
const FIRST_EVENT: &str = "60000000-0000-4000-8000-000000000001";
const SECOND_EVENT: &str = "60000000-0000-4000-8000-000000000002";
const THIRD_EVENT: &str = "60000000-0000-4000-8000-000000000003";

const AGENT_SCOPE: EventScope<'static> = EventScope {
    project_id: PROJECT,
    source_id: "agent-connector",
    principal_id: "agent-principal",
};
const OPERATOR_SCOPE: EventScope<'static> = EventScope {
    project_id: PROJECT,
    source_id: "operator-connector",
    principal_id: "operator-principal",
};

struct Fixture {
    directory: tempfile::TempDir,
    database: PathBuf,
    identity: StoreIdentity,
}

impl Fixture {
    async fn new() -> (Self, RoundStore) {
        let fixture = Self::paths();
        let mut store = RoundStore::create(&fixture.database, &fixture.identity)
            .await
            .unwrap();
        store
            .register_project(NewProject {
                project_id: PROJECT,
                repository_id: "repo-a",
                name: "Alpha",
            })
            .await
            .unwrap();
        store
            .register_agent(NewAgent {
                agent_uuid: ROLE,
                agent_id: "A01",
                role: "Coordination",
            })
            .await
            .unwrap();
        store.assign_project_agent(PROJECT, ROLE).await.unwrap();
        store
            .register_development_session(NewDevelopmentSession {
                project_id: PROJECT,
                session_id: SESSION,
                session_number: 1,
                initiator: "owner",
            })
            .await
            .unwrap();
        store
            .register_agent_session(NewAgentSession {
                project_id: PROJECT,
                agent_session_id: AGENT_SESSION,
                agent_uuid: ROLE,
                development_session_id: SESSION,
                principal_id: AGENT_SCOPE.principal_id,
            })
            .await
            .unwrap();
        register_task(&mut store, FIRST, "DDP-01").await;
        register_task(&mut store, SECOND, "DDP-02").await;
        for (scope, kind) in [
            (AGENT_SCOPE, EventSourceKind::Agent),
            (OPERATOR_SCOPE, EventSourceKind::Operator),
        ] {
            store
                .register_event_source(NewEventSource {
                    project_id: PROJECT,
                    source_id: scope.source_id,
                    principal_id: scope.principal_id,
                    source_kind: kind,
                })
                .await
                .unwrap();
        }
        (fixture, store)
    }

    fn paths() -> Self {
        let directory = tempfile::tempdir().unwrap();
        Self {
            database: directory.path().join("dashboard.sqlite"),
            directory,
            identity: StoreIdentity {
                app_identity: "vss.dashboard.development".to_owned(),
                environment: Environment::Development,
                instance_id: "70000000-0000-4000-8000-000000000001".to_owned(),
                data_generation: "80000000-0000-4000-8000-000000000001".to_owned(),
            },
        }
    }

    async fn reopen(&self) -> RoundStore {
        RoundStore::open(&self.database, &self.identity)
            .await
            .unwrap()
    }

    async fn inspect_synthetic(&self) -> SqliteConnection {
        use sqlx::Connection;

        SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&self.database))
            .await
            .unwrap()
    }
}

async fn register_task(store: &mut RoundStore, task_uuid: &str, task_id: &str) {
    store
        .register_task(NewTask {
            project_id: PROJECT,
            task_uuid,
            task_id,
            title: "A task",
            initial_status: InitialTaskStatus::Ready,
        })
        .await
        .unwrap();
    store
        .assign_development_session_task(PROJECT, SESSION, task_uuid)
        .await
        .unwrap();
    store
        .assign_agent_session_task(PROJECT, AGENT_SESSION, SESSION, task_uuid)
        .await
        .unwrap();
}

fn event<'a>(kind: EventKind, id: &'a str, key: &'a str, task: Option<&'a str>) -> EventInput<'a> {
    EventInput {
        schema_version: 1,
        event_id: id,
        kind,
        idempotency_key: key,
        development_session_id: SESSION,
        task_uuid: task,
        agent: if kind == EventKind::TaskStarted {
            None
        } else {
            Some(AgentExecution {
                agent_uuid: ROLE,
                agent_session_id: AGENT_SESSION,
            })
        },
        occurred_at: "2026-11-18T02:36:00Z",
        correlation_id: None,
        source_epoch: None,
        source_sequence: None,
        expected_version: (kind == EventKind::TaskStarted).then_some(0),
        payload_json: r#"{"z":2,"details":{"b":true,"a":1}}"#,
    }
}

async fn count_events(fixture: &Fixture) -> i64 {
    let mut db = fixture.inspect_synthetic().await;
    sqlx::query_scalar("SELECT COUNT(*) FROM development_events")
        .fetch_one(&mut db)
        .await
        .unwrap()
}

#[tokio::test]
async fn one_agent_session_records_two_task_starts_without_changing_task_status() {
    let (fixture, mut store) = Fixture::new().await;
    let started = event(EventKind::AgentStarted, FIRST_EVENT, "session-start", None);
    let first = event(
        EventKind::AgentTaskStarted,
        SECOND_EVENT,
        "task-one",
        Some(FIRST),
    );
    let second = event(
        EventKind::AgentTaskStarted,
        THIRD_EVENT,
        "task-two",
        Some(SECOND),
    );
    store.append_event(AGENT_SCOPE, started).await.unwrap();
    let first_receipt = store.append_event(AGENT_SCOPE, first).await.unwrap();
    let second_receipt = store.append_event(AGENT_SCOPE, second).await.unwrap();
    assert!(first_receipt.sequence < second_receipt.sequence);
    assert!(first_receipt.task_version.is_none());
    assert_eq!(count_events(&fixture).await, 3);
    for task in [FIRST, SECOND] {
        let state = store.task_state(PROJECT, task).await.unwrap().unwrap();
        assert_eq!((state.status.as_str(), state.row_version), ("ready", 0));
    }
    let mut reader = fixture.inspect_synthetic().await;
    let recorded: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT event_type, task_uuid FROM development_events ORDER BY sequence_number",
    )
    .fetch_all(&mut reader)
    .await
    .unwrap();
    assert_eq!(
        recorded,
        [
            ("agent.started".to_owned(), None),
            ("agent.task_started".to_owned(), Some(FIRST.to_owned())),
            ("agent.task_started".to_owned(), Some(SECOND.to_owned())),
        ]
    );
}

#[tokio::test]
async fn replay_survives_reopen_and_checks_active_grant_before_returning_old_result() {
    let (fixture, mut store) = Fixture::new().await;
    let start = event(EventKind::TaskStarted, FIRST_EVENT, "start", Some(FIRST));
    let receipt = store.append_event(OPERATOR_SCOPE, start).await.unwrap();
    assert_eq!(receipt.task_version, Some(1));
    let mut reader = fixture.inspect_synthetic().await;
    let canonical_hash: String =
        sqlx::query_scalar("SELECT lower(hex(canonical_hash)) FROM development_events")
            .fetch_one(&mut reader)
            .await
            .unwrap();
    assert_eq!(
        canonical_hash,
        "2e276e572801563bad5f065d979f40ee7549cda208d461a8faed4bb29ef444c5"
    );
    drop(reader);
    store.close().await.unwrap();
    let mut store = fixture.reopen().await;
    let reordered = EventInput {
        payload_json: r#"{"details":{"a":1.0,"b":true},"z":2}"#,
        ..start
    };
    for _ in 0..100 {
        let returned = store.append_event(OPERATOR_SCOPE, reordered).await.unwrap();
        assert!(returned.replayed);
        assert_eq!(
            (returned.sequence, returned.task_version),
            (receipt.sequence, Some(1))
        );
    }
    let stale = EventInput {
        event_id: SECOND_EVENT,
        idempotency_key: "a new request",
        ..start
    };
    assert!(matches!(
        store.append_event(OPERATOR_SCOPE, stale).await,
        Err(EventWriteError::VersionConflict)
    ));
    store
        .revoke_event_source(PROJECT, OPERATOR_SCOPE.source_id)
        .await
        .unwrap();
    assert!(matches!(
        store.append_event(OPERATOR_SCOPE, start).await,
        Err(EventWriteError::Forbidden)
    ));
    assert_eq!(count_events(&fixture).await, 1);
}

#[tokio::test]
async fn different_content_and_diverging_keys_fail_without_modifying_the_log() {
    let (fixture, mut store) = Fixture::new().await;
    let first = event(EventKind::AgentTaskStarted, FIRST_EVENT, "one", Some(FIRST));
    let second = event(
        EventKind::AgentTaskStarted,
        SECOND_EVENT,
        "two",
        Some(SECOND),
    );
    store.append_event(AGENT_SCOPE, first).await.unwrap();
    store.append_event(AGENT_SCOPE, second).await.unwrap();
    for changed in [
        EventInput {
            idempotency_key: second.idempotency_key,
            ..first
        },
        EventInput {
            idempotency_key: "new",
            ..first
        },
        EventInput {
            event_id: THIRD_EVENT,
            ..first
        },
        EventInput {
            payload_json: r#"{"z":3}"#,
            ..first
        },
    ] {
        assert!(matches!(
            store.append_event(AGENT_SCOPE, changed).await,
            Err(EventWriteError::IdempotencyConflict)
        ));
    }
    for bad_json in [r#"{"outer":{"x":1,"x":2}}"#, r#"{"n":9007199254740992}"#] {
        let changed = EventInput {
            payload_json: bad_json,
            ..first
        };
        assert!(matches!(
            store.append_event(AGENT_SCOPE, changed).await,
            Err(EventWriteError::InvalidPayload(_))
        ));
    }
    assert_eq!(count_events(&fixture).await, 2);
}

#[tokio::test]
async fn competing_connections_store_one_receipt() {
    let (fixture, mut first) = Fixture::new().await;
    let mut second = fixture.reopen().await;
    let input = event(EventKind::TaskStarted, FIRST_EVENT, "one", Some(FIRST));
    let (a, b) = tokio::join!(
        first.append_event(OPERATOR_SCOPE, input),
        second.append_event(OPERATOR_SCOPE, input)
    );
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!((a.sequence, a.task_version), (b.sequence, b.task_version));
    assert_ne!(a.replayed, b.replayed);
    assert_eq!(count_events(&fixture).await, 1);
}

#[tokio::test]
async fn projection_failure_rolls_back_the_inserted_event() {
    let (fixture, mut store) = Fixture::new().await;
    let mut control = fixture.inspect_synthetic().await;
    sqlx::query(
        "CREATE TRIGGER synthetic_fault BEFORE UPDATE ON task_projection
         BEGIN SELECT RAISE(ABORT, 'synthetic write failure'); END",
    )
    .execute(&mut control)
    .await
    .unwrap();
    let input = event(EventKind::TaskStarted, FIRST_EVENT, "one", Some(FIRST));
    assert!(matches!(
        store.append_event(OPERATOR_SCOPE, input).await,
        Err(EventWriteError::Sql(_))
    ));
    assert_eq!(count_events(&fixture).await, 0);
    assert_eq!(
        store
            .task_state(PROJECT, FIRST)
            .await
            .unwrap()
            .unwrap()
            .row_version,
        0
    );
    sqlx::query("DROP TRIGGER synthetic_fault")
        .execute(&mut control)
        .await
        .unwrap();
    assert_eq!(
        store
            .append_event(OPERATOR_SCOPE, input)
            .await
            .unwrap()
            .task_version,
        Some(1)
    );
}

#[tokio::test]
async fn recovers_projection_from_checkpoint_and_later_committed_events() {
    let (fixture, mut store) = Fixture::new().await;
    store
        .append_event(
            OPERATOR_SCOPE,
            event(EventKind::TaskStarted, FIRST_EVENT, "one", Some(FIRST)),
        )
        .await
        .unwrap();
    let checkpoint = store.save_checkpoint(PROJECT).await.unwrap();
    assert_eq!(checkpoint.changed_tasks, 1);
    register_task(&mut store, THIRD, "DDP-03").await;
    assert_eq!(store.save_checkpoint(PROJECT).await.unwrap(), checkpoint);
    store
        .append_event(
            OPERATOR_SCOPE,
            event(EventKind::TaskStarted, SECOND_EVENT, "two", Some(SECOND)),
        )
        .await
        .unwrap();

    let mut control = fixture.inspect_synthetic().await;
    sqlx::query("DELETE FROM task_projection WHERE project_id = ?")
        .bind(PROJECT)
        .execute(&mut control)
        .await
        .unwrap();
    assert!(matches!(
        store.save_checkpoint(PROJECT).await,
        Err(ProjectionError::InvalidCheckpoint)
    ));
    let rebuilt = store.rebuild_task_projection(PROJECT).await.unwrap();
    assert_eq!(rebuilt, store.save_checkpoint(PROJECT).await.unwrap());
    assert_ne!(rebuilt.hash, checkpoint.hash);
    assert_eq!(rebuilt.changed_tasks, 2);
    for task in [FIRST, SECOND] {
        assert_eq!(
            store
                .task_state(PROJECT, task)
                .await
                .unwrap()
                .unwrap()
                .status,
            "in_progress"
        );
    }
    assert_eq!(
        store
            .task_state(PROJECT, THIRD)
            .await
            .unwrap()
            .unwrap()
            .status,
        "ready"
    );
    assert_eq!(count_events(&fixture).await, 2);
}

#[tokio::test]
async fn rejects_cross_project_subjects_and_dependency_cycles() {
    let (fixture, mut store) = Fixture::new().await;
    store
        .register_project(NewProject {
            project_id: OTHER_PROJECT,
            repository_id: "repo-b",
            name: "Beta",
        })
        .await
        .unwrap();
    store
        .assign_project_agent(OTHER_PROJECT, ROLE)
        .await
        .unwrap();
    assert!(
        store
            .register_agent(NewAgent {
                agent_uuid: "20000000-0000-4000-8000-000000000002",
                agent_id: "A01",
                role: "Conflicting registration",
            })
            .await
            .is_err()
    );
    store
        .register_task(NewTask {
            project_id: OTHER_PROJECT,
            task_uuid: THIRD,
            task_id: "DDP-01",
            title: "Different project",
            initial_status: InitialTaskStatus::Ready,
        })
        .await
        .unwrap();
    assert!(
        store
            .assign_development_session_task(PROJECT, SESSION, THIRD)
            .await
            .is_err()
    );
    let crossed = event(
        EventKind::AgentTaskStarted,
        FIRST_EVENT,
        "foreign",
        Some(THIRD),
    );
    assert!(matches!(
        store.append_event(AGENT_SCOPE, crossed).await,
        Err(EventWriteError::Forbidden)
    ));
    store
        .register_dependency(PROJECT, FIRST, SECOND)
        .await
        .unwrap();
    assert!(
        store
            .register_dependency(PROJECT, SECOND, FIRST)
            .await
            .is_err()
    );
    assert!(
        store
            .register_dependency(PROJECT, FIRST, THIRD)
            .await
            .is_err()
    );
    let too_early = event(EventKind::TaskStarted, FIRST_EVENT, "early", Some(FIRST));
    assert!(matches!(
        store.append_event(OPERATOR_SCOPE, too_early).await,
        Err(EventWriteError::DependencyPending)
    ));
    assert_eq!(count_events(&fixture).await, 0);
}

#[tokio::test]
async fn restored_copy_retains_durable_receipts_and_projection() {
    let (fixture, mut store) = Fixture::new().await;
    let request = event(EventKind::TaskStarted, FIRST_EVENT, "start", Some(FIRST));
    let original = store.append_event(OPERATOR_SCOPE, request).await.unwrap();
    let checkpoint = store.save_checkpoint(PROJECT).await.unwrap();
    let backup = fixture.directory.path().join("backup.sqlite");
    let recovered = fixture.directory.path().join("recovered.sqlite");
    let new_generation = "80000000-0000-4000-8000-000000000002";
    RoundStore::backup(&fixture.database, &backup, &fixture.identity)
        .await
        .unwrap();
    RoundStore::restore(&backup, &recovered, &fixture.identity, new_generation)
        .await
        .unwrap();
    let mut identity = fixture.identity.clone();
    identity.data_generation = new_generation.to_owned();
    let mut restored = RoundStore::open(&recovered, &identity).await.unwrap();
    assert_eq!(
        restored.rebuild_task_projection(PROJECT).await.unwrap(),
        checkpoint
    );
    let repeated = restored
        .append_event(OPERATOR_SCOPE, request)
        .await
        .unwrap();
    assert!(repeated.replayed);
    assert_eq!(
        (repeated.sequence, repeated.task_version),
        (original.sequence, original.task_version)
    );
    assert_eq!(count_events(&fixture).await, 1);
    restored.close().await.unwrap();
    store.close().await.unwrap();
}

#[tokio::test]
async fn report_sources_are_sealed_with_their_revision() {
    use sqlx::Connection;

    let (fixture, _store) = Fixture::new().await;
    let mut control = fixture.inspect_synthetic().await;
    for evidence in ["initial", "late"] {
        sqlx::query(
            "INSERT INTO evidence(
               project_id,evidence_id,kind,source_id,principal_id,trust_level,content_hash,captured_at
             ) VALUES (?, ?, 'test', ?, ?, 'observed', zeroblob(32), '2026-11-18T02:36:00Z')",
        )
        .bind(PROJECT)
        .bind(evidence)
        .bind(OPERATOR_SCOPE.source_id)
        .bind(OPERATOR_SCOPE.principal_id)
        .execute(&mut control)
        .await.unwrap();
    }
    let attach = "INSERT INTO report_sources VALUES (?, 'report', ?, ?)";
    let report = "INSERT INTO development_reports(
        project_id,report_id,development_session_id,revision,cutoff_sequence,sections_json,
        coverage_json,content_hash) VALUES (?, 'report', ?, ?, ?, '{}', '{}', zeroblob(32))";
    let mut tx = control.begin().await.unwrap();
    sqlx::query(attach)
        .bind(PROJECT)
        .bind(1_i64)
        .bind("initial")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(report)
        .bind(PROJECT)
        .bind(SESSION)
        .bind(1_i64)
        .bind(0_i64)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert!(
        sqlx::query(attach)
            .bind(PROJECT)
            .bind(1_i64)
            .bind("late")
            .execute(&mut control)
            .await
            .is_err()
    );
    assert!(
        sqlx::query(report)
            .bind(PROJECT)
            .bind(SESSION)
            .bind(2_i64)
            .bind(1_i64)
            .execute(&mut control)
            .await
            .is_err()
    );
    let sources: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM report_sources")
        .fetch_one(&mut control)
        .await
        .unwrap();
    assert_eq!(sources, 1);
}
