#![cfg(windows)]
//! G03 independent native integration QA; fresh synthetic SQLite and canned GETs only.
use serde_json::{Value, json};
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use vss_dashboard_service::collectors::github::{
    Binding, CiState, HttpReply, ReadTransport, SyncIssue, Target, register, sync_with,
};
use vss_dashboard_service::*;

const PROJECT: &str = "10000000-0000-4000-8000-000000000001";
const SESSION: &str = "30000000-0000-4000-8000-000000000001";
const TASK: &str = "50000000-0000-4000-8000-000000000001";
const HEAD: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER_HEAD: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const PR_PATH: &str = "/repos/example/test/pulls/7";
const RULE_PATH: &str = "/repos/example/test/rules/branches/main";

struct Fixture {
    _root: tempfile::TempDir,
    db: PathBuf,
    identity: StoreIdentity,
}
impl Fixture {
    async fn new() -> (Self, RoundStore, Binding) {
        let root = tempfile::tempdir().unwrap();
        let f = Self {
            db: root.path().join("合成远端.sqlite"),
            _root: root,
            identity: StoreIdentity {
                app_identity: "vss.dashboard.development".into(),
                environment: Environment::Development,
                instance_id: "70000000-0000-4000-8000-000000000001".into(),
                data_generation: "80000000-0000-4000-8000-000000000001".into(),
            },
        };
        let mut store = RoundStore::create(&f.db, &f.identity).await.unwrap();
        for p in [PROJECT, "other-project"] {
            store
                .register_project(NewProject {
                    project_id: p,
                    repository_id: if p == PROJECT {
                        "example/test"
                    } else {
                        "example/other"
                    },
                    name: "Synthetic",
                })
                .await
                .unwrap();
            store
                .register_development_session(NewDevelopmentSession {
                    project_id: p,
                    session_id: SESSION,
                    session_number: 1,
                    initiator: "synthetic-owner",
                })
                .await
                .unwrap();
            store
                .register_task(NewTask {
                    project_id: p,
                    task_uuid: TASK,
                    task_id: "QA",
                    title: "Synthetic remote",
                    initial_status: InitialTaskStatus::Ready,
                })
                .await
                .unwrap();
            store
                .assign_development_session_task(p, SESSION, TASK)
                .await
                .unwrap();
            store
                .register_event_source(NewEventSource {
                    project_id: p,
                    source_id: "github-qa",
                    principal_id: "qa-principal",
                    source_kind: EventSourceKind::Operator,
                })
                .await
                .unwrap();
        }
        let b = Binding {
            project_id: PROJECT.into(),
            source_id: "github-qa".into(),
            principal_id: "qa-principal".into(),
            development_session_id: SESSION.into(),
            task_uuid: TASK.into(),
            pull_number: 7,
        };
        register(&mut store, &b, &target()).await.unwrap();
        (f, store, b)
    }
    async fn db(&self) -> SqliteConnection {
        SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&self.db))
            .await
            .unwrap()
    }
    async fn history(&self) -> Vec<(i64, String)> {
        sqlx::query_as("SELECT sequence_number,payload_json FROM development_events WHERE project_id=? ORDER BY sequence_number")
            .bind(PROJECT).fetch_all(&mut self.db().await).await.unwrap()
    }
}
fn target() -> Target {
    Target {
        repository: "example/test".into(),
        repository_id: 123,
        base_branch: "main".into(),
        interval_seconds: 60,
    }
}
type CannedReply = (String, Result<HttpReply, SyncIssue>);

#[derive(Clone)]
struct Fake {
    calls: Arc<Mutex<Vec<String>>>,
    replies: Arc<Mutex<VecDeque<CannedReply>>>,
}
impl Fake {
    fn new(replies: Vec<CannedReply>) -> Self {
        Self {
            calls: Default::default(),
            replies: Arc::new(Mutex::new(replies.into())),
        }
    }
    fn paths(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
    fn exhausted(&self) {
        assert!(
            self.replies.lock().unwrap().is_empty(),
            "collector skipped canned responses"
        );
    }
}
impl ReadTransport for Fake {
    fn get(&mut self, path: &str) -> Result<HttpReply, SyncIssue> {
        self.calls.lock().unwrap().push(path.into());
        let (expected, reply) = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected GET: fake never accesses network");
        assert_eq!(
            path, expected,
            "collector must bind each GET to registered repository and exact head"
        );
        reply
    }
}
fn reply(body: Value) -> HttpReply {
    HttpReply {
        status: 200,
        body: serde_json::to_vec(&body).unwrap(),
        link: None,
        retry_after: None,
        rate_remaining: None,
        rate_reset: None,
    }
}
fn pr(sha: &str) -> Value {
    json!({"number":7,"state":"open","merged":false,"draft":false,"updated_at":"2026-11-18T03:00:00Z","head":{"sha":sha},"base":{"ref":"main","sha":OTHER_HEAD,"repo":{"full_name":"example/test","id":123}}})
}
fn rules() -> Value {
    json!([{"type":"required_status_checks","parameters":{"strict_required_status_checks_policy":true,"required_status_checks":[{"context":"required-ci","integration_id":44}]}}])
}
fn check(id: u64, sha: &str, app: u64) -> Value {
    json!({"id":id,"name":"required-ci","head_sha":sha,"status":"completed","conclusion":"success","app":{"id":app}})
}
fn check_path(page: u32) -> String {
    format!("/repos/example/test/commits/{HEAD}/check-runs?filter=all&per_page=100&page={page}")
}
fn scripted(checks: Vec<Value>, final_head: &str) -> Fake {
    Fake::new(vec![
        (PR_PATH.into(), Ok(reply(pr(HEAD)))),
        (RULE_PATH.into(), Ok(reply(rules()))),
        (
            check_path(1),
            Ok(reply(
                json!({"total_count":checks.len(),"check_runs":checks}),
            )),
        ),
        (PR_PATH.into(), Ok(reply(pr(final_head)))),
    ])
}

#[tokio::test]
async fn native_same_head_success_is_durable_and_retry_uses_no_transport() {
    let (f, mut store, b) = Fixture::new().await;
    let fake = scripted(vec![check(1, HEAD, 44)], HEAD);
    let view = sync_with(&mut store, &b, fake.clone()).await.unwrap();
    assert_eq!(view.ci, CiState::Success);
    assert_eq!(view.sync_status, "fresh");
    assert_eq!(view.last_success_head.as_deref(), Some(HEAD));
    assert!(view.last_success_at.is_some() && view.last_attempt_at.is_some());
    fake.exhausted();
    assert_eq!(fake.paths().len(), 4);
    let history = f.history().await;
    assert!(
        history.len() >= 3,
        "registration, claim and result are immutable facts"
    );
    store.close().await.unwrap();
    let mut store = RoundStore::open(&f.db, &f.identity).await.unwrap();
    let no_network = Fake::new(vec![]);
    let reopened = sync_with(&mut store, &b, no_network.clone()).await.unwrap();
    assert_eq!(reopened.last_success_head, view.last_success_head);
    assert_eq!(reopened.last_success_at, view.last_success_at);
    assert_eq!(reopened.next_sync_at, view.next_sync_at);
    assert!(no_network.paths().is_empty());
    assert_eq!(
        f.history().await,
        history,
        "restart/read/deferred retry must not rewrite facts"
    );
    store.close().await.unwrap();
}

#[tokio::test]
async fn authorization_is_checked_before_any_remote_read_even_after_registration() {
    let (f, mut store, b) = Fixture::new().await;
    let history = f.history().await;
    store
        .register_event_source(NewEventSource {
            project_id: PROJECT,
            source_id: "second-operator",
            principal_id: "second-principal",
            source_kind: EventSourceKind::Operator,
        })
        .await
        .unwrap();
    store
        .register_event_source(NewEventSource {
            project_id: PROJECT,
            source_id: "agent-source",
            principal_id: "agent-principal",
            source_kind: EventSourceKind::Agent,
        })
        .await
        .unwrap();
    for bad in [
        Binding {
            project_id: "other-project".into(),
            ..b.clone()
        },
        Binding {
            principal_id: "wrong-operator".into(),
            ..b.clone()
        },
        Binding {
            source_id: "second-operator".into(),
            principal_id: "second-principal".into(),
            ..b.clone()
        },
        Binding {
            source_id: "agent-source".into(),
            principal_id: "agent-principal".into(),
            ..b.clone()
        },
    ] {
        let fake = Fake::new(vec![]);
        assert!(sync_with(&mut store, &bad, fake.clone()).await.is_err());
        assert!(fake.paths().is_empty());
        if bad.project_id == PROJECT {
            assert!(register(&mut store, &bad, &target()).await.is_err());
        }
    }
    store
        .revoke_event_source(PROJECT, &b.source_id)
        .await
        .unwrap();
    let fake = Fake::new(vec![]);
    assert!(sync_with(&mut store, &b, fake.clone()).await.is_err());
    assert!(fake.paths().is_empty());
    assert_eq!(f.history().await, history);
    store.close().await.unwrap();
}

#[tokio::test]
async fn successful_old_sha_or_foreign_app_never_turn_required_ci_green() {
    for checks in [
        vec![check(1, OTHER_HEAD, 44)],
        vec![check(1, HEAD, 999)],
        vec![],
    ] {
        let (_f, mut store, b) = Fixture::new().await;
        let fake = scripted(checks, HEAD);
        let view = sync_with(&mut store, &b, fake.clone()).await.unwrap();
        assert_ne!(view.ci, CiState::Success);
        fake.exhausted();
        store.close().await.unwrap();
    }
}

#[tokio::test]
async fn head_change_during_read_is_unknown_and_retains_no_success_for_old_head() {
    let (_f, mut store, b) = Fixture::new().await;
    let fake = scripted(vec![check(1, HEAD, 44)], OTHER_HEAD);
    let view = sync_with(&mut store, &b, fake.clone()).await.unwrap();
    assert_eq!(view.ci, CiState::Unknown);
    assert!(view.issue.is_some());
    assert!(view.last_success_head.is_none());
    assert!(view.last_success_at.is_none());
    fake.exhausted();
    store.close().await.unwrap();
}

#[tokio::test]
async fn forbidden_rate_limited_and_offline_attempts_persist_deferral_across_restart() {
    for status in [403, 429, 0] {
        let (f, mut store, b) = Fixture::new().await;
        let response = if status == 0 {
            Err(SyncIssue::Offline)
        } else {
            let mut r = reply(json!({"message":"canned remote unavailable"}));
            r.status = status;
            if status == 429 {
                r.retry_after = Some("120".into());
            }
            Ok(r)
        };
        let fake = Fake::new(vec![(PR_PATH.into(), response)]);
        let view = sync_with(&mut store, &b, fake.clone()).await.unwrap();
        assert_eq!(view.ci, CiState::Unknown);
        assert_eq!(
            view.issue,
            Some(match status {
                403 => SyncIssue::Forbidden,
                429 => SyncIssue::RateLimited,
                _ => SyncIssue::Offline,
            })
        );
        assert!(view.last_success_at.is_none());
        assert!(view.next_sync_at > view.last_attempt_at.unwrap());
        fake.exhausted();
        let history = f.history().await;
        store.close().await.unwrap();
        let mut store = RoundStore::open(&f.db, &f.identity).await.unwrap();
        let no_network = Fake::new(vec![]);
        let deferred = sync_with(&mut store, &b, no_network.clone()).await.unwrap();
        assert_eq!(deferred.next_sync_at, view.next_sync_at);
        assert!(no_network.paths().is_empty());
        assert_eq!(f.history().await, history);
        store.close().await.unwrap();
    }
}

#[tokio::test]
async fn pagination_requires_all_results_and_enforces_four_page_cap() {
    for pages in [2, 4, 5] {
        let (_f, mut store, b) = Fixture::new().await;
        let mut responses = vec![
            (PR_PATH.into(), Ok(reply(pr(HEAD)))),
            (RULE_PATH.into(), Ok(reply(rules()))),
        ];
        for page in 1..=pages.min(4) {
            let total = if pages == 2 { 101 } else { 400 };
            let count = if pages == 2 && page == 2 { 1 } else { 100 };
            let checks: Vec<Value> = (0..count)
                .map(|n| {
                    let id = u64::from((page - 1) * 100 + n + 1);
                    let mut value = check(id, HEAD, 44);
                    if id != total {
                        value["name"] = json!(format!("optional-{id}"));
                    }
                    value
                })
                .collect();
            let mut r = reply(json!({"total_count":total,"check_runs":checks}));
            if page < pages {
                r.link = Some(format!(
                    "<https://api.github.com{}>; rel=\"next\"",
                    check_path(page + 1)
                ));
            }
            responses.push((check_path(page), Ok(r)));
        }
        if pages <= 4 {
            responses.push((PR_PATH.into(), Ok(reply(pr(HEAD)))));
        }
        let fake = Fake::new(responses);
        let view = sync_with(&mut store, &b, fake.clone()).await.unwrap();
        if pages <= 4 {
            assert_eq!(view.ci, CiState::Success);
        } else {
            assert_eq!(view.ci, CiState::Unknown);
            assert!(view.issue.is_some());
        }
        fake.exhausted();
        assert!(!fake.paths().iter().any(|p| p.ends_with("page=5")));
        store.close().await.unwrap();
    }
}

/// Opt in because this exercises the real persisted 120-second first-failure
/// delay. It never rewrites stored facts or substitutes a test clock.
#[tokio::test]
#[ignore = "waits the real persisted GitHub rate deadline on a synthetic SQLite database"]
async fn real_rate_deadline_recovery_after_restart_observes_new_head() {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};
    let now = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
    };
    let (f, mut store, b) = Fixture::new().await;
    let mut limited = reply(json!({"message":"synthetic rate limit"}));
    limited.status = 429;
    limited.retry_after = Some("1".into());
    let denied = Fake::new(vec![(PR_PATH.into(), Ok(limited))]);
    let first = sync_with(&mut store, &b, denied.clone()).await.unwrap();
    denied.exhausted();
    assert_eq!(first.ci, CiState::Unknown);
    assert_eq!(first.issue, Some(SyncIssue::RateLimited));
    assert_eq!(first.sync_status, "stale");
    assert!(first.last_success_at.is_none());
    assert!(first.next_sync_at >= first.last_attempt_at.unwrap() + 120);
    let before = f.history().await;
    store.close().await.unwrap();
    let mut store = RoundStore::open(&f.db, &f.identity).await.unwrap();
    let no_network = Fake::new(vec![]);
    let waiting = sync_with(&mut store, &b, no_network.clone()).await.unwrap();
    assert_eq!(waiting.next_sync_at, first.next_sync_at);
    assert_eq!(waiting.ci, CiState::Unknown);
    assert!(no_network.paths().is_empty());
    assert_eq!(f.history().await, before);

    // Automatically poll the trusted wall clock; these waits cannot perform
    // transport calls. The next actual sync occurs only at its persisted due time.
    while now() < first.next_sync_at {
        let remaining = (first.next_sync_at - now()).max(1) as u64;
        tokio::time::sleep(Duration::from_secs(remaining.min(15))).await;
    }
    let mut updated = pr(OTHER_HEAD);
    updated["updated_at"] = json!("2026-11-18T04:00:00Z");
    let new_head_checks = format!(
        "/repos/example/test/commits/{OTHER_HEAD}/check-runs?filter=all&per_page=100&page=1"
    );
    let recovered = Fake::new(vec![
        (PR_PATH.into(), Ok(reply(updated.clone()))),
        (RULE_PATH.into(), Ok(reply(rules()))),
        (
            new_head_checks,
            Ok(reply(
                json!({"total_count":1,"check_runs":[check(1001,OTHER_HEAD,44)]}),
            )),
        ),
        (PR_PATH.into(), Ok(reply(updated))),
    ]);
    let view = sync_with(&mut store, &b, recovered.clone()).await.unwrap();
    recovered.exhausted();
    assert_eq!(recovered.paths().len(), 4);
    assert_eq!(view.ci, CiState::Success);
    assert_eq!(view.sync_status, "fresh");
    assert!(view.issue.is_none());
    assert_eq!(view.pr.as_ref().unwrap().head_sha, OTHER_HEAD);
    assert_eq!(view.pr.as_ref().unwrap().updated_at, "2026-11-18T04:00:00Z");
    assert_eq!(view.last_success_head.as_deref(), Some(OTHER_HEAD));
    assert!(view.last_success_at.unwrap() >= first.next_sync_at);
    let after = f.history().await;
    assert!(
        after.starts_with(&before),
        "compensation must append and retain the original failed attempt"
    );
    assert!(after.len() > before.len());
    store.close().await.unwrap();
}
