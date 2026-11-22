//! Authenticated ROUND snapshots and bounded replay of committed facts.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Extension, State};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream::unfold;
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use super::{
    HttpState, RequestContext, authenticated, envelope, error, single_header, unauthorized,
    unavailable,
};
use crate::store::{REPLAY_LIMIT, ReplayBatch, ReplayRow};

const GENERATION: &str = "x-vss-data-generation";
const SCOPE: &str = "x-vss-scope-binding";
const LAST_ID: &str = "last-event-id";
const POLL_INTERVAL: Duration = Duration::from_secs(1);

fn scope_binding(state: &HttpState, project: &str) -> String {
    // The launcher provides one local read-only viewer for this audience.
    // Version the viewer's grant and project filter independently of its token.
    let mut hash = Sha256::new();
    for part in [
        "round/local-viewer/read-only/project-filter/v1",
        state.identity.environment.as_str(),
        &state.identity.instance_id,
        project,
    ] {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part.as_bytes());
    }
    hex::encode(hash.finalize())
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

fn gone(context: &RequestContext) -> Response {
    error(StatusCode::GONE, "RESYNC_REQUIRED", &context.request_id)
}

pub(super) async fn overview(
    State(state): State<Arc<HttpState>>,
    Extension(context): Extension<RequestContext>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    if !authenticated(&state, &headers) {
        return unauthorized(&context);
    }
    let Some(project) = state.project_id.as_deref() else {
        return forbidden(&context);
    };
    if uri.query() != Some("snapshot=full") {
        return invalid(&context);
    }
    #[cfg(test)]
    let requested = Instant::now();
    #[cfg(test)]
    let acquired;
    let snapshot = {
        let mut slot = state.replay_store().lock().await;
        #[cfg(test)]
        {
            acquired = Instant::now();
        }
        let Some(store) = slot.as_mut() else {
            return unavailable(&context);
        };
        match store.round_snapshot(project).await {
            Ok(Some(snapshot)) => snapshot,
            Ok(None) => return forbidden(&context),
            Err(_) => return unavailable(&context),
        }
    };
    #[cfg(test)]
    let database_ms = acquired.elapsed().as_secs_f64() * 1000.0;
    if !authenticated(&state, &headers) {
        return unauthorized(&context);
    }
    #[cfg(test)]
    let read_timing = snapshot.read_timing;
    #[cfg(test)]
    let encode_started = Instant::now();
    let head = snapshot.bounds.head.to_string();
    let response = envelope(
        &state,
        &context,
        snapshot.observed_at,
        Some(snapshot.bounds.head),
        json!({
            "snapshot_id": context.request_id,
            "projection_version": 1,
            "watermark": head,
            "initial_cursor": head,
            "retention_floor": snapshot.bounds.floor.to_string(),
            "data_generation": state.identity.data_generation,
            "scope_binding": scope_binding(&state, project),
            "project": {
                "project_id": project,
                "name": snapshot.name,
                "repository_id": snapshot.repository_id
            },
            "tasks": snapshot.tasks,
            "sessions": snapshot.sessions,
            "evidence": snapshot.evidence,
            "github_pull_requests": snapshot.github_pull_requests,
        }),
    );
    #[cfg(test)]
    let response = {
        let lock_ms = acquired.duration_since(requested).as_secs_f64() * 1000.0;
        let encode_ms = encode_started.elapsed().as_secs_f64() * 1000.0;
        let timing = format!(
            "vss_lock;dur={lock_ms:.3}, vss_db;dur={database_ms:.3}, vss_json;dur={encode_ms:.3}, \
             vss_project;dur={:.3}, vss_tasks;dur={:.3}, vss_github;dur={:.3}",
            read_timing.project_ms, read_timing.tasks_ms, read_timing.github_ms,
        );
        let mut response = response;
        response.headers_mut().insert(
            "server-timing",
            axum::http::HeaderValue::from_str(&timing).expect("numeric snapshot timings"),
        );
        response
    };
    response
}

pub(super) async fn pull_requests(
    State(state): State<Arc<HttpState>>,
    Extension(context): Extension<RequestContext>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    if !authenticated(&state, &headers) {
        return unauthorized(&context);
    }
    let Some(project) = state.project_id.as_deref() else {
        return forbidden(&context);
    };
    // Scope is fixed by the launcher; request parameters cannot select a project.
    if uri.query().is_some() {
        return invalid(&context);
    }
    let snapshot = {
        let mut slot = state.replay_store().lock().await;
        let Some(store) = slot.as_mut() else {
            return unavailable(&context);
        };
        match store.github_snapshot(project).await {
            Ok(Some(snapshot)) => snapshot,
            Ok(None) => return forbidden(&context),
            Err(_) => return unavailable(&context),
        }
    };
    if !authenticated(&state, &headers) {
        return unauthorized(&context);
    }
    envelope(
        &state,
        &context,
        snapshot.observed_at,
        Some(snapshot.bounds.head),
        json!({ "pull_requests": snapshot.pull_requests }),
    )
}

fn cursor(query: Option<&str>, headers: &HeaderMap) -> Option<i64> {
    let raw = match (query, headers.contains_key(LAST_ID)) {
        (Some(query), false) => query.strip_prefix("after=")?,
        (None, true) => std::str::from_utf8(single_header(headers, LAST_ID)?).ok()?,
        _ => return None,
    };
    if raw.len() > 19
        || (raw.starts_with('0') && raw.len() > 1)
        || !raw.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    raw.parse().ok()
}

fn binding_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let raw = std::str::from_utf8(single_header(headers, name)?).ok()?;
    (!raw.is_empty() && raw.bytes().all(|b| b.is_ascii_graphic() && b != b',')).then_some(raw)
}

async fn replay(state: &HttpState, project: &str, after: i64) -> Result<Option<ReplayBatch>, ()> {
    let mut slot = state.stream_store().lock().await;
    let store = slot.as_mut().ok_or(())?;
    store.replay_after(project, after).await.map_err(|_| ())
}

pub(super) async fn stream(
    State(state): State<Arc<HttpState>>,
    Extension(context): Extension<RequestContext>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    if !authenticated(&state, &headers) {
        return unauthorized(&context);
    }
    let Some(project) = state.project_id.as_deref() else {
        return forbidden(&context);
    };
    let (Some(after), Some(generation), Some(scope)) = (
        cursor(uri.query(), &headers),
        binding_header(&headers, GENERATION),
        binding_header(&headers, SCOPE),
    ) else {
        return invalid(&context);
    };
    if generation != state.identity.data_generation || scope != scope_binding(&state, project) {
        return gone(&context);
    }

    // Register the wake before sampling the first page. Commits during a read
    // remain observable by changed(); a periodic read also handles other writers.
    let wake = state.commit_watch.subscribe();
    let closing = state.closing.clone();
    if *closing.borrow() {
        return unavailable(&context);
    }
    let batch = match replay(&state, project, after).await {
        Ok(Some(batch)) => batch,
        Ok(None) => return forbidden(&context),
        Err(()) => return unavailable(&context),
    };
    if !authenticated(&state, &headers) {
        return unauthorized(&context);
    }
    if after < batch.bounds.floor {
        return gone(&context);
    }
    if after > batch.bounds.head {
        return invalid(&context);
    }
    let mut viewer = HeaderMap::new();
    viewer.insert(
        header::AUTHORIZATION,
        headers[header::AUTHORIZATION].clone(),
    );
    let reader = Reader {
        project: project.to_owned(),
        generation: generation.to_owned(),
        scope: scope.to_owned(),
        state,
        viewer,
        wake,
        closing,
        after,
        page: Page::new(batch),
    };
    let frames = unfold(Some(reader), |reader| async {
        let mut reader = reader?;
        match reader.next().await {
            Frame::Normal(event) => Some((Ok::<_, Infallible>(event), Some(reader))),
            Frame::End => None,
            Frame::Resync => Some((
                Ok(Event::default().event("resync_required").data("{}")),
                None,
            )),
        }
    });
    Sse::new(frames)
        .keep_alive(KeepAlive::default())
        .into_response()
}

struct Page {
    rows: std::vec::IntoIter<ReplayRow>,
    head: i64,
    exhausted: bool,
    read_at: Instant,
}

impl Page {
    fn new(batch: ReplayBatch) -> Self {
        Self {
            exhausted: batch.events.len() < REPLAY_LIMIT,
            head: batch.bounds.head,
            rows: batch.events.into_iter(),
            read_at: Instant::now(),
        }
    }
}

enum Frame {
    Normal(Event),
    Resync,
    End,
}

struct Reader {
    state: Arc<HttpState>,
    viewer: HeaderMap,
    project: String,
    scope: String,
    generation: String,
    wake: watch::Receiver<u64>,
    closing: watch::Receiver<bool>,
    // Server-side scan position for this connection. Reconnect starts from
    // the cursor supplied by the client after its durable projection commit.
    after: i64,
    page: Page,
}

impl Reader {
    async fn next(&mut self) -> Frame {
        loop {
            if *self.closing.borrow()
                || !authenticated(&self.state, &self.viewer)
                || self.state.project_id.as_deref() != Some(self.project.as_str())
            {
                return Frame::End;
            }
            if self.generation != self.state.identity.data_generation
                || self.scope != scope_binding(&self.state, &self.project)
            {
                return Frame::Resync;
            }
            // After backpressure, re-read the current window before yielding
            // buffered rows or advancing across filtered rows using an old head.
            if self.page.read_at.elapsed() < POLL_INTERVAL {
                if let Some(row) = self.page.rows.next() {
                    self.after = row.sequence;
                    return visible_frame(row);
                }
                if self.page.exhausted {
                    if self.after < self.page.head {
                        self.after = self.page.head;
                        let watermark = self.after.to_string();
                        return Frame::Normal(
                            Event::default()
                                .event("cursor")
                                .id(&watermark)
                                .data(json!({"watermark": watermark}).to_string()),
                        );
                    }
                    tokio::select! {
                        _ = self.closing.changed() => return Frame::End,
                        result = self.wake.changed() => if result.is_err() { return Frame::End; },
                        _ = tokio::time::sleep(POLL_INTERVAL) => {}
                    }
                }
            }

            let batch = tokio::select! {
                _ = self.closing.changed() => return Frame::End,
                result = replay(&self.state, &self.project, self.after) => result,
            };
            match batch {
                Ok(Some(batch))
                    if (batch.bounds.floor..=batch.bounds.head).contains(&self.after) =>
                {
                    self.page = Page::new(batch);
                }
                Ok(None) => return Frame::End,
                Ok(Some(_)) | Err(()) => return Frame::Resync,
            }
        }
    }
}

fn visible_frame(row: ReplayRow) -> Frame {
    let sequence = row.sequence.to_string();
    let event = Event::default().id(&sequence);
    let data = match row.event_type.as_str() {
        "task.started" => {
            let (Some(task), Some(version)) = (row.task_uuid, row.row_version) else {
                return Frame::Resync;
            };
            let version = version.to_string();
            return Frame::Normal(
                event.event("task.updated").data(
                    json!({
                        "event_id": row.event_id,
                        "sequence_number": sequence,
                        "entity_type": "task",
                        "entity_id": task,
                        "row_version": version,
                        "change_kind": "updated",
                        "projection_delta": {
                            "status": "in_progress",
                            "row_version": version,
                            "last_event_sequence": sequence
                        }
                    })
                    .to_string(),
                ),
            );
        }
        "agent.started"
        | "agent.task_started"
        | "project.updated"
        | "git.working_tree_changed"
        | "test.succeeded"
        | "test.failed"
        | "build.succeeded"
        | "build.failed" => json!({
            "event_id": row.event_id,
            "sequence_number": sequence,
            "task_uuid": row.task_uuid,
        }),
        _ => return Frame::Resync,
    };
    Frame::Normal(event.event(row.event_type).data(data.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[tokio::test]
    async fn evidence_notifications_expose_only_replay_identifiers() {
        let row = |name: &str| ReplayRow {
            sequence: 42,
            event_id: "event-42".into(),
            event_type: name.into(),
            task_uuid: Some("task-1".into()),
            row_version: None,
        };
        for name in [
            "project.updated",
            "git.working_tree_changed",
            "test.succeeded",
            "test.failed",
            "build.succeeded",
            "build.failed",
        ] {
            let Frame::Normal(event) = visible_frame(row(name)) else {
                panic!("expected replay notification for {name}");
            };
            let stream = futures_util::stream::iter([Ok::<_, Infallible>(event)]);
            let body = Sse::new(stream).into_response().into_body();
            let bytes = axum::body::to_bytes(body, 1024).await.unwrap();
            let wire = std::str::from_utf8(&bytes).unwrap();
            assert!(wire.lines().any(|line| line == format!("event: {name}")));
            assert!(wire.lines().any(|line| line == "id: 42"));
            let data = wire
                .lines()
                .find_map(|line| line.strip_prefix("data: "))
                .unwrap();
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(data).unwrap(),
                json!({"event_id":"event-42","sequence_number":"42","task_uuid":"task-1"}),
            );
        }
        assert!(matches!(visible_frame(row("test.unknown")), Frame::Resync));
    }

    fn test_state(project: Option<&str>) -> Arc<HttpState> {
        let now = Instant::now();
        let mut auth = super::super::AuthState::new(&[7; 32], now);
        assert!(auth.exchange(&[7; 32], super::super::secret_digest(&[8; 32]), now));
        Arc::new(HttpState {
            report_writer: None,
            authority: "127.0.0.1:4310".into(),
            origin: "http://127.0.0.1:4310".into(),
            identity: crate::StoreIdentity {
                app_identity: "synthetic".into(),
                environment: crate::Environment::Development,
                instance_id: "synthetic-instance".into(),
                data_generation: "synthetic-generation".into(),
            },
            project_id: project.map(str::to_owned),
            store: Arc::new(tokio::sync::Mutex::new(None)),
            replay_reader: None,
            stream_reader: None,
            auth: std::sync::Mutex::new(auth),
            adapter: None,
            event_writes: None,
            browser: None,
            commit_watch: watch::channel(0).0,
            closing: watch::channel(false).1,
        })
    }

    #[tokio::test]
    async fn pull_requests_requires_auth_selected_project_and_exact_query() {
        let context = || {
            Extension(RequestContext {
                request_id: "synthetic-request".into(),
            })
        };
        let uri = || Uri::from_static("/api/v1/git/pull-requests");
        let mut headers = HeaderMap::new();
        let state = test_state(Some("synthetic-a"));
        assert_eq!(
            pull_requests(State(state.clone()), context(), uri(), headers.clone())
                .await
                .status(),
            StatusCode::UNAUTHORIZED
        );
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {}", "08".repeat(32))).unwrap(),
        );
        assert_eq!(
            pull_requests(State(test_state(None)), context(), uri(), headers.clone())
                .await
                .status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            pull_requests(
                State(state.clone()),
                context(),
                Uri::from_static("/api/v1/git/pull-requests?project=synthetic-b"),
                headers.clone()
            )
            .await
            .status(),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            pull_requests(State(state.clone()), context(), uri(), headers.clone())
                .await
                .status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        state
            .auth
            .lock()
            .unwrap()
            .token
            .as_mut()
            .unwrap()
            .expires_at = Instant::now();
        assert_eq!(
            pull_requests(State(state), context(), uri(), headers)
                .await
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }

    async fn populated_test_store() -> crate::RoundStore {
        use sqlx::Connection;
        let mut connection = sqlx::SqliteConnection::connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::raw_sql(include_str!("../../migrations/0001_round.sql"))
            .execute(&mut connection)
            .await
            .unwrap();
        sqlx::query("INSERT INTO projects(project_id,repository_id,name) VALUES ('synthetic-a','opaque','fixture')")
            .execute(&mut connection).await.unwrap();
        crate::RoundStore::from_connection(connection)
    }

    #[tokio::test]
    async fn sse_admission_does_not_wait_for_an_occupied_snapshot_reader() {
        let mut state = test_state(Some("synthetic-a"));
        let mut snapshot = populated_test_store().await;
        snapshot.prepare_receipt_window("synthetic-a").await;
        let slots = Arc::get_mut(&mut state).unwrap();
        slots.replay_reader = Some(Arc::new(tokio::sync::Mutex::new(Some(snapshot))));
        slots.stream_reader = Some(Arc::new(tokio::sync::Mutex::new(Some(
            populated_test_store().await,
        ))));
        let _snapshot_guard = state.replay_reader.as_ref().unwrap().lock().await;

        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {}", "08".repeat(32))).unwrap(),
        );
        headers.insert(GENERATION, HeaderValue::from_static("synthetic-generation"));
        headers.insert(
            SCOPE,
            HeaderValue::from_str(&scope_binding(&state, "synthetic-a")).unwrap(),
        );
        let response = tokio::time::timeout(
            Duration::from_secs(2),
            stream(
                State(state.clone()),
                Extension(RequestContext {
                    request_id: "synthetic-stream".into(),
                }),
                Uri::from_static("/api/v1/events/stream?after=0"),
                headers,
            ),
        )
        .await
        .expect("authenticated SSE admission must finish while the snapshot reader is held");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/event-stream"
        );
    }

    #[tokio::test]
    async fn snapshot_and_replay_do_not_wait_for_an_occupied_writer_slot() {
        let mut state = test_state(Some("synthetic-a"));
        let mut reader = populated_test_store().await;
        reader.prepare_receipt_window("synthetic-a").await;
        Arc::get_mut(&mut state).unwrap().replay_reader =
            Some(Arc::new(tokio::sync::Mutex::new(Some(reader))));
        let _writer_guard = state.store.lock().await;
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {}", "08".repeat(32))).unwrap(),
        );
        tokio::time::timeout(Duration::from_secs(2), async {
            let snapshot = overview(
                State(state.clone()),
                Extension(RequestContext {
                    request_id: "synthetic-request".into(),
                }),
                Uri::from_static("/api/v1/project/overview?snapshot=full"),
                headers,
            )
            .await;
            assert_eq!(snapshot.status(), StatusCode::OK);
            let batch = replay(&state, "synthetic-a", 0).await.unwrap().unwrap();
            assert_eq!(batch.bounds.head, 0);
        })
        .await
        .expect("reader endpoints must not share the held writer lock");
    }

    #[tokio::test]
    async fn pull_requests_rechecks_credentials_after_waiting_for_store() {
        let state = test_state(Some("synthetic-a"));
        *state.store.lock().await = Some(populated_test_store().await);
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {}", "08".repeat(32))).unwrap(),
        );
        let guard = state.store.lock().await;
        let mut pending = std::pin::pin!(pull_requests(
            State(state.clone()),
            Extension(RequestContext {
                request_id: "synthetic-request".into()
            }),
            Uri::from_static("/api/v1/git/pull-requests"),
            headers,
        ));
        // Poll once: initial authentication succeeds, then the held store lock blocks.
        std::future::poll_fn(|cx| {
            assert!(std::future::Future::poll(pending.as_mut(), cx).is_pending());
            std::task::Poll::Ready(())
        })
        .await;
        state.auth.lock().unwrap().token = None;
        drop(guard);
        assert_eq!(pending.await.status(), StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn cursor_accepts_exactly_one_canonical_sqlite_integer() {
        let mut headers = HeaderMap::new();
        assert_eq!(cursor(Some("after=0"), &headers), Some(0));
        assert_eq!(
            cursor(Some("after=9223372036854775807"), &headers),
            Some(i64::MAX)
        );
        for malformed in [
            "",
            "after=",
            "after=00",
            "after=+1",
            "after=-1",
            "after=1&after=2",
            "after=1&extra=2",
            "after=%31",
            "other=1",
            "after=9223372036854775808",
        ] {
            assert!(cursor(Some(malformed), &headers).is_none());
        }
        assert!(cursor(None, &headers).is_none());
        headers.insert(LAST_ID, HeaderValue::from_static("9007199254740993"));
        assert_eq!(cursor(None, &headers), Some(9_007_199_254_740_993));
        assert!(cursor(Some("after=2"), &headers).is_none());
        headers.append(LAST_ID, HeaderValue::from_static("2"));
        assert!(cursor(None, &headers).is_none());
    }
}
