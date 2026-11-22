//! Exact-origin HTTP boundary for the trusted local ROUND launcher.
//!
//! The launcher owns pipe delivery of `bootstrap` and validates the database
//! identity before constructing this router. No request can select its audience.

pub(crate) mod browser;
pub(crate) mod ingest;
mod replay;
pub(crate) mod reports;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{DefaultBodyLimit, Extension, Request, State, rejection::JsonRejection};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, watch};

const BOOTSTRAP_LIFETIME: Duration = Duration::from_secs(60);
const TOKEN_LIFETIME: Duration = Duration::from_secs(300);
const BOOTSTRAP_BODY_LIMIT: usize = 256;

pub(crate) type StoreSlot = Arc<tokio::sync::Mutex<Option<crate::RoundStore>>>;

pub(crate) struct RouterOptions {
    pub authority: String,
    pub identity: crate::StoreIdentity,
    pub project_id: Option<String>,
    pub bootstrap: [u8; 32],
    pub adapter: Option<ingest::AdapterOptions>,
    pub report_writer: Option<reports::ReportWriterOptions>,
    pub browser: Option<Arc<browser::Browser>>,
    pub closing: watch::Receiver<bool>,
}

struct HttpState {
    // The token table belongs to this immutable audience: environment, instance,
    // data generation, exact origin and optional project. No claim is read from
    // the credential or request body; every issued token has only read access.
    authority: String,
    origin: String,
    identity: crate::StoreIdentity,
    project_id: Option<String>,
    store: StoreSlot,
    replay_reader: Option<StoreSlot>,
    stream_reader: Option<StoreSlot>,
    auth: Mutex<AuthState>,
    adapter: Option<Arc<ingest::Credential>>,
    event_writes: Option<mpsc::Sender<ingest::PendingWrite>>,
    report_writer: Option<reports::Credential>,
    browser: Option<Arc<browser::Browser>>,
    commit_watch: watch::Sender<u64>,
    closing: watch::Receiver<bool>,
}

impl HttpState {
    fn replay_store(&self) -> &StoreSlot {
        self.replay_reader.as_ref().unwrap_or(&self.store)
    }

    fn stream_store(&self) -> &StoreSlot {
        self.stream_reader
            .as_ref()
            .unwrap_or_else(|| self.replay_store())
    }
}

#[derive(Clone)]
struct RequestContext {
    request_id: String,
}

struct Token {
    digest: [u8; 32],
    expires_at: Instant,
}

struct AuthState {
    bootstrap_digest: Option<[u8; 32]>,
    bootstrap_expires_at: Instant,
    token: Option<Token>,
}

impl AuthState {
    fn new(bootstrap: &[u8; 32], now: Instant) -> Self {
        Self {
            bootstrap_digest: Some(secret_digest(bootstrap)),
            bootstrap_expires_at: now + BOOTSTRAP_LIFETIME,
            token: None,
        }
    }

    // Caller holds the one shared mutex through both consumption and issuance.
    fn exchange(&mut self, nonce: &[u8; 32], token_digest: [u8; 32], now: Instant) -> bool {
        if now >= self.bootstrap_expires_at {
            self.bootstrap_digest = None;
            return false;
        }
        let Some(expected) = self.bootstrap_digest.as_ref() else {
            return false;
        };
        if !digest_matches(expected, &secret_digest(nonce)) {
            return false;
        }
        self.bootstrap_digest = None;
        self.token = Some(Token {
            digest: token_digest,
            expires_at: now + TOKEN_LIFETIME,
        });
        true
    }

    fn accepts(&mut self, candidate: &[u8; 32], now: Instant) -> bool {
        let Some(token) = self.token.as_ref() else {
            return false;
        };
        if now >= token.expires_at {
            self.token = None;
            return false;
        }
        digest_matches(&token.digest, &secret_digest(candidate))
    }
}

pub(crate) fn router(
    mut options: RouterOptions,
    store: StoreSlot,
    replay_reader: Option<StoreSlot>,
    stream_reader: Option<StoreSlot>,
) -> (Router, ingest::EventWriter) {
    let auth = AuthState::new(&options.bootstrap, Instant::now());
    options.bootstrap.fill(0);
    let report_writer = options.report_writer.map(|writer| {
        reports::Credential::from_options(writer, &options.identity, options.project_id.as_deref())
    });
    let commit_watch = watch::channel(0).0;
    let (event_writes, writer) = ingest::EventWriter::new(Arc::clone(&store), commit_watch.clone());
    let state = Arc::new(HttpState {
        origin: format!("http://{}", options.authority),
        authority: options.authority,
        identity: options.identity,
        project_id: options.project_id,
        store,
        replay_reader,
        stream_reader,
        auth: Mutex::new(auth),
        browser: options.browser,
        adapter: options
            .adapter
            .map(|options| Arc::new(ingest::Credential::from_options(options))),
        event_writes: Some(event_writes),
        report_writer,
        commit_watch,
        closing: options.closing,
    });

    (routes(state), writer)
}

fn routes(state: Arc<HttpState>) -> Router {
    Router::new()
        .route("/", get(browser::index))
        .route("/assets/app.js", get(browser::javascript))
        .route("/assets/app.css", get(browser::stylesheet))
        .route(
            "/api/v1/auth/pairing/request",
            post(browser::request).layer(DefaultBodyLimit::max(BOOTSTRAP_BODY_LIMIT)),
        )
        .route(
            "/api/v1/auth/pairing/claim",
            post(browser::claim).layer(DefaultBodyLimit::max(BOOTSTRAP_BODY_LIMIT)),
        )
        .route("/api/v1/system/health", get(health))
        .route(
            "/api/v1/auth/bootstrap",
            post(bootstrap).layer(DefaultBodyLimit::max(BOOTSTRAP_BODY_LIMIT)),
        )
        .route(
            "/api/v1/sessions/{session_id}/events",
            post(ingest::append).layer(DefaultBodyLimit::max(64 * 1024)),
        )
        .route("/api/v1/project/overview", get(replay::overview))
        .route(
            "/api/v1/sessions",
            get(reports::sessions).post(reports::create),
        )
        .route("/api/v1/sessions/{session_id}", get(reports::session))
        .route("/api/v1/sessions/{session_id}/report", get(reports::report))
        .route(
            "/api/v1/sessions/{session_id}/finalize",
            post(reports::finalize),
        )
        .route("/api/v1/git/pull-requests", get(replay::pull_requests))
        .route("/api/v1/events/stream", get(replay::stream))
        .route("/api/v1/system/status", get(status))
        .route("/api/v1/project", get(project))
        .fallback(not_found)
        .method_not_allowed_fallback(method_not_allowed)
        .layer(middleware::from_fn_with_state(state.clone(), boundary))
        .with_state(state)
}

async fn boundary(
    State(state): State<Arc<HttpState>>,
    mut request: Request,
    next: Next,
) -> Response {
    let mut request_bytes = [0u8; 16];
    if getrandom::fill(&mut request_bytes).is_err() {
        return no_store(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "UNAVAILABLE",
            "unavailable",
        ));
    }
    let context = RequestContext {
        request_id: hex::encode(request_bytes),
    };

    // Compare serialized values exactly: aliases, lists, duplicates and rewritten
    // ports cannot name this audience. Forwarded/proxy headers are never consulted.
    let valid_host = valid_authority(&state.authority)
        && single_header(request.headers(), header::HOST.as_str())
            .is_some_and(|host| host == state.authority.as_bytes());
    let valid_target = request.uri().authority().is_none_or(|authority| {
        authority.as_str() == state.authority && request.uri().scheme_str() == Some("http")
    });
    let origin_required = request.method() == axum::http::Method::POST
        && matches!(
            request.uri().path(),
            "/api/v1/auth/bootstrap"
                | "/api/v1/auth/pairing/request"
                | "/api/v1/auth/pairing/claim"
        );
    let valid_origin = valid_origin(request.headers(), &state.origin, origin_required);
    let response = if !valid_host || !valid_target || !valid_origin {
        error(StatusCode::FORBIDDEN, "FORBIDDEN", &context.request_id)
    } else {
        request.extensions_mut().insert(context);
        next.run(request).await
    };
    no_store(response)
}

fn valid_authority(authority: &str) -> bool {
    let Some(port) = authority.strip_prefix("127.0.0.1:") else {
        return false;
    };
    port.parse::<u16>()
        .is_ok_and(|number| number != 0 && number.to_string() == port)
}

fn single_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a [u8]> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return None;
    }
    Some(first.as_bytes())
}

fn valid_origin(headers: &HeaderMap, expected: &str, required: bool) -> bool {
    if !headers.contains_key(header::ORIGIN) {
        return !required;
    }
    single_header(headers, header::ORIGIN.as_str())
        .is_some_and(|origin| origin == expected.as_bytes())
}

fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
        .headers_mut()
        .insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

async fn health() -> Json<Value> {
    Json(json!({ "alive": true }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BootstrapRequest {
    nonce: String,
}

async fn bootstrap(
    State(state): State<Arc<HttpState>>,
    Extension(context): Extension<RequestContext>,
    body: Result<Json<BootstrapRequest>, JsonRejection>,
) -> Response {
    let body = match body {
        Ok(Json(body)) => body,
        Err(rejection) => {
            let (status, code) = if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
                (StatusCode::PAYLOAD_TOO_LARGE, "REQUEST_TOO_LARGE")
            } else {
                (StatusCode::BAD_REQUEST, "INVALID_REQUEST")
            };
            return error(status, code, &context.request_id);
        }
    };
    let Some(nonce) = decode_secret(&body.nonce) else {
        return unauthorized(&context);
    };
    let mut secret = [0u8; 32];
    if getrandom::fill(&mut secret).is_err() {
        return unavailable(&context);
    }
    let observed_at = {
        let mut slot = state.store.lock().await;
        let Some(store) = slot.as_mut() else {
            return unavailable(&context);
        };
        match store.observation_time().await {
            Ok(time) => time,
            Err(_) => return unavailable(&context),
        }
    };
    let issued = match state.auth.lock() {
        Ok(mut auth) => auth.exchange(&nonce, secret_digest(&secret), Instant::now()),
        Err(_) => return unavailable(&context),
    };
    if !issued {
        return unauthorized(&context);
    }
    let token = hex::encode(secret);
    secret.fill(0);
    envelope(
        &state,
        &context,
        observed_at,
        None,
        json!({
            "token": token,
            "token_type": "Bearer",
            "expires_in_seconds": TOKEN_LIFETIME.as_secs(),
            "role": "read_only"
        }),
    )
}

async fn status(
    State(state): State<Arc<HttpState>>,
    Extension(context): Extension<RequestContext>,
    headers: HeaderMap,
) -> Response {
    if !authenticated(&state, &headers) {
        return unauthorized(&context);
    }
    let (observed_at, watermark) = {
        let mut slot = state.store.lock().await;
        let Some(store) = slot.as_mut() else {
            return unavailable(&context);
        };
        if let Some(project_id) = state.project_id.as_deref() {
            match store.observe_scope(project_id).await {
                Ok(Some(scope)) => (scope.observed_at, Some(scope.watermark)),
                Ok(None) | Err(_) => return unavailable(&context),
            }
        } else {
            match store.observation_time().await {
                Ok(time) => (time, None),
                Err(_) => return unavailable(&context),
            }
        }
    };
    envelope(
        &state,
        &context,
        observed_at,
        watermark,
        json!({
            "database_ready": true,
            "projection_ready": null,
            "recent_error": null,
            "role": "read_only"
        }),
    )
}

async fn project(
    State(state): State<Arc<HttpState>>,
    Extension(context): Extension<RequestContext>,
    headers: HeaderMap,
) -> Response {
    if !authenticated(&state, &headers) {
        return unauthorized(&context);
    }
    let Some(project_id) = state.project_id.as_deref() else {
        return error(StatusCode::FORBIDDEN, "FORBIDDEN", &context.request_id);
    };
    let scope = {
        let mut slot = state.store.lock().await;
        let Some(store) = slot.as_mut() else {
            return unavailable(&context);
        };
        match store.observe_scope(project_id).await {
            Ok(Some(scope)) => scope,
            Ok(None) => return error(StatusCode::NOT_FOUND, "NOT_FOUND", &context.request_id),
            Err(_) => return unavailable(&context),
        }
    };
    envelope(
        &state,
        &context,
        scope.observed_at,
        Some(scope.watermark),
        json!({
            "project_id": project_id,
            "name": scope.name,
            "repository_id": scope.repository_id,
            "phase_reference": null
        }),
    )
}

fn authenticated(state: &HttpState, headers: &HeaderMap) -> bool {
    let Some(raw) = single_header(headers, header::AUTHORIZATION.as_str()) else {
        return false;
    };
    let Some(raw) = raw.strip_prefix(b"Bearer ") else {
        return false;
    };
    // Only the canonical representation issued by this process is accepted.
    if !raw
        .iter()
        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte))
    {
        return false;
    }
    let Ok(raw) = std::str::from_utf8(raw) else {
        return false;
    };
    let Some(candidate) = decode_secret(raw) else {
        return false;
    };
    let now = Instant::now();
    let native = match state.auth.lock() {
        Ok(mut auth) => auth.accepts(&candidate, now),
        Err(_) => false,
    };
    native
        || state
            .browser
            .as_ref()
            .is_some_and(|browser| browser.accepts(&candidate, now))
}

fn decode_secret(value: &str) -> Option<[u8; 32]> {
    if value.len() != 64 {
        return None;
    }
    let mut decoded = [0u8; 32];
    hex::decode_to_slice(value, &mut decoded).ok()?;
    Some(decoded)
}

fn secret_digest(secret: &[u8; 32]) -> [u8; 32] {
    Sha256::digest(secret).into()
}

fn digest_matches(left: &[u8; 32], right: &[u8; 32]) -> bool {
    // Always visit every digest byte without data-dependent short circuiting.
    // black_box is a best-effort optimization barrier, not a formally audited
    // constant-time primitive. No variable-length secret comparison is used.
    let mut difference = 0u8;
    for index in 0..32 {
        difference |= std::hint::black_box(left[index] ^ right[index]);
    }
    std::hint::black_box(difference) == 0
}

fn envelope(
    state: &HttpState,
    context: &RequestContext,
    observed_at: String,
    watermark: Option<i64>,
    data: Value,
) -> Response {
    Json(json!({
        "request_id": context.request_id,
        "instance_id": state.identity.instance_id,
        "environment": state.identity.environment.as_str(),
        "project_id": state.project_id,
        "data_generation": state.identity.data_generation,
        "schema_version": 1,
        "observed_at": observed_at,
        "snapshot_watermark": watermark.map(|value| value.to_string()),
        "data": data
    }))
    .into_response()
}

fn unauthorized(context: &RequestContext) -> Response {
    let mut response = error(
        StatusCode::UNAUTHORIZED,
        "UNAUTHORIZED",
        &context.request_id,
    );
    response
        .headers_mut()
        .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}

fn unavailable(context: &RequestContext) -> Response {
    error(
        StatusCode::SERVICE_UNAVAILABLE,
        "UNAVAILABLE",
        &context.request_id,
    )
}

fn error(status: StatusCode, code: &'static str, request_id: &str) -> Response {
    let message = match status {
        StatusCode::UNAUTHORIZED => "Authentication required",
        StatusCode::FORBIDDEN => "Request not permitted",
        StatusCode::NOT_FOUND => "Resource unavailable",
        StatusCode::METHOD_NOT_ALLOWED => "Method not available",
        StatusCode::SERVICE_UNAVAILABLE => "Service unavailable",
        _ => "Request not accepted",
    };
    (
        status,
        Json(json!({
            "code": code,
            "message": message,
            "request_id": request_id,
            "retryable": status == StatusCode::SERVICE_UNAVAILABLE
        })),
    )
        .into_response()
}

async fn not_found(Extension(context): Extension<RequestContext>) -> Response {
    error(StatusCode::NOT_FOUND, "NOT_FOUND", &context.request_id)
}

async fn method_not_allowed(Extension(context): Extension<RequestContext>) -> Response {
    error(
        StatusCode::METHOD_NOT_ALLOWED,
        "METHOD_NOT_ALLOWED",
        &context.request_id,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exchange_consumes_nonce_and_issues_exactly_one_token() {
        let now = Instant::now();
        let nonce = [7u8; 32];
        let first = [8u8; 32];
        let second = [9u8; 32];
        let mut auth = AuthState::new(&nonce, now);
        assert!(!auth.exchange(&[6u8; 32], secret_digest(&first), now));
        assert!(auth.exchange(&nonce, secret_digest(&first), now));
        assert!(!auth.exchange(&nonce, secret_digest(&second), now));
        assert!(auth.accepts(&first, now));
        assert!(!auth.accepts(&second, now));
        assert!(auth.bootstrap_digest.is_none());
    }

    #[test]
    fn bootstrap_and_token_expire_at_their_exact_deadline() {
        let now = Instant::now();
        let nonce = [7u8; 32];
        let candidate = [8u8; 32];
        let mut expired = AuthState::new(&nonce, now);
        assert!(!expired.exchange(&nonce, secret_digest(&candidate), now + BOOTSTRAP_LIFETIME));
        assert!(expired.bootstrap_digest.is_none());
        let mut auth = AuthState::new(&nonce, now);
        let issued_at = now + BOOTSTRAP_LIFETIME - Duration::from_nanos(1);
        assert!(auth.exchange(&nonce, secret_digest(&candidate), issued_at));
        assert!(auth.accepts(
            &candidate,
            issued_at + TOKEN_LIFETIME - Duration::from_nanos(1)
        ));
        assert!(!auth.accepts(&candidate, issued_at + TOKEN_LIFETIME));
        assert!(auth.token.is_none());
    }

    #[test]
    fn concurrent_exchange_has_one_winner_and_keeps_its_token() {
        let now = Instant::now();
        let nonce = [7u8; 32];
        let auth = Arc::new(Mutex::new(AuthState::new(&nonce, now)));
        let barrier = Arc::new(std::sync::Barrier::new(8));
        let workers: Vec<_> = (0u8..8)
            .map(|index| {
                let auth = auth.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    let token = [index; 32];
                    barrier.wait();
                    let won = auth
                        .lock()
                        .unwrap()
                        .exchange(&nonce, secret_digest(&token), now);
                    (won, token)
                })
            })
            .collect();
        let outcomes: Vec<_> = workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect();
        assert_eq!(outcomes.iter().filter(|(won, _)| *won).count(), 1);
        let mut auth = auth.lock().unwrap();
        for (won, token) in outcomes {
            assert_eq!(auth.accepts(&token, now), won);
        }
    }

    #[test]
    fn secret_decoding_requires_exactly_32_bytes() {
        assert_eq!(decode_secret(&"ab".repeat(32)), Some([0xab; 32]));
        assert_eq!(decode_secret(&"AB".repeat(32)), Some([0xab; 32]));
        assert!(decode_secret(&"ab".repeat(31)).is_none());
        assert!(decode_secret(&"ab".repeat(33)).is_none());
        assert!(decode_secret(&"zz".repeat(32)).is_none());
    }

    #[test]
    fn digest_comparison_checks_both_ends() {
        let expected = [0u8; 32];
        assert!(digest_matches(&expected, &expected));
        let mut first = expected;
        first[0] = 1;
        assert!(!digest_matches(&expected, &first));
        let mut last = expected;
        last[31] = 1;
        assert!(!digest_matches(&expected, &last));
    }

    #[test]
    fn origins_and_header_duplicates_fail_closed() {
        let mut headers = HeaderMap::new();
        let origin = "http://127.0.0.1:4310";
        assert!(valid_origin(&headers, origin, false));
        assert!(!valid_origin(&headers, origin, true));
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://127.0.0.1:4310"),
        );
        assert!(valid_origin(&headers, origin, true));
        assert!(!valid_origin(&headers, "http://127.0.0.1:4311", true));
        headers.append(
            header::ORIGIN,
            HeaderValue::from_static("http://127.0.0.1:4310"),
        );
        assert!(!valid_origin(&headers, origin, false));
        headers.append(header::HOST, HeaderValue::from_static("127.0.0.1:4310"));
        headers.append(header::HOST, HeaderValue::from_static("127.0.0.1:4310"));
        assert!(single_header(&headers, "host").is_none());
        headers.append(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer synthetic"),
        );
        headers.append(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer synthetic"),
        );
        assert!(single_header(&headers, "authorization").is_none());
    }

    #[test]
    fn authority_requires_the_exact_ipv4_loopback_and_a_canonical_port() {
        assert!(valid_authority("127.0.0.1:4310"));
        for invalid in [
            "localhost:4310",
            "0.0.0.0:4310",
            "[::1]:4310",
            "127.0.0.1:0",
            "127.0.0.1:04310",
            "127.0.0.1:65536",
            "127.0.0.1:4310 ",
        ] {
            assert!(!valid_authority(invalid));
        }
    }

    #[test]
    fn bootstrap_schema_rejects_duplicate_and_extra_fields() {
        assert!(serde_json::from_str::<BootstrapRequest>(r#"{"nonce":"a","nonce":"b"}"#).is_err());
        assert!(
            serde_json::from_str::<BootstrapRequest>(r#"{"nonce":"a","role":"owner"}"#).is_err()
        );
    }
}
