//! Project-scoped history and a separately provisioned native report operator.

use std::error::Error;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::to_bytes;
use axum::extract::{Extension, Path, Request, State, rejection::PathRejection};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::Response;
use serde::Deserialize;
use serde_json::{error::Category, json};

use super::{
    HttpState, RequestContext, authenticated, decode_secret, digest_matches, envelope, error,
    secret_digest, single_header, unauthorized, unavailable, valid_origin,
};
use crate::reports::{Binding, ReportError};

const WRITER_LIFETIME: Duration = Duration::from_secs(300);
const BODY_LIMIT: usize = 64 * 1024;

/// Supplied only by the trusted native launcher; never obtained through pairing
/// or derived from an Agent event producer's grant.
pub struct ReportWriterOptions {
    pub binding: Binding,
    pub bearer: [u8; 32],
    pub csrf: [u8; 32],
}

pub(super) struct Credential {
    binding: Binding,
    identity: crate::StoreIdentity,
    project: Option<String>,
    bearer_digest: [u8; 32],
    csrf_digest: [u8; 32],
    expires_at: Instant,
}

impl Credential {
    pub(super) fn from_options(
        mut options: ReportWriterOptions,
        identity: &crate::StoreIdentity,
        project: Option<&str>,
    ) -> Self {
        let bearer_digest = secret_digest(&options.bearer);
        let csrf_digest = secret_digest(&options.csrf);
        options.bearer.fill(0);
        options.csrf.fill(0);
        Self {
            binding: options.binding,
            identity: identity.clone(),
            project: project.map(str::to_owned),
            bearer_digest,
            csrf_digest,
            expires_at: Instant::now() + WRITER_LIFETIME,
        }
    }

    fn bearer(&self, headers: &HeaderMap) -> bool {
        Instant::now() < self.expires_at
            && single_header(headers, header::AUTHORIZATION.as_str())
                .and_then(|raw| raw.strip_prefix(b"Bearer "))
                .is_some_and(|raw| matches_secret(&self.bearer_digest, raw))
    }

    fn scope(&self, state: &HttpState) -> bool {
        self.identity == state.identity
            && self.project == state.project_id
            && state.project_id.as_deref() == Some(self.binding.project_id.as_str())
    }

    fn csrf(&self, headers: &HeaderMap) -> bool {
        single_header(headers, "x-csrf-token")
            .is_some_and(|raw| matches_secret(&self.csrf_digest, raw))
    }
}

fn matches_secret(expected: &[u8; 32], raw: &[u8]) -> bool {
    if raw.len() != 64
        || !raw
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
    {
        return false;
    }
    let Some(mut candidate) = std::str::from_utf8(raw).ok().and_then(decode_secret) else {
        return false;
    };
    let accepted = digest_matches(expected, &secret_digest(&candidate));
    candidate.fill(0);
    accepted
}

fn invalid(context: &RequestContext) -> Response {
    error(
        StatusCode::BAD_REQUEST,
        "INVALID_REQUEST",
        &context.request_id,
    )
}

fn forbidden(context: &RequestContext) -> Response {
    error(StatusCode::FORBIDDEN, "FORBIDDEN", &context.request_id)
}

fn report_error(cause: ReportError, context: &RequestContext) -> Response {
    let (status, code) = match cause {
        ReportError::Invalid => (StatusCode::UNPROCESSABLE_ENTITY, "INVALID_REPORT_REQUEST"),
        ReportError::Forbidden => (StatusCode::FORBIDDEN, "FORBIDDEN"),
        ReportError::NotFound => (StatusCode::NOT_FOUND, "NOT_FOUND"),
        ReportError::Conflict => (StatusCode::CONFLICT, "REPORT_CONFLICT"),
        ReportError::Limit => (StatusCode::PAYLOAD_TOO_LARGE, "REQUEST_TOO_LARGE"),
        ReportError::Unsupported => (StatusCode::UNPROCESSABLE_ENTITY, "UNSUPPORTED_REPORT"),
        ReportError::Database | ReportError::Integrity => return unavailable(context),
    };
    error(status, code, &context.request_id)
}

// Parse the wire representation directly so duplicate, unknown and encoded
// parameter names cannot silently select another interpretation or scope.
fn decimal(raw: &str) -> Option<u64> {
    if raw.is_empty()
        || raw.len() > 19
        || (raw.len() > 1 && raw.starts_with('0'))
        || !raw.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    raw.parse().ok()
}

fn list_query(query: Option<&str>) -> Option<(Option<i64>, u32)> {
    let mut before = None;
    let mut limit = None;
    if let Some(query) = query {
        for item in query.split('&') {
            let (name, value) = item.split_once('=')?;
            match name {
                "before" if before.is_none() => {
                    let value = i64::try_from(decimal(value)?).ok()?;
                    if value == 0 {
                        return None;
                    }
                    before = Some(value);
                }
                "limit" if limit.is_none() => {
                    let value = u32::try_from(decimal(value)?).ok()?;
                    if !(1..=100).contains(&value) {
                        return None;
                    }
                    limit = Some(value);
                }
                _ => return None,
            }
        }
    }
    Some((before, limit.unwrap_or(50)))
}

fn report_query(query: Option<&str>) -> Option<Option<u32>> {
    let Some(query) = query else {
        return Some(None);
    };
    let value = u32::try_from(decimal(query.strip_prefix("revision=")?)?).ok()?;
    (value != 0).then_some(Some(value))
}

fn readable_session_path(path: Result<Path<String>, PathRejection>) -> Option<String> {
    let Path(id) = path.ok()?;
    crate::reports::history_id(&id).then_some(id)
}
fn writable_session_path(path: Result<Path<String>, PathRejection>) -> Option<String> {
    let Path(id) = path.ok()?;
    crate::store::is_uuid(&id).then_some(id)
}

enum Read {
    Sessions { before: Option<i64>, limit: u32 },
    Session(String),
    Report(String, Option<u32>),
}

async fn read(
    state: &HttpState,
    context: &RequestContext,
    headers: &HeaderMap,
    query: Read,
) -> Response {
    if !authenticated(state, headers) {
        return unauthorized(context);
    }
    let Some(project) = state.project_id.as_deref() else {
        return forbidden(context);
    };
    let mut slot = state.store.lock().await;
    // Check again before touching the store and before releasing any result.
    if !authenticated(state, headers) {
        return unauthorized(context);
    }
    let Some(store) = slot.as_mut() else {
        return unavailable(context);
    };
    let scope = match store.observe_scope(project).await {
        Ok(Some(scope)) => scope,
        Ok(None) => return error(StatusCode::NOT_FOUND, "NOT_FOUND", &context.request_id),
        Err(_) => return unavailable(context),
    };
    let data = match query {
        Read::Sessions { before, limit } => crate::reports::sessions(store, project, before, limit)
            .await
            .map(|rows| {
                // A full page has a continuation even when it happens to be the
                // last page; the next request may return an empty collection.
                let next_before = (rows.len() == limit as usize)
                    .then(|| rows.last().map(|row| row.session_number.clone()))
                    .flatten();
                json!({ "sessions": rows, "next_before": next_before, "limit": limit })
            }),
        Read::Session(id) => crate::reports::session(store, project, &id)
            .await
            .map(|row| json!({ "session": row })),
        Read::Report(id, revision) => crate::reports::report(store, project, &id, revision)
            .await
            .map(|report| json!({ "report": report })),
    };
    if !authenticated(state, headers) {
        return unauthorized(context);
    }
    match data {
        Ok(data) => envelope(
            state,
            context,
            scope.observed_at,
            Some(scope.watermark),
            data,
        ),
        Err(cause) => report_error(cause, context),
    }
}

pub(super) async fn sessions(
    State(state): State<Arc<HttpState>>,
    Extension(context): Extension<RequestContext>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    if !authenticated(&state, &headers) {
        return unauthorized(&context);
    }
    let Some((before, limit)) = list_query(uri.query()) else {
        return invalid(&context);
    };
    read(&state, &context, &headers, Read::Sessions { before, limit }).await
}

pub(super) async fn session(
    State(state): State<Arc<HttpState>>,
    Extension(context): Extension<RequestContext>,
    path: Result<Path<String>, PathRejection>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    if !authenticated(&state, &headers) {
        return unauthorized(&context);
    }
    let Some(id) = readable_session_path(path) else {
        return invalid(&context);
    };
    if uri.query().is_some() {
        return invalid(&context);
    }
    read(&state, &context, &headers, Read::Session(id)).await
}

pub(super) async fn report(
    State(state): State<Arc<HttpState>>,
    Extension(context): Extension<RequestContext>,
    path: Result<Path<String>, PathRejection>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    if !authenticated(&state, &headers) {
        return unauthorized(&context);
    }
    let Some(id) = readable_session_path(path) else {
        return invalid(&context);
    };
    let Some(revision) = report_query(uri.query()) else {
        return invalid(&context);
    };
    read(&state, &context, &headers, Read::Report(id, revision)).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateRequest {
    session_id: String,
    task_uuids: Vec<String>,
    goal: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FinalizeRequest {
    expected_session_version: u32,
    summary: String,
    evidence_ids: Vec<String>,
    revise: bool,
}

fn idempotency_key(headers: &HeaderMap) -> Option<&str> {
    let raw = single_header(headers, "idempotency-key")?;
    if !(1..=128).contains(&raw.len()) || !raw.iter().all(|b| b.is_ascii_graphic() && *b != b',') {
        return None;
    }
    std::str::from_utf8(raw).ok()
}

fn json_content_type(headers: &HeaderMap) -> bool {
    let Some(raw) = single_header(headers, header::CONTENT_TYPE.as_str())
        .and_then(|raw| std::str::from_utf8(raw).ok())
    else {
        return false;
    };
    match raw.split_once(';') {
        Some((media, parameter)) => {
            media.trim().eq_ignore_ascii_case("application/json")
                && parameter.trim().eq_ignore_ascii_case("charset=utf-8")
        }
        None => raw.trim().eq_ignore_ascii_case("application/json"),
    }
}

pub(super) async fn create(
    State(state): State<Arc<HttpState>>,
    Extension(context): Extension<RequestContext>,
    request: Request,
) -> Response {
    write(&state, &context, None, request).await
}

pub(super) async fn finalize(
    State(state): State<Arc<HttpState>>,
    Extension(context): Extension<RequestContext>,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Response {
    let Some(id) = writable_session_path(path) else {
        return invalid(&context);
    };
    write(&state, &context, Some(id), request).await
}

async fn write(
    state: &HttpState,
    context: &RequestContext,
    session: Option<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    if !valid_origin(&headers, &state.origin, true) {
        return forbidden(context);
    }
    let Some(credential) = state.report_writer.as_ref() else {
        return unauthorized(context);
    };
    if !credential.bearer(&headers) {
        return unauthorized(context);
    }
    if !credential.scope(state) || !credential.csrf(&headers) {
        return forbidden(context);
    }
    if request.uri().query().is_some() {
        return invalid(context);
    }
    let Some(key) = idempotency_key(&headers).map(str::to_owned) else {
        return report_error(ReportError::Invalid, context);
    };
    if !json_content_type(&headers) {
        return error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "JSON_REQUIRED",
            &context.request_id,
        );
    }
    let deadline = credential.expires_at.into();
    let bytes =
        match tokio::time::timeout_at(deadline, to_bytes(request.into_body(), BODY_LIMIT)).await {
            Ok(Ok(bytes)) => bytes,
            Ok(Err(cause))
                if cause
                    .source()
                    .is_some_and(|source| source.is::<http_body_util::LengthLimitError>()) =>
            {
                return report_error(ReportError::Limit, context);
            }
            Ok(Err(_)) => return invalid(context),
            Err(_) => return unauthorized(context),
        };
    enum Input {
        Create(crate::reports::Create),
        Finalize(crate::reports::Finalize),
    }
    let parse = if session.is_none() {
        serde_json::from_slice::<CreateRequest>(&bytes).map(|body| {
            Input::Create(crate::reports::Create {
                session_id: body.session_id,
                task_uuids: body.task_uuids,
                goal: body.goal,
            })
        })
    } else {
        serde_json::from_slice::<FinalizeRequest>(&bytes).map(|body| {
            Input::Finalize(crate::reports::Finalize {
                expected_session_version: body.expected_session_version,
                summary: body.summary,
                evidence_ids: body.evidence_ids,
                revise: body.revise,
            })
        })
    };
    let input = match parse {
        Ok(input) if bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{') => input,
        Ok(_) => return report_error(ReportError::Invalid, context),
        Err(cause) if cause.classify() == Category::Data => {
            return report_error(ReportError::Invalid, context);
        }
        Err(_) => return invalid(context),
    };
    let identifiers = match &input {
        Input::Create(input) => &input.task_uuids,
        Input::Finalize(input) => &input.evidence_ids,
    };
    let unique: std::collections::HashSet<_> = identifiers.iter().collect();
    if unique.len() != identifiers.len() {
        return report_error(ReportError::Invalid, context);
    }
    let Ok(mut slot) = tokio::time::timeout_at(deadline, state.store.lock()).await else {
        return unauthorized(context);
    };
    // The same native grant is required after every wait. The report writer
    // independently rechecks the live operator/source/task grant in its transaction,
    // including when the idempotency key already has a receipt.
    if !credential.bearer(&headers) {
        return unauthorized(context);
    }
    if !credential.scope(state) || !credential.csrf(&headers) {
        return forbidden(context);
    }
    let Some(store) = slot.as_mut() else {
        return unavailable(context);
    };
    let observed_at = match store.observation_time().await {
        Ok(time) => time,
        Err(_) => return unavailable(context),
    };
    if !credential.bearer(&headers) {
        return unauthorized(context);
    }
    let created = session.is_none();
    let result = match input {
        Input::Create(input) => {
            crate::reports::create(store, &credential.binding, &key, &input).await
        }
        Input::Finalize(input) => {
            crate::reports::finalize(
                store,
                &credential.binding,
                session.as_deref().unwrap(),
                &key,
                &input,
            )
            .await
        }
    };
    let result = match result {
        Ok(result) => result,
        Err(cause) => return report_error(cause, context),
    };
    if !result.replayed {
        state
            .commit_watch
            .send_modify(|revision| *revision = revision.saturating_add(1));
    }
    let status = if created && !result.replayed {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    let mut response = envelope(
        state,
        context,
        observed_at,
        None,
        json!({ "result": result }),
    );
    *response.status_mut() = status;
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::HeaderValue;

    const SESSION: &str = "00000000-0000-4000-8000-000000000001";

    fn identity() -> crate::StoreIdentity {
        crate::StoreIdentity {
            app_identity: "synthetic".into(),
            environment: crate::Environment::Development,
            instance_id: "synthetic-instance".into(),
            data_generation: "synthetic-generation".into(),
        }
    }

    fn state(project: Option<&str>) -> Arc<HttpState> {
        let now = Instant::now();
        let mut auth = super::super::AuthState::new(&[7; 32], now);
        assert!(auth.exchange(&[7; 32], secret_digest(&[8; 32]), now));
        let identity = identity();
        let writer = Credential::from_options(
            ReportWriterOptions {
                binding: Binding {
                    project_id: "synthetic-a".into(),
                    source_id: "operator-source".into(),
                    principal_id: "operator".into(),
                    task_uuids: vec![SESSION.into()],
                },
                bearer: [9; 32],
                csrf: [10; 32],
            },
            &identity,
            project,
        );
        Arc::new(HttpState {
            authority: "127.0.0.1:4310".into(),
            origin: "http://127.0.0.1:4310".into(),
            identity,
            project_id: project.map(str::to_owned),
            store: Arc::new(tokio::sync::Mutex::new(None)),
            replay_reader: None,
            stream_reader: None,
            auth: std::sync::Mutex::new(auth),
            adapter: None,
            event_writes: None,
            report_writer: Some(writer),
            browser: None,
            commit_watch: tokio::sync::watch::channel(0).0,
            closing: tokio::sync::watch::channel(false).1,
        })
    }

    fn context() -> RequestContext {
        RequestContext {
            request_id: "synthetic-request".into(),
        }
    }

    fn headers(secret: u8) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {}", hex::encode([secret; 32]))).unwrap(),
        );
        headers
    }

    fn request(bearer: u8, body: &str) -> Request {
        let mut request = Request::builder()
            .method("POST")
            .uri("/api/v1/sessions")
            .header(header::ORIGIN, "http://127.0.0.1:4310")
            .header(header::CONTENT_TYPE, "application/json")
            .header("x-csrf-token", hex::encode([10; 32]))
            .header("idempotency-key", "synthetic-create-1")
            .body(Body::from(body.to_owned()))
            .unwrap();
        request.headers_mut().extend(headers(bearer));
        request
    }

    fn create_json() -> String {
        json!({"session_id":SESSION,"task_uuids":[SESSION],"goal":"synthetic"}).to_string()
    }

    #[test]
    fn decimal_queries_are_canonical_bounded_and_cannot_select_scope() {
        assert_eq!(list_query(None), Some((None, 50)));
        assert_eq!(
            list_query(Some("before=9223372036854775807&limit=100")),
            Some((Some(i64::MAX), 100))
        );
        assert_eq!(list_query(Some("limit=1&before=1")), Some((Some(1), 1)));
        for query in [
            "",
            "before=",
            "before=0",
            "before=00",
            "before=+1",
            "before=-1",
            "before=9223372036854775808",
            "before=%31",
            "before=1&before=2",
            "limit=0",
            "limit=101",
            "limit=1&limit=2",
            "project=synthetic-b",
        ] {
            assert!(list_query(Some(query)).is_none(), "{query}");
        }
        assert_eq!(report_query(None), Some(None));
        assert_eq!(
            report_query(Some("revision=4294967295")),
            Some(Some(u32::MAX))
        );
        for query in [
            "",
            "revision=0",
            "revision=01",
            "revision=4294967296",
            "revision=1&revision=2",
            "revision=1&project=other",
            "revision=%31",
        ] {
            assert!(report_query(Some(query)).is_none(), "{query}");
        }
    }

    #[test]
    fn schemas_reject_duplicate_fields_unknown_scope_and_array_forms() {
        for body in [
            r#"{"session_id":"a","session_id":"b","task_uuids":[],"goal":"a"}"#,
            r#"{"session_id":"a","task_uuids":[],"goal":"a","project_id":"other"}"#,
        ] {
            assert!(serde_json::from_str::<CreateRequest>(body).is_err());
        }
        for body in [
            r#"{"expected_session_version":0,"summary":"a","evidence_ids":[],"revise":false,"role":"owner"}"#,
            r#"{"expected_session_version":0,"summary":"a","evidence_ids":[],"revise":false,"revise":true}"#,
        ] {
            assert!(serde_json::from_str::<FinalizeRequest>(body).is_err());
        }
    }

    #[test]
    fn grant_is_short_lived_and_bound_to_exact_native_audience() {
        let mut state = state(Some("synthetic-a"));
        let state = Arc::get_mut(&mut state).unwrap();
        let credential = state.report_writer.as_ref().unwrap();
        assert!(credential.bearer(&headers(9)));
        assert!(!credential.bearer(&headers(8)));
        assert!(credential.scope(state));
        state.identity.environment = crate::Environment::Staging;
        assert!(!state.report_writer.as_ref().unwrap().scope(state));
        state.identity = identity();
        state.identity.instance_id = "another-instance".into();
        assert!(!state.report_writer.as_ref().unwrap().scope(state));
        state.identity = identity();
        state.identity.data_generation = "another-generation".into();
        assert!(!state.report_writer.as_ref().unwrap().scope(state));
        state.identity = identity();
        state.project_id = Some("synthetic-b".into());
        assert!(!state.report_writer.as_ref().unwrap().scope(state));
        state.report_writer.as_mut().unwrap().expires_at = Instant::now();
        assert!(!state.report_writer.as_ref().unwrap().bearer(&headers(9)));
    }

    #[tokio::test]
    async fn viewer_cannot_mutate_and_write_boundary_rejects_before_store() {
        let state = state(Some("synthetic-a"));
        assert_eq!(
            write(&state, &context(), None, request(8, &create_json()))
                .await
                .status(),
            StatusCode::UNAUTHORIZED
        );
        let mut missing_csrf = request(9, &create_json());
        missing_csrf.headers_mut().remove("x-csrf-token");
        assert_eq!(
            write(&state, &context(), None, missing_csrf).await.status(),
            StatusCode::FORBIDDEN
        );
        let mut duplicate = request(9, &create_json());
        duplicate.headers_mut().append(
            "x-csrf-token",
            HeaderValue::from_str(&hex::encode([10; 32])).unwrap(),
        );
        assert_eq!(
            write(&state, &context(), None, duplicate).await.status(),
            StatusCode::FORBIDDEN
        );
        let mut missing_origin = request(9, &create_json());
        missing_origin.headers_mut().remove(header::ORIGIN);
        assert_eq!(
            write(&state, &context(), None, missing_origin)
                .await
                .status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            write(&state, &context(), None, request(9, "{"))
                .await
                .status(),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            write(
                &state,
                &context(),
                None,
                request(
                    9,
                    r#"{"session_id":"a","task_uuids":[],"goal":"a","scope":"other"}"#
                )
            )
            .await
            .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            write(&state, &context(), None, request(9, r#"["a",[],"goal"]"#))
                .await
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        let duplicate_tasks =
            json!({"session_id":SESSION,"task_uuids":[SESSION,SESSION],"goal":"synthetic"});
        assert_eq!(
            write(
                &state,
                &context(),
                None,
                request(9, &duplicate_tasks.to_string())
            )
            .await
            .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        let mut key = request(9, &create_json());
        key.headers_mut()
            .append("idempotency-key", HeaderValue::from_static("another"));
        assert_eq!(
            write(&state, &context(), None, key).await.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            write(
                &state,
                &context(),
                None,
                request(9, &"x".repeat(BODY_LIMIT + 1))
            )
            .await
            .status(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
        assert_eq!(
            write(&state, &context(), None, request(9, &create_json()))
                .await
                .status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert!(state.store.lock().await.is_none());
    }

    #[tokio::test]
    async fn history_rechecks_viewer_after_waiting_for_store() {
        let state = state(Some("synthetic-a"));
        let guard = state.store.lock().await;
        let context = context();
        let headers = headers(8);
        let mut pending = std::pin::pin!(read(
            &state,
            &context,
            &headers,
            Read::Sessions {
                before: None,
                limit: 50
            }
        ));
        std::future::poll_fn(|cx| {
            assert!(std::future::Future::poll(pending.as_mut(), cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        state.auth.lock().unwrap().token = None;
        drop(guard);
        assert_eq!(pending.await.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn writer_expiry_during_store_wait_cannot_reach_mutation() {
        let mut state = state(Some("synthetic-a"));
        Arc::get_mut(&mut state)
            .unwrap()
            .report_writer
            .as_mut()
            .unwrap()
            .expires_at = Instant::now() + Duration::from_millis(50);
        let guard = state.store.lock().await;
        let context = context();
        let mut pending = std::pin::pin!(write(&state, &context, None, request(9, &create_json())));
        std::future::poll_fn(|cx| {
            assert!(std::future::Future::poll(pending.as_mut(), cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        tokio::time::sleep(Duration::from_millis(70)).await;
        drop(guard);
        assert_eq!(pending.await.status(), StatusCode::UNAUTHORIZED);
        assert!(state.store.lock().await.is_none());
    }

    struct Mounted {
        send: hyper::client::conn::http1::SendRequest<http_body_util::Full<hyper::body::Bytes>>,
        server: tokio::task::JoinHandle<()>,
        connection: tokio::task::JoinHandle<()>,
        authority: String,
    }

    impl Drop for Mounted {
        fn drop(&mut self) {
            self.server.abort();
            self.connection.abort();
        }
    }

    impl Mounted {
        async fn start(state: Arc<HttpState>) -> Self {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let state = Arc::try_unwrap(state).ok().unwrap();
            let state = Arc::new(HttpState {
                authority: address.to_string(),
                origin: format!("http://{address}"),
                ..state
            });
            // Exercise precisely the production route table and boundary middleware.
            let router = super::super::routes(state);
            let server = tokio::spawn(async move {
                axum::serve(listener, router).await.unwrap();
            });
            let stream = tokio::net::TcpStream::connect(address).await.unwrap();
            let (send, connection) =
                hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(stream))
                    .await
                    .unwrap();
            let connection = tokio::spawn(async move {
                connection.await.unwrap();
            });
            Self {
                send,
                server,
                connection,
                authority: address.to_string(),
            }
        }

        async fn request(
            &mut self,
            method: &str,
            path: &str,
            token: Option<u8>,
            origin: Option<&str>,
            body: &str,
        ) -> (StatusCode, serde_json::Value) {
            use http_body_util::BodyExt;
            let mut request = hyper::Request::builder()
                .method(method)
                .uri(path)
                .header(header::HOST, &self.authority)
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-csrf-token", hex::encode([10; 32]))
                .header("idempotency-key", "mounted-report-create");
            if let Some(secret) = token {
                request = request.header(
                    header::AUTHORIZATION,
                    format!("Bearer {}", hex::encode([secret; 32])),
                );
            }
            if let Some(origin) = origin {
                request = request.header(header::ORIGIN, origin);
            }
            let response = self
                .send
                .send_request(
                    request
                        .body(http_body_util::Full::new(hyper::body::Bytes::from(
                            body.to_owned(),
                        )))
                        .unwrap(),
                )
                .await
                .unwrap();
            let status = response.status();
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
            assert!(!response.headers().contains_key(header::SET_COOKIE));
            assert!(
                !response
                    .headers()
                    .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            );
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            (status, serde_json::from_slice(&bytes).unwrap())
        }
    }

    #[tokio::test]
    async fn mounted_history_and_write_routes_preserve_query_and_origin_boundaries() {
        use sqlx::Connection;
        const PROJECT: &str = "10000000-0000-4000-8000-000000000001";
        let mut state = state(Some(PROJECT));
        Arc::get_mut(&mut state)
            .unwrap()
            .report_writer
            .as_mut()
            .unwrap()
            .binding
            .project_id = PROJECT.into();
        let mut connection = sqlx::SqliteConnection::connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::raw_sql(include_str!("../../migrations/0001_round.sql"))
            .execute(&mut connection)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO projects(project_id,repository_id,name) VALUES (?, 'opaque', 'fixture')",
        )
        .bind(PROJECT)
        .execute(&mut connection)
        .await
        .unwrap();
        *state.store.lock().await = Some(crate::RoundStore::from_connection(connection));
        let mut mounted = Mounted::start(state).await;
        let (status, body) = mounted
            .request("GET", "/api/v1/sessions", Some(8), None, "")
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["project_id"], PROJECT);
        assert_eq!(
            body["data"],
            json!({"sessions":[], "next_before":null, "limit":50})
        );
        assert!(body["snapshot_watermark"].is_string());
        for path in [
            "/api/v1/sessions?before=0",
            "/api/v1/sessions?before=%31",
            "/api/v1/sessions?before=1&before=2",
            "/api/v1/sessions?limit=101",
            "/api/v1/sessions?project=other",
        ] {
            assert_eq!(
                mounted.request("GET", path, Some(8), None, "").await.0,
                StatusCode::BAD_REQUEST,
                "{path}"
            );
        }
        assert_eq!(
            mounted
                .request(
                    "GET",
                    "/api/v1/sessions?before=1&limit=100",
                    Some(8),
                    None,
                    ""
                )
                .await
                .0,
            StatusCode::OK
        );
        assert_eq!(
            mounted
                .request("GET", "/api/v1/sessions", None, None, "")
                .await
                .0,
            StatusCode::UNAUTHORIZED
        );
        for path in [
            format!("/api/v1/sessions/{SESSION}"),
            format!("/api/v1/sessions/{SESSION}/report"),
        ] {
            assert_eq!(
                mounted.request("GET", &path, Some(8), None, "").await.0,
                StatusCode::NOT_FOUND
            );
        }
        assert_eq!(
            mounted
                .request(
                    "GET",
                    &format!("/api/v1/sessions/{SESSION}/report?revision=1&revision=2"),
                    Some(8),
                    None,
                    ""
                )
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
        let origin = format!("http://{}", mounted.authority);
        assert_eq!(
            mounted
                .request("POST", "/api/v1/sessions", Some(9), None, &create_json())
                .await
                .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            mounted
                .request(
                    "POST",
                    "/api/v1/sessions",
                    Some(9),
                    Some("http://127.0.0.1:1"),
                    &create_json()
                )
                .await
                .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            mounted
                .request(
                    "POST",
                    "/api/v1/sessions",
                    Some(8),
                    Some(&origin),
                    &create_json()
                )
                .await
                .0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            mounted
                .request(
                    "POST",
                    "/api/v1/sessions?project=other",
                    Some(9),
                    Some(&origin),
                    &create_json()
                )
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
        // Correct transport authentication reaches the native operator check;
        // this empty fixture has no operator source, so it remains forbidden.
        assert_eq!(
            mounted
                .request(
                    "POST",
                    "/api/v1/sessions",
                    Some(9),
                    Some(&origin),
                    &create_json()
                )
                .await
                .0,
            StatusCode::FORBIDDEN
        );
    }
}
