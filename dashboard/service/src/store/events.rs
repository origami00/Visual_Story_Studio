use serde::Serialize;
use serde_json::Value;
use sqlx::{Connection, SqliteConnection};

use super::canonical::{MAX_SAFE_INTEGER, parse_payload, sha256};
use super::{RoundStore, is_uuid};

const EVENT_SIZE_LIMIT: usize = 64 * 1024;

/// Identity already bound to a credential by the trusted caller. The store checks
/// the active source grant again in the transaction that accesses event receipts.
#[derive(Debug, Clone, Copy)]
pub struct EventScope<'a> {
    pub project_id: &'a str,
    pub source_id: &'a str,
    pub principal_id: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    AgentStarted,
    AgentTaskStarted,
    TaskStarted,
}

impl EventKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::AgentStarted => "agent.started",
            Self::AgentTaskStarted => "agent.task_started",
            Self::TaskStarted => "task.started",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct AgentExecution<'a> {
    pub agent_uuid: &'a str,
    pub agent_session_id: &'a str,
}

#[derive(Debug, Clone, Copy)]
pub struct EventInput<'a> {
    pub schema_version: i64,
    pub event_id: &'a str,
    pub kind: EventKind,
    pub idempotency_key: &'a str,
    pub development_session_id: &'a str,
    pub task_uuid: Option<&'a str>,
    pub agent: Option<AgentExecution<'a>>,
    pub occurred_at: &'a str,
    pub correlation_id: Option<&'a str>,
    pub source_epoch: Option<&'a str>,
    pub source_sequence: Option<i64>,
    pub expected_version: Option<i64>,
    pub payload_json: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventReceipt {
    pub sequence: i64,
    pub task_version: Option<i64>,
    pub replayed: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum EventWriteError {
    #[error("invalid event envelope: {0}")]
    InvalidEnvelope(&'static str),
    #[error("invalid event JSON")]
    InvalidPayload(#[from] serde_json::Error),
    #[error("event source or subject is outside the current grant")]
    Forbidden,
    #[error("idempotency key or event ID was reused")]
    IdempotencyConflict,
    #[error("task version differs from the expected version")]
    VersionConflict,
    #[error("task state does not allow the requested transition")]
    InvalidTransition,
    #[error("a required task has not been accepted")]
    DependencyPending,
    #[error("SQLite event write failed")]
    Sql(#[from] sqlx::Error),
}

// V1 uses fixed field order here, with sorted UTF-8 object keys in the payload.
// Server-assigned timestamps and sequence numbers are kept outside this encoding.
#[derive(Serialize)]
struct CanonicalEvent<'a> {
    schema_version: i64,
    event_id: &'a str,
    project_id: &'a str,
    source_id: &'a str,
    principal_id: &'a str,
    source_kind: &'a str,
    event_type: &'static str,
    idempotency_key: &'a str,
    development_session_id: &'a str,
    task_uuid: Option<&'a str>,
    agent: Option<AgentExecution<'a>>,
    occurred_at: &'a str,
    correlation_id: Option<&'a str>,
    source_epoch: Option<&'a str>,
    source_sequence: Option<i64>,
    expected_version: Option<i64>,
    payload: &'a Value,
}

impl EventInput<'_> {
    fn validated_payload(self) -> Result<Value, EventWriteError> {
        if self.schema_version != 1 || !is_uuid(self.event_id) {
            return Err(EventWriteError::InvalidEnvelope("event version or UUID"));
        }
        if self.idempotency_key.trim().is_empty()
            || !is_utc_time(self.occurred_at)
            || self.correlation_id.is_some_and(|value| !is_uuid(value))
        {
            return Err(EventWriteError::InvalidEnvelope(
                "key, time or correlation UUID",
            ));
        }
        if self
            .source_epoch
            .is_some_and(|value| value.trim().is_empty())
            || self.source_epoch.is_some() != self.source_sequence.is_some()
            || [self.source_sequence, self.expected_version]
                .into_iter()
                .flatten()
                .any(|value| !(0..=MAX_SAFE_INTEGER).contains(&value))
        {
            return Err(EventWriteError::InvalidEnvelope(
                "epoch, sequence or task version",
            ));
        }
        match self.kind {
            EventKind::AgentStarted
                if self.agent.is_some()
                    && self.task_uuid.is_none()
                    && self.expected_version.is_none() => {}
            EventKind::AgentTaskStarted if self.agent.is_some() && self.task_uuid.is_some() => {}
            EventKind::TaskStarted
                if self.task_uuid.is_some() && self.expected_version.is_some() => {}
            _ => return Err(EventWriteError::InvalidEnvelope("event subject or version")),
        }
        if self.payload_json.len() > EVENT_SIZE_LIMIT {
            return Err(EventWriteError::InvalidEnvelope("event exceeds 64 KiB"));
        }
        let payload = parse_payload(self.payload_json)?;
        if !payload.is_object() {
            return Err(EventWriteError::InvalidEnvelope(
                "payload must be a JSON object",
            ));
        }
        Ok(payload)
    }

    fn canonical(
        self,
        scope: EventScope<'_>,
        source_kind: &str,
        payload: &Value,
    ) -> Result<[u8; 32], EventWriteError> {
        let bytes = serde_json::to_vec(&CanonicalEvent {
            schema_version: self.schema_version,
            event_id: self.event_id,
            project_id: scope.project_id,
            source_id: scope.source_id,
            principal_id: scope.principal_id,
            source_kind,
            event_type: self.kind.as_str(),
            idempotency_key: self.idempotency_key,
            development_session_id: self.development_session_id,
            task_uuid: self.task_uuid,
            agent: self.agent,
            occurred_at: self.occurred_at,
            correlation_id: self.correlation_id,
            source_epoch: self.source_epoch,
            source_sequence: self.source_sequence,
            expected_version: self.expected_version,
            payload,
        })?;
        if bytes.len() > EVENT_SIZE_LIMIT {
            return Err(EventWriteError::InvalidEnvelope("event exceeds 64 KiB"));
        }
        Ok(sha256(&bytes))
    }
}

impl RoundStore {
    /// Bulk-imports valid synthetic historical events for the isolated scale fixture.
    /// This fixture bypasses live ingestion while preparing its disposable store.
    #[cfg(test)]
    pub(crate) async fn seed_scale_history(
        &mut self,
        scope: EventScope<'_>,
        sessions: &[(&str, AgentExecution<'_>)],
        count: usize,
    ) -> Result<(), EventWriteError> {
        let mut tx = self.connection.begin_with("BEGIN IMMEDIATE").await?;
        let occurred_at: String = sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%SZ','now')")
            .fetch_one(&mut *tx)
            .await?;
        for start in (1..=count).step_by(512) {
            let mut rows = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
                "INSERT INTO development_events(event_id,project_id,source_id,principal_id,event_type,schema_version,idempotency_key,canonical_hash,development_session_id,agent_session_id,agent_uuid,occurred_at,payload_json) ",
            );
            let mut values = Vec::with_capacity(512);
            for n in start..=(start + 511).min(count) {
                let (session, agent) = sessions[(n - 1) % sessions.len()];
                let id = format!("ee000000-0000-4000-8000-{n:012x}");
                let key = format!("scale-history-{n}");
                let event = EventInput {
                    schema_version: 1,
                    event_id: &id,
                    kind: EventKind::AgentStarted,
                    idempotency_key: &key,
                    development_session_id: session,
                    task_uuid: None,
                    agent: Some(agent),
                    occurred_at: &occurred_at,
                    correlation_id: None,
                    source_epoch: None,
                    source_sequence: None,
                    expected_version: None,
                    payload_json: "{}",
                };
                let hash = event.canonical(scope, "agent", &event.validated_payload()?)?;
                values.push((id, key, hash.to_vec(), session, agent));
            }
            rows.push_values(values, |mut row, (id, key, hash, session, agent)| {
                row.push_bind(id)
                    .push_bind(scope.project_id)
                    .push_bind(scope.source_id)
                    .push_bind(scope.principal_id)
                    .push_bind("agent.started")
                    .push_bind(1_i64)
                    .push_bind(key)
                    .push_bind(hash)
                    .push_bind(session)
                    .push_bind(agent.agent_session_id)
                    .push_bind(agent.agent_uuid)
                    .push_bind(occurred_at.as_str())
                    .push_bind("{}");
            });
            rows.build().execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Writes the event and any task projection transition in one transaction.
    pub async fn append_event(
        &mut self,
        scope: EventScope<'_>,
        event: EventInput<'_>,
    ) -> Result<EventReceipt, EventWriteError> {
        let payload = event.validated_payload()?;
        let mut tx = self.connection.begin_with("BEGIN IMMEDIATE").await?;

        let receipt = append_in_transaction(&mut tx, scope, event, &payload).await?;
        tx.commit().await?;
        Ok(receipt)
    }
}

#[cfg(windows)]
pub(crate) struct QueuedEvent<'a> {
    pub scope: EventScope<'a>,
    pub event: EventInput<'a>,
    pub expires_at: std::time::Instant,
}

#[cfg(windows)]
pub(crate) enum QueuedWriteError {
    Expired,
    Unavailable,
    Event(EventWriteError),
}

#[cfg(windows)]
pub(crate) struct BatchReceipts {
    pub entries: Vec<Result<EventReceipt, QueuedWriteError>>,
    #[cfg(test)]
    pub commit_requested_ms: u128,
}

#[cfg(windows)]
impl RoundStore {
    /// Return individual results only after the shared transaction is durable.
    pub(crate) async fn append_event_batch(
        &mut self,
        entries: &[QueuedEvent<'_>],
    ) -> Result<BatchReceipts, sqlx::Error> {
        use sqlx::Acquire;
        let payloads = entries
            .iter()
            .map(|entry| entry.event.validated_payload())
            .collect::<Vec<_>>();
        let mut transaction = self.connection.begin_with("BEGIN IMMEDIATE").await?;
        let mut receipts = Vec::with_capacity(entries.len());
        for (item, payload) in entries.iter().zip(payloads) {
            if std::time::Instant::now() >= item.expires_at {
                receipts.push(Err(QueuedWriteError::Expired));
                continue;
            }
            let payload = match payload {
                Ok(payload) => payload,
                Err(error) => {
                    receipts.push(Err(QueuedWriteError::Event(error)));
                    continue;
                }
            };
            let mut entry = transaction.begin().await?;
            match append_in_transaction(&mut entry, item.scope, item.event, &payload).await {
                Ok(receipt) => {
                    entry.commit().await?;
                    receipts.push(Ok(receipt));
                }
                Err(error) => {
                    entry.rollback().await?;
                    receipts.push(Err(QueuedWriteError::Event(error)));
                }
            }
        }
        #[cfg(test)]
        let commit_requested_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("load host clock")
            .as_millis();
        transaction.commit().await?;
        Ok(BatchReceipts {
            entries: receipts,
            #[cfg(test)]
            commit_requested_ms,
        })
    }
}

/// Stage the bound event and its projection in the caller's active write transaction.
async fn append_in_transaction(
    db: &mut SqliteConnection,
    scope: EventScope<'_>,
    event: EventInput<'_>,
    payload: &Value,
) -> Result<EventReceipt, EventWriteError> {
    let base_time = &event.occurred_at[..19];
    let parsed_time: Option<String> = sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%S', ?)")
        .bind(base_time)
        .fetch_one(&mut *db)
        .await?;
    if parsed_time.as_deref() != Some(base_time) {
        return Err(EventWriteError::InvalidEnvelope(
            "invalid UTC calendar date or time",
        ));
    }

    let source_kind: String = sqlx::query_scalar(
        "SELECT source_kind FROM event_sources
         WHERE project_id = ? AND source_id = ? AND principal_id = ? AND enabled = 1",
    )
    .bind(scope.project_id)
    .bind(scope.source_id)
    .bind(scope.principal_id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(EventWriteError::Forbidden)?;
    authorize_subject(db, scope, event, &source_kind).await?;

    let hash = event.canonical(scope, &source_kind, payload)?;
    if let Some(receipt) = replay_receipt(db, scope, event, &hash).await? {
        return Ok(receipt);
    }

    let task_version = new_task_version(db, scope, event).await?;
    let sequence: i64 = sqlx::query_scalar(
        "INSERT INTO development_events(
            event_id, project_id, source_id, principal_id, event_type, schema_version,
            idempotency_key, canonical_hash, task_uuid, development_session_id,
            agent_session_id, agent_uuid, occurred_at, correlation_id, source_epoch,
            source_sequence, payload_json, expected_version, result_task_version
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         RETURNING sequence_number",
    )
    .bind(event.event_id)
    .bind(scope.project_id)
    .bind(scope.source_id)
    .bind(scope.principal_id)
    .bind(event.kind.as_str())
    .bind(event.schema_version)
    .bind(event.idempotency_key)
    .bind(hash.as_slice())
    .bind(event.task_uuid)
    .bind(event.development_session_id)
    .bind(event.agent.map(|agent| agent.agent_session_id))
    .bind(event.agent.map(|agent| agent.agent_uuid))
    .bind(event.occurred_at)
    .bind(event.correlation_id)
    .bind(event.source_epoch)
    .bind(event.source_sequence)
    .bind(serde_json::to_string(payload)?)
    .bind(event.expected_version)
    .bind(task_version)
    .fetch_one(&mut *db)
    .await?;

    if let Some(task_version) = task_version {
        let changed = sqlx::query(
            "UPDATE task_projection
             SET status = 'in_progress', row_version = ?, last_event_sequence = ?
             WHERE project_id = ? AND task_uuid = ? AND row_version = ? AND status = 'ready'",
        )
        .bind(task_version)
        .bind(sequence)
        .bind(scope.project_id)
        .bind(event.task_uuid)
        .bind(event.expected_version)
        .execute(&mut *db)
        .await?;
        if changed.rows_affected() != 1 {
            return Err(EventWriteError::VersionConflict);
        }
    }

    Ok(EventReceipt {
        sequence,
        task_version,
        replayed: false,
    })
}

async fn authorize_subject(
    db: &mut SqliteConnection,
    scope: EventScope<'_>,
    event: EventInput<'_>,
    source_kind: &str,
) -> Result<(), EventWriteError> {
    match (source_kind, event.agent, event.kind) {
        ("agent", Some(agent), kind) => {
            let bound: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM agent_sessions AS sessions
                   WHERE sessions.project_id = ? AND sessions.agent_session_id = ?
                     AND sessions.agent_uuid = ? AND sessions.development_session_id = ?
                     AND sessions.principal_id = ?
                     AND (? OR EXISTS (SELECT 1 FROM agent_session_tasks AS assigned
                       WHERE assigned.project_id = sessions.project_id
                         AND assigned.agent_session_id = sessions.agent_session_id
                         AND assigned.development_session_id = sessions.development_session_id
                         AND assigned.task_uuid = ?)))",
            )
            .bind(scope.project_id)
            .bind(agent.agent_session_id)
            .bind(agent.agent_uuid)
            .bind(event.development_session_id)
            .bind(scope.principal_id)
            .bind(kind == EventKind::AgentStarted)
            .bind(event.task_uuid)
            .fetch_one(db)
            .await?;
            if !bound {
                return Err(EventWriteError::Forbidden);
            }
        }
        ("operator", None, EventKind::TaskStarted) => {
            let bound: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM development_session_tasks
                   WHERE project_id = ? AND development_session_id = ? AND task_uuid = ?)",
            )
            .bind(scope.project_id)
            .bind(event.development_session_id)
            .bind(event.task_uuid)
            .fetch_one(db)
            .await?;
            if !bound {
                return Err(EventWriteError::Forbidden);
            }
        }
        _ => return Err(EventWriteError::Forbidden),
    }
    Ok(())
}

async fn replay_receipt(
    db: &mut SqliteConnection,
    scope: EventScope<'_>,
    event: EventInput<'_>,
    hash: &[u8; 32],
) -> Result<Option<EventReceipt>, EventWriteError> {
    type ReceiptRow = (i64, Vec<u8>, Option<i64>);

    let by_id: Option<ReceiptRow> = sqlx::query_as(
        "SELECT sequence_number, canonical_hash, result_task_version FROM development_events
         WHERE event_id = ?",
    )
    .bind(event.event_id)
    .fetch_optional(&mut *db)
    .await?;
    let by_key: Option<i64> = sqlx::query_scalar(
        "SELECT sequence_number FROM development_events
         WHERE project_id = ? AND source_id = ? AND idempotency_key = ?",
    )
    .bind(scope.project_id)
    .bind(scope.source_id)
    .bind(event.idempotency_key)
    .fetch_optional(db)
    .await?;

    match (by_id, by_key) {
        (None, None) => Ok(None),
        (Some((sequence, prior_hash, task_version)), Some(key_sequence))
            if sequence == key_sequence && prior_hash.as_slice() == hash =>
        {
            Ok(Some(EventReceipt {
                sequence,
                task_version,
                replayed: true,
            }))
        }
        _ => Err(EventWriteError::IdempotencyConflict),
    }
}

async fn new_task_version(
    db: &mut SqliteConnection,
    scope: EventScope<'_>,
    event: EventInput<'_>,
) -> Result<Option<i64>, EventWriteError> {
    let Some(expected) = event.expected_version else {
        return Ok(None);
    };
    let (status, version): (String, i64) = sqlx::query_as(
        "SELECT status, row_version FROM task_projection WHERE project_id = ? AND task_uuid = ?",
    )
    .bind(scope.project_id)
    .bind(event.task_uuid)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(EventWriteError::Forbidden)?;
    if expected != version {
        return Err(EventWriteError::VersionConflict);
    }
    if event.kind != EventKind::TaskStarted {
        return Ok(None);
    }
    if status != "ready" || version == MAX_SAFE_INTEGER {
        return Err(EventWriteError::InvalidTransition);
    }
    let pending: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM task_dependencies AS dependency
           LEFT JOIN task_projection AS prerequisite
             ON prerequisite.project_id = dependency.project_id
            AND prerequisite.task_uuid = dependency.depends_on_uuid
           WHERE dependency.project_id = ? AND dependency.task_uuid = ?
             AND (prerequisite.status IS NULL
               OR prerequisite.status NOT IN ('accepted', 'done')))",
    )
    .bind(scope.project_id)
    .bind(event.task_uuid)
    .fetch_one(&mut *db)
    .await?;
    if pending {
        return Err(EventWriteError::DependencyPending);
    }
    Ok(Some(version + 1))
}

fn is_utc_time(value: &str) -> bool {
    let bytes = value.as_bytes();
    if !(20..=30).contains(&bytes.len()) || bytes.last() != Some(&b'Z') {
        return false;
    }
    let suffix = &bytes[19..bytes.len() - 1];
    if !suffix.is_empty()
        && (suffix.len() < 2 || suffix[0] != b'.' || !suffix[1..].iter().all(u8::is_ascii_digit))
    {
        return false;
    }
    bytes[..19]
        .iter()
        .enumerate()
        .all(|(index, byte)| match index {
            4 | 7 => *byte == b'-',
            10 => *byte == b'T',
            13 | 16 => *byte == b':',
            _ => byte.is_ascii_digit(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{
        EventSourceKind, InitialTaskStatus, NewDevelopmentSession, NewEventSource, NewProject,
        NewTask,
    };
    use sqlx::{
        Acquire,
        sqlite::{SqliteConnectOptions, SqliteJournalMode},
    };

    const PROJECT: &str = "10000000-0000-4000-8000-000000000001";
    const SESSION: &str = "30000000-0000-4000-8000-000000000001";
    const FIRST_TASK: &str = "50000000-0000-4000-8000-000000000001";
    const FAILING_TASK: &str = "50000000-0000-4000-8000-000000000002";
    const LAST_TASK: &str = "50000000-0000-4000-8000-000000000003";
    const SCOPE: EventScope<'static> = EventScope {
        project_id: PROJECT,
        source_id: "operator-source",
        principal_id: "operator-principal",
    };

    fn task_event(event_id: &'static str, task: &'static str) -> EventInput<'static> {
        EventInput {
            schema_version: 1,
            event_id,
            kind: EventKind::TaskStarted,
            idempotency_key: event_id,
            development_session_id: SESSION,
            task_uuid: Some(task),
            agent: None,
            occurred_at: "2026-11-22T07:00:00Z",
            correlation_id: None,
            source_epoch: None,
            source_sequence: None,
            expected_version: Some(0),
            payload_json: "{}",
        }
    }

    async fn count(db: &mut SqliteConnection) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM development_events")
            .fetch_one(db)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn savepoints_isolate_a_partial_projection_failure_until_durable_commit() {
        let dir = tempfile::tempdir().unwrap();
        let options = SqliteConnectOptions::new()
            .filename(dir.path().join("savepoints.sqlite"))
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal);
        let mut connection = SqliteConnection::connect_with(&options).await.unwrap();
        sqlx::raw_sql(include_str!("../../migrations/0001_round.sql"))
            .execute(&mut connection)
            .await
            .unwrap();
        let mut store = RoundStore::from_connection(connection);
        store
            .register_project(NewProject {
                project_id: PROJECT,
                repository_id: "scope",
                name: "Synthetic",
            })
            .await
            .unwrap();
        store
            .register_development_session(NewDevelopmentSession {
                project_id: PROJECT,
                session_id: SESSION,
                session_number: 1,
                initiator: SCOPE.principal_id,
            })
            .await
            .unwrap();
        store
            .register_event_source(NewEventSource {
                project_id: PROJECT,
                source_id: SCOPE.source_id,
                principal_id: SCOPE.principal_id,
                source_kind: EventSourceKind::Operator,
            })
            .await
            .unwrap();
        for task in [FIRST_TASK, FAILING_TASK, LAST_TASK] {
            store
                .register_task(NewTask {
                    project_id: PROJECT,
                    task_uuid: task,
                    task_id: task,
                    title: task,
                    initial_status: InitialTaskStatus::Ready,
                })
                .await
                .unwrap();
            store
                .assign_development_session_task(PROJECT, SESSION, task)
                .await
                .unwrap();
        }
        sqlx::query(
            "CREATE TRIGGER fail_projection BEFORE UPDATE OF status ON task_projection
             WHEN OLD.task_uuid = '50000000-0000-4000-8000-000000000002'
             BEGIN SELECT RAISE(ABORT, 'synthetic projection failure'); END",
        )
        .execute(&mut store.connection)
        .await
        .unwrap();

        let mut observer = SqliteConnection::connect_with(&options.read_only(true))
            .await
            .unwrap();
        let mut transaction = store
            .connection
            .begin_with("BEGIN IMMEDIATE")
            .await
            .unwrap();
        let first = task_event("60000000-0000-4000-8000-000000000001", FIRST_TASK);
        for replayed in [false, true] {
            let mut item = transaction.begin().await.unwrap();
            let receipt =
                append_in_transaction(&mut item, SCOPE, first, &first.validated_payload().unwrap())
                    .await
                    .unwrap();
            assert_eq!(
                receipt,
                EventReceipt {
                    sequence: 1,
                    task_version: Some(1),
                    replayed
                }
            );
            item.commit().await.unwrap();
        }

        let failure = task_event("60000000-0000-4000-8000-000000000002", FAILING_TASK);
        let mut item = transaction.begin().await.unwrap();
        let error = append_in_transaction(
            &mut item,
            SCOPE,
            failure,
            &failure.validated_payload().unwrap(),
        )
        .await
        .unwrap_err();
        assert!(matches!(error, EventWriteError::Sql(_)));
        assert_eq!(count(&mut item).await, 2);
        item.rollback().await.unwrap();
        assert_eq!(count(&mut transaction).await, 1);

        let last = task_event("60000000-0000-4000-8000-000000000003", LAST_TASK);
        let mut item = transaction.begin().await.unwrap();
        let receipt =
            append_in_transaction(&mut item, SCOPE, last, &last.validated_payload().unwrap())
                .await
                .unwrap();
        assert_eq!(receipt.sequence, 2);
        item.commit().await.unwrap();
        assert_eq!(count(&mut observer).await, 0);
        transaction.commit().await.unwrap();

        assert_eq!(count(&mut observer).await, 2);
        let version: i64 =
            sqlx::query_scalar("SELECT row_version FROM task_projection WHERE task_uuid = ?")
                .bind(FAILING_TASK)
                .fetch_one(&mut observer)
                .await
                .unwrap();
        assert_eq!(version, 0);

        #[cfg(windows)]
        {
            let now = std::time::Instant::now();
            let deadline = now + std::time::Duration::from_secs(60);
            let item = |event, expires_at| QueuedEvent {
                scope: SCOPE,
                event,
                expires_at,
            };
            let results = store
                .append_event_batch(&[
                    item(first, deadline),
                    item(failure, deadline),
                    item(last, now),
                ])
                .await
                .unwrap();
            assert!(matches!(
                results.entries.as_slice(),
                [
                    Ok(EventReceipt {
                        sequence: 1,
                        replayed: true,
                        ..
                    }),
                    Err(QueuedWriteError::Event(EventWriteError::Sql(_))),
                    Err(QueuedWriteError::Expired),
                ]
            ));
            assert_eq!(count(&mut observer).await, 2);

            sqlx::query("DROP TRIGGER fail_projection")
                .execute(&mut store.connection)
                .await
                .unwrap();
            let results = store
                .append_event_batch(&[item(failure, deadline), item(failure, deadline)])
                .await
                .unwrap();
            assert!(matches!(
                results.entries.as_slice(),
                [
                    Ok(EventReceipt {
                        sequence: 3,
                        replayed: false,
                        ..
                    }),
                    Ok(EventReceipt {
                        sequence: 3,
                        replayed: true,
                        ..
                    }),
                ]
            ));
            assert_eq!(count(&mut observer).await, 3);
        }
    }
}
