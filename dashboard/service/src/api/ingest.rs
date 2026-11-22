use std::error::Error;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::to_bytes;
use axum::extract::{Extension, Path, Request, State, rejection::PathRejection};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use serde::Deserialize;
use serde_json::{error::Category, json, value::RawValue};

use super::{
    HttpState, RequestContext, decode_secret, digest_matches, envelope, error, secret_digest,
    single_header, unauthorized, unavailable, valid_origin,
};
use crate::{AgentExecution, EventInput, EventKind, EventScope, EventWriteError};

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

/// Test-only control for a sustained run with overlapping, normally expiring grants.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct LoadProbe {
    grants: std::sync::RwLock<[Option<Arc<Credential>>; 2]>,
}

#[cfg(test)]
impl LoadProbe {
    pub(crate) fn install(&self, options: AdapterOptions) {
        let mut grants = self.grants.write().expect("load grant lock");
        let previous = grants[0].take();
        grants[1] = previous;
        grants[0] = Some(Arc::new(Credential::from_options(options)));
    }

    fn credential(&self, headers: &HeaderMap) -> Option<Arc<Credential>> {
        self.grants
            .read()
            .expect("load grant lock")
            .iter()
            .flatten()
            .find(|grant| grant.accepts_bearer(headers))
            .cloned()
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

pub(super) async fn append(
    State(state): State<Arc<HttpState>>,
    Extension(context): Extension<RequestContext>,
    path: Result<Path<String>, PathRejection>,
    #[cfg(test)] probe: Option<Extension<Arc<LoadProbe>>>,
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
    let credential = state.adapter.as_ref();
    #[cfg(test)]
    let load_grant = probe.as_ref().and_then(|probe| probe.credential(headers));
    #[cfg(test)]
    let credential = load_grant.as_deref().or(credential);
    let Some(credential) = credential else {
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
    #[cfg(test)]
    let load_start = load_grant.is_some().then(Instant::now);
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
    let scope = EventScope {
        project_id: &credential.project_id,
        source_id: &credential.source_id,
        principal_id: &credential.principal_id,
    };
    let event = EventInput {
        schema_version: body.schema_version,
        event_id: &body.event_id,
        kind,
        idempotency_key: &key,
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
    };
    #[cfg(test)]
    let lock_timer = load_start.map(|_| Instant::now());
    #[cfg(test)]
    let writer_wait_us;
    let (receipt, observed_at) = {
        let Ok(mut slot) = tokio::time::timeout_at(expires_at, state.store.lock()).await else {
            return unauthorized(&context);
        };
        #[cfg(test)]
        {
            writer_wait_us = lock_timer.map(|start| start.elapsed().as_micros());
        }
        let Some(store) = slot.as_mut() else {
            return unavailable(&context);
        };
        let observed_at = match store.observation_time().await {
            Ok(time) => time,
            Err(_) => return unavailable(&context),
        };
        if Instant::now() >= credential.expires_at {
            return unauthorized(&context);
        }
        match store.append_event(scope, event).await {
            Ok(receipt) => (receipt, observed_at),
            Err(cause) => return write_error(cause, &context),
        }
    };
    // append_event returns after SQLite acknowledges COMMIT, before the SSE notification.
    #[cfg(test)]
    let timing = load_start.map(|start| {
        let processing_us = start.elapsed().as_micros();
        let committed_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("load host clock")
            .as_millis();
        (processing_us, committed_ms)
    });
    let status = if receipt.replayed {
        StatusCode::OK
    } else {
        state
            .commit_watch
            .send_modify(|revision| *revision = revision.saturating_add(1));
        StatusCode::CREATED
    };
    let mut response = envelope(
        &state,
        &context,
        observed_at,
        None,
        json!({
            "event_id": body.event_id,
            "sequence_number": receipt.sequence.to_string(),
            "task_version": receipt.task_version,
            "replayed": receipt.replayed
        }),
    );
    *response.status_mut() = status;
    #[cfg(test)]
    if let Some(wait_us) = writer_wait_us {
        response.headers_mut().insert(
            "x-vss-qa-writer-wait-us",
            wait_us.to_string().parse().unwrap(),
        );
    }
    #[cfg(test)]
    if let Some((processing_us, committed_ms)) = timing {
        response.headers_mut().insert(
            "x-vss-qa-processing-us",
            processing_us.to_string().parse().unwrap(),
        );
        response.headers_mut().insert(
            "x-vss-qa-committed-ms",
            committed_ms.to_string().parse().unwrap(),
        );
    }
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
