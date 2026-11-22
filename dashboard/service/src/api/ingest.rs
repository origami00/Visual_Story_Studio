use std::error::Error;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::to_bytes;
use axum::extract::{Extension, Path, Request, State, rejection::PathRejection};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use serde::Deserialize;
use serde_json::{error::Category, json, value::RawValue};
use tokio::sync::{mpsc, oneshot, watch};

use super::{
    HttpState, RequestContext, StoreSlot, decode_secret, digest_matches, envelope, error,
    secret_digest, single_header, unauthorized, unavailable, valid_origin,
};
use crate::store::{QueuedEvent, QueuedWriteError};
use crate::{AgentExecution, EventInput, EventKind, EventReceipt, EventScope, EventWriteError};

const ADAPTER_LIFETIME: Duration = Duration::from_secs(300);
const EVENT_REQUEST_LIMIT: usize = 64 * 1024;

/// One producer grant provisioned by the trusted native launcher for this instance.
pub struct AdapterOptions {
    pub project_id: String,
    pub source_id: String,
    pub principal_id: String,
    pub development_session_id: String,
    pub agent_uuid: String,
    pub agent_session_id: String,
    pub task_uuid: String,
    pub bearer: [u8; 32],
    pub csrf: [u8; 32],
}

pub(super) struct Credential {
    project_id: String,
    source_id: String,
    principal_id: String,
    development_session_id: String,
    agent_uuid: String,
    agent_session_id: String,
    task_uuid: String,
    bearer_digest: [u8; 32],
    csrf_digest: [u8; 32],
    expires_at: Instant,
}

impl Credential {
    pub(super) fn from_options(mut options: AdapterOptions) -> Self {
        let bearer_digest = secret_digest(&options.bearer);
        let csrf_digest = secret_digest(&options.csrf);
        options.bearer.fill(0);
        options.csrf.fill(0);
        Self {
            project_id: options.project_id,
            source_id: options.source_id,
            principal_id: options.principal_id,
            development_session_id: options.development_session_id,
            agent_uuid: options.agent_uuid,
            agent_session_id: options.agent_session_id,
            task_uuid: options.task_uuid,
            bearer_digest,
            csrf_digest,
            expires_at: Instant::now() + ADAPTER_LIFETIME,
        }
    }

    fn accepts_bearer(&self, headers: &HeaderMap) -> bool {
        Instant::now() < self.expires_at
            && single_header(headers, header::AUTHORIZATION.as_str())
                .and_then(|value| value.strip_prefix(b"Bearer "))
                .is_some_and(|value| matches_secret(&self.bearer_digest, value))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AppendRequest {
    schema_version: i64,
    event_id: String,
    kind: String,
    occurred_at: String,
    task_uuid: Option<String>,
    correlation_id: Option<String>,
    source_epoch: Option<String>,
    source_sequence: Option<i64>,
    expected_version: Option<i64>,
    payload: Box<RawValue>,
}

const WRITE_QUEUE_CAPACITY: usize = 128;
const WRITE_BATCH_LIMIT: usize = 32;

type WriteResponse = Result<(EventReceipt, String), QueuedWriteError>;

pub(super) struct PendingWrite {
    credential: Arc<Credential>,
    key: String,
    kind: EventKind,
    body: AppendRequest,
    reply: oneshot::Sender<WriteResponse>,
}

impl PendingWrite {
    fn event(&self) -> QueuedEvent<'_> {
        let credential = &self.credential;
        let body = &self.body;
        QueuedEvent {
            expires_at: credential.expires_at,
            scope: EventScope {
                project_id: &credential.project_id,
                source_id: &credential.source_id,
                principal_id: &credential.principal_id,
            },
            event: EventInput {
                schema_version: body.schema_version,
                event_id: &body.event_id,
                kind: self.kind,
                idempotency_key: &self.key,
                development_session_id: &credential.development_session_id,
                task_uuid: body.task_uuid.as_deref(),
                agent: Some(AgentExecution {
                    agent_uuid: &credential.agent_uuid,
                    agent_session_id: &credential.agent_session_id,
                }),
                occurred_at: &body.occurred_at,
                correlation_id: body.correlation_id.as_deref(),
                source_epoch: body.source_epoch.as_deref(),
                source_sequence: body.source_sequence,
                expected_version: body.expected_version,
                payload_json: body.payload.get(),
            },
        }
    }
}

pub(crate) struct EventWriter {
    store: StoreSlot,
    commit_watch: watch::Sender<u64>,
    pending: mpsc::Receiver<PendingWrite>,
}

impl EventWriter {
    pub(super) fn new(
        store: StoreSlot,
        commit_watch: watch::Sender<u64>,
    ) -> (mpsc::Sender<PendingWrite>, Self) {
        let (sender, pending) = mpsc::channel(WRITE_QUEUE_CAPACITY);
        (
            sender,
            Self {
                store,
                commit_watch,
                pending,
            },
        )
    }

    pub(crate) async fn run(mut self, mut stop: oneshot::Receiver<()>) {
        loop {
            let first = tokio::select! {
                biased;
                _ = &mut stop => break,
                next = self.pending.recv() => match next {
                    Some(item) => item,
                    None => break,
                },
            };
            let mut batch = Vec::with_capacity(WRITE_BATCH_LIMIT);
            batch.push(first);
            while batch.len() < WRITE_BATCH_LIMIT {
                match self.pending.try_recv() {
                    Ok(item) => batch.push(item),
                    Err(_) => break,
                }
            }
            batch.retain(|item| !item.reply.is_closed());
            let Some(deadline) = batch.iter().map(|item| item.credential.expires_at).max() else {
                continue;
            };
            let slot = tokio::select! {
                biased;
                _ = &mut stop => break,
                locked = tokio::time::timeout_at(deadline.into(), self.store.lock()) => locked,
            };
            match slot {
                Ok(slot) => self.write(slot, batch).await,
                Err(_) => {
                    for item in batch {
                        let _ = item.reply.send(Err(QueuedWriteError::Expired));
                    }
                }
            }
        }
    }

    async fn write(
        &self,
        mut slot: tokio::sync::MutexGuard<'_, Option<crate::RoundStore>>,
        mut batch: Vec<PendingWrite>,
    ) {
        batch.retain(|item| !item.reply.is_closed());
        if batch.is_empty() {
            return;
        }
        let result = match slot.as_mut() {
            Some(store) => {
                let events = batch.iter().map(PendingWrite::event).collect::<Vec<_>>();
                match store.observation_time().await {
                    Ok(observed) => store
                        .append_event_batch(&events)
                        .await
                        .ok()
                        .map(|receipts| (observed, receipts)),
                    Err(_) => None,
                }
            }
            None => None,
        };
        let Some((observed, receipts)) = result else {
            for item in batch {
                let _ = item.reply.send(Err(QueuedWriteError::Unavailable));
            }
            return;
        };
        if receipts
            .iter()
            .any(|r| matches!(r, Ok(receipt) if !receipt.replayed))
        {
            self.commit_watch
                .send_modify(|revision| *revision = revision.saturating_add(1));
        }
        drop(slot);
        for (item, receipt) in batch.into_iter().zip(receipts) {
            let _ = item
                .reply
                .send(receipt.map(|value| (value, observed.clone())));
        }
    }
}

pub(super) async fn append(
    State(state): State<Arc<HttpState>>,
    Extension(context): Extension<RequestContext>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Response {
    let forbidden = || error(StatusCode::FORBIDDEN, "FORBIDDEN", &context.request_id);
    let invalid_envelope = || {
        error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "INVALID_EVENT",
            &context.request_id,
        )
    };
    let headers = request.headers();
    if !valid_origin(headers, &state.origin, true) {
        return forbidden();
    }
    let Some(credential) = state.adapter.as_ref() else {
        return unauthorized(&context);
    };
    if !credential.accepts_bearer(headers) {
        return unauthorized(&context);
    }
    let Ok(Path(session_id)) = path else {
        return forbidden();
    };
    if !single_header(headers, "x-vss-csrf-token")
        .is_some_and(|value| matches_secret(&credential.csrf_digest, value))
        || state.project_id.as_deref() != Some(credential.project_id.as_str())
        || session_id != credential.development_session_id
    {
        return forbidden();
    }
    let Some(key) = idempotency_key(headers).map(str::to_owned) else {
        return invalid_envelope();
    };
    if !has_json_content_type(headers) {
        return error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "JSON_REQUIRED",
            &context.request_id,
        );
    }
    let expires_at = credential.expires_at.into();
    let bytes = match tokio::time::timeout_at(
        expires_at,
        to_bytes(request.into_body(), EVENT_REQUEST_LIMIT),
    )
    .await
    {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(cause))
            if cause
                .source()
                .is_some_and(|source| source.is::<http_body_util::LengthLimitError>()) =>
        {
            return error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "REQUEST_TOO_LARGE",
                &context.request_id,
            );
        }
        Ok(Err(_)) => {
            return error(
                StatusCode::BAD_REQUEST,
                "INVALID_REQUEST",
                &context.request_id,
            );
        }
        Err(_) => return unauthorized(&context),
    };
    // Serde structs may also deserialize from arrays. This endpoint takes one object.
    let first = bytes.iter().find(|byte| !byte.is_ascii_whitespace());
    let body: AppendRequest = match serde_json::from_slice(&bytes) {
        Ok(body) if first == Some(&b'{') => body,
        Ok(_) => return invalid_envelope(),
        Err(err) if err.classify() == Category::Data => return invalid_envelope(),
        Err(_) => {
            return error(
                StatusCode::BAD_REQUEST,
                "INVALID_REQUEST",
                &context.request_id,
            );
        }
    };
    if body
        .task_uuid
        .as_deref()
        .is_some_and(|task_uuid| task_uuid != credential.task_uuid)
    {
        return forbidden();
    }
    let kind = match body.kind.as_str() {
        "agent.started" => EventKind::AgentStarted,
        "agent.task_started" => EventKind::AgentTaskStarted,
        "task.started" => EventKind::TaskStarted,
        _ => return invalid_envelope(),
    };
    let Some(queue) = state.event_writes.as_ref() else {
        return unavailable(&context);
    };
    let event_id = body.event_id.clone();
    let (reply, outcome) = oneshot::channel();
    let item = PendingWrite {
        credential: Arc::clone(credential),
        key,
        kind,
        body,
        reply,
    };
    match tokio::time::timeout_at(expires_at, queue.send(item)).await {
        Ok(Ok(())) => (),
        Ok(Err(_)) => return unavailable(&context),
        Err(_) => return unauthorized(&context),
    }
    let (receipt, observed_at) = match outcome.await {
        Ok(Ok(result)) => result,
        Ok(Err(QueuedWriteError::Expired)) => return unauthorized(&context),
        Ok(Err(QueuedWriteError::Event(cause))) => return write_error(cause, &context),
        Ok(Err(QueuedWriteError::Unavailable)) | Err(_) => return unavailable(&context),
    };
    let status = if receipt.replayed {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    let mut response = envelope(
        &state,
        &context,
        observed_at,
        None,
        json!({
            "event_id": event_id,
            "sequence_number": receipt.sequence.to_string(),
            "task_version": receipt.task_version,
            "replayed": receipt.replayed
        }),
    );
    *response.status_mut() = status;
    response
}

fn matches_secret(digest: &[u8; 32], value: &[u8]) -> bool {
    if value.len() != 64
        || !value
            .iter()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte))
    {
        return false;
    }
    let Some(mut candidate) = std::str::from_utf8(value).ok().and_then(decode_secret) else {
        return false;
    };
    let accepted = digest_matches(digest, &secret_digest(&candidate));
    candidate.fill(0);
    accepted
}

fn idempotency_key(headers: &HeaderMap) -> Option<&str> {
    let raw = single_header(headers, "idempotency-key")?;
    if !(1..=128).contains(&raw.len())
        || !raw
            .iter()
            .all(|byte| byte.is_ascii_graphic() && *byte != b',')
    {
        return None;
    }
    std::str::from_utf8(raw).ok()
}

fn has_json_content_type(headers: &HeaderMap) -> bool {
    let Some(value) = single_header(headers, header::CONTENT_TYPE.as_str())
        .and_then(|value| std::str::from_utf8(value).ok())
    else {
        return false;
    };
    match value.split_once(';') {
        Some((media_type, parameter)) => {
            media_type.trim().eq_ignore_ascii_case("application/json")
                && parameter.trim().eq_ignore_ascii_case("charset=utf-8")
        }
        None => value.trim().eq_ignore_ascii_case("application/json"),
    }
}

fn write_error(cause: EventWriteError, context: &RequestContext) -> Response {
    let (status, code) = match cause {
        EventWriteError::InvalidEnvelope(_) | EventWriteError::InvalidPayload(_) => {
            (StatusCode::UNPROCESSABLE_ENTITY, "INVALID_EVENT")
        }
        EventWriteError::Forbidden => (StatusCode::FORBIDDEN, "FORBIDDEN"),
        EventWriteError::IdempotencyConflict => (StatusCode::CONFLICT, "IDEMPOTENCY_KEY_REUSED"),
        EventWriteError::VersionConflict => (StatusCode::CONFLICT, "EVENT_VERSION_CONFLICT"),
        EventWriteError::InvalidTransition => (StatusCode::CONFLICT, "INVALID_STATE_TRANSITION"),
        EventWriteError::DependencyPending => (StatusCode::CONFLICT, "DEPENDENCY_PENDING"),
        EventWriteError::Sql(_) => return unavailable(context),
    };
    error(status, code, &context.request_id)
}
