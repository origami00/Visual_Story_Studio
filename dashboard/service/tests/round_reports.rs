#![cfg(windows)]
//! G03 independent native integration: public writers, actual fixture commands,
//! synthetic Dashboard databases and an in-process canned GitHub transport.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};
use std::{
    collections::{BTreeSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use vss_dashboard_service::{
    collectors::{
        github,
        local::{self, LocalAction, LocalBinding, LocalPaths},
    },
    reports::{self, Binding, Create, EntryKind, Finalize, Sealed},
    *,
};

const PROJECT: &str = "10000000-0000-4000-8000-000000000001";
const FOREIGN: &str = "10000000-0000-4000-8000-000000000002";
const SESSION: &str = "30000000-0000-4000-8000-000000000001";
const OTHER_SESSION: &str = "30000000-0000-4000-8000-000000000002";
const TASK: &str = "50000000-0000-4000-8000-000000000001";
const SOURCE: &str = "round-native-qa";
const PRINCIPAL: &str = "round-native-principal";

fn id(n: u32) -> String {
    format!("60000000-0000-4000-8000-{n:012}")
}
fn installed(name: &str) -> PathBuf {
    let out = Command::new("where.exe").arg(name).output().unwrap();
    assert!(
        out.status.success(),
        "required native fixture executable {name}"
    );
    PathBuf::from(
        String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .next()
            .unwrap(),
    )
}
fn git(exe: &Path, root: &Path, args: &[&str]) -> String {
    let out = Command::new(exe)
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().into()
}

struct Fixture {
    _root: tempfile::TempDir,
    db: PathBuf,
    base: PathBuf,
    tree: PathBuf,
    inbox: PathBuf,
    git: PathBuf,
    identity: StoreIdentity,
}
impl Fixture {
    async fn new(environment: Environment) -> (Self, RoundStore) {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().join("合成仓库");
        let tree = root.path().join("中文工作树");
        let inbox = root.path().join("回执");
        fs::create_dir(&base).unwrap();
        fs::create_dir(&inbox).unwrap();
        let git_exe = installed("git.exe");
        git(&git_exe, &base, &["init", "--initial-branch=qa-main"]);
        git(&git_exe, &base, &["config", "user.name", "Synthetic QA"]);
        git(
            &git_exe,
            &base,
            &["config", "user.email", "qa@example.invalid"],
        );
        fs::write(base.join("probe.rs"), "#[test] fn passes(){assert_eq!(2+2,4);} #[test] fn fails(){panic!(\"expected synthetic failure\");} fn main(){}\n").unwrap();
        fs::write(base.join("观察.txt"), "initial\n").unwrap();
        git(&git_exe, &base, &["add", "."]);
        git(&git_exe, &base, &["commit", "-m", "synthetic initial"]);
        git(
            &git_exe,
            &base,
            &["worktree", "add", "-b", "qa-round", tree.to_str().unwrap()],
        );
        let identity = StoreIdentity {
            app_identity: format!("vss.dashboard.{}", environment.as_str()),
            environment,
            instance_id: id(90),
            data_generation: id(91),
        };
        let db = root.path().join("dashboard.sqlite");
        let mut store = RoundStore::create(&db, &identity).await.unwrap();
        for p in [PROJECT, FOREIGN] {
            store
                .register_project(NewProject {
                    project_id: p,
                    repository_id: if p == PROJECT {
                        "example/test"
                    } else {
                        "example/other"
                    },
                    name: "Synthetic round QA",
                })
                .await
                .unwrap();
            store
                .register_task(NewTask {
                    project_id: p,
                    task_uuid: TASK,
                    task_id: "ROUND-QA",
                    title: "Synthetic report task",
                    initial_status: InitialTaskStatus::Ready,
                })
                .await
                .unwrap();
            store
                .register_event_source(NewEventSource {
                    project_id: p,
                    source_id: SOURCE,
                    principal_id: PRINCIPAL,
                    source_kind: EventSourceKind::Operator,
                })
                .await
                .unwrap();
        }
        (
            Self {
                _root: root,
                db,
                base,
                tree,
                inbox,
                git: git_exe,
                identity,
            },
            store,
        )
    }
    fn binding(&self, project: &str) -> Binding {
        Binding {
            project_id: project.into(),
            source_id: SOURCE.into(),
            principal_id: PRINCIPAL.into(),
            task_uuids: vec![TASK.into()],
        }
    }
    async fn create(&self, store: &mut RoundStore, project: &str, session: &str, key: &str) {
        let out = reports::create(
            store,
            &self.binding(project),
            key,
            &Create {
                session_id: session.into(),
                task_uuids: vec![TASK.into()],
                goal: "Trace synthetic native evidence without acceptance".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(out.session_id, session);
        assert_eq!(out.session_version, 0);
        assert!(!out.replayed);
    }
    fn local_binding(&self, project: &str, session: &str, worktree: &str) -> LocalBinding {
        LocalBinding {
            project_id: project.into(),
            source_id: SOURCE.into(),
            principal_id: PRINCIPAL.into(),
            development_session_id: session.into(),
            task_uuid: TASK.into(),
            worktree_id: worktree.into(),
        }
    }
    async fn register_local(&self, store: &mut RoundStore, b: &LocalBinding) {
        local::execute(
            store,
            b,
            LocalAction::Register {
                paths: LocalPaths {
                    worktree: self.tree.clone(),
                    common_dir: self.base.join(".git"),
                    git_exe: self.git.clone(),
                    inbox: self.inbox.clone(),
                },
            },
        )
        .await
        .unwrap();
    }
    async fn scan(&self, store: &mut RoundStore, b: &LocalBinding, n: u32) {
        local::execute(store, b, LocalAction::Scan { snapshot_id: id(n) })
            .await
            .unwrap();
    }
    fn head(&self) -> String {
        git(&self.git, &self.tree, &["rev-parse", "HEAD"])
    }
    async fn run(&self, store: &mut RoundStore, b: &LocalBinding, n: u32, test: Option<&str>) {
        let binary = self.inbox.join("round-tests.exe");
        let (exe, args, kind) = match test {
            None => (
                installed("rustc.exe"),
                vec![
                    "--edition=2024".into(),
                    "--test".into(),
                    "probe.rs".into(),
                    "-o".into(),
                    binary.to_string_lossy().into_owned(),
                ],
                "build",
            ),
            Some(name) => (binary, vec!["--exact".into(), name.into()], "test"),
        };
        let started = self.utc().await;
        let out = Command::new(&exe)
            .current_dir(&self.tree)
            .args(&args)
            .output()
            .unwrap();
        let finished = self.utc().await;
        assert_eq!(
            out.status.success(),
            test != Some("fails"),
            "actual benign fixture command"
        );
        let mut argv = vec![exe.to_string_lossy().into_owned()];
        argv.extend(args);
        let log = [out.stdout, out.stderr].concat();
        fs::write(self.inbox.join(format!("{}.log", id(n))), &log).unwrap();
        let mut receipt = json!({"schema_version":1,"run_id":id(n),"kind":kind,"project_id":b.project_id,"worktree_id":b.worktree_id,"source_id":b.source_id,"development_session_id":b.development_session_id,"task_uuid":b.task_uuid,"source_sha":self.head(),"environment":self.identity.environment.as_str(),"command":argv,"started_at":started,"finished_at":finished,"exit_code":out.status.code().unwrap(),"log_sha256":hex::encode(Sha256::digest(&log))});
        if test.is_some() {
            receipt["total_count"] = json!(1);
            receipt["failed_count"] = json!(if out.status.success() { 0 } else { 1 });
            receipt["skipped_count"] = json!(0);
        }
        fs::write(
            self.inbox.join(format!("{}.json", id(n))),
            serde_json::to_vec(&receipt).unwrap(),
        )
        .unwrap();
        local::execute(store, b, LocalAction::Import { run_id: id(n) })
            .await
            .unwrap();
    }
    async fn utc(&self) -> String {
        sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')")
            .fetch_one(&mut self.db().await)
            .await
            .unwrap()
    }
    async fn db(&self) -> SqliteConnection {
        SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&self.db))
            .await
            .unwrap()
    }
    async fn task_unchanged(&self) {
        let rows: Vec<(String, i64)> =
            sqlx::query_as("SELECT status,row_version FROM task_projection ORDER BY project_id")
                .fetch_all(&mut self.db().await)
                .await
                .unwrap();
        assert_eq!(
            rows,
            vec![("ready".into(), 0), ("ready".into(), 0)],
            "report sealing must never accept or advance any task"
        );
        let transitions: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM development_events WHERE event_type LIKE 'task.%'",
        )
        .fetch_one(&mut self.db().await)
        .await
        .unwrap();
        assert_eq!(transitions, 0);
    }
    async fn source_links(&self, report: &Sealed) -> BTreeSet<String> {
        sqlx::query_scalar::<_,String>("SELECT evidence_id FROM report_sources WHERE project_id=? AND report_id=? AND revision=?")
            .bind(PROJECT).bind(&report.report_id).bind(report.revision).fetch_all(&mut self.db().await).await.unwrap().into_iter().collect()
    }
    async fn remote_success_source(&self, expected_head: &str) -> String {
        let (event, payload): (String, String) = sqlx::query_as(
            "SELECT event_id,payload_json FROM development_events WHERE project_id=? AND development_session_id=? AND task_uuid=? AND json_extract(payload_json,'$.component')='github_collector_round_v1' ORDER BY sequence_number DESC LIMIT 1"
        ).bind(PROJECT).bind(SESSION).bind(TASK).fetch_one(&mut self.db().await).await.unwrap();
        let state: Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(state["view"]["ci"], "success");
        assert_eq!(state["view"]["pr"]["head_sha"], expected_head);
        assert_eq!(state["view"]["last_success_head"], expected_head);
        format!("event:{event}")
    }
    async fn trace_sources(&self, report: &Sealed) {
        let links = self.source_links(report).await;
        let mut evidence = BTreeSet::new();
        let cutoff = report.cutoff_sequence.parse::<i64>().unwrap();
        for source in &report.sources {
            let (kind, raw) = source.id.split_once(':').expect("typed source ID");
            let exists: bool = match kind {
                "evidence" => {
                    evidence.insert(raw.to_owned());
                    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM evidence WHERE project_id=? AND evidence_id=?)")
                        .bind(PROJECT).bind(raw).fetch_one(&mut self.db().await).await.unwrap()
                }
                "event" => sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM development_events WHERE project_id=? AND event_id=? AND sequence_number<=?)")
                    .bind(PROJECT).bind(raw).bind(cutoff).fetch_one(&mut self.db().await).await.unwrap(),
                "task" => sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM development_tasks WHERE project_id=? AND task_uuid=?)")
                    .bind(PROJECT).bind(raw).fetch_one(&mut self.db().await).await.unwrap(),
                "session" => sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM development_sessions WHERE project_id=? AND session_id=?)")
                    .bind(PROJECT).bind(raw).fetch_one(&mut self.db().await).await.unwrap(),
                "agent-session" => sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM agent_sessions WHERE project_id=? AND agent_session_id=?)")
                    .bind(PROJECT).bind(raw).fetch_one(&mut self.db().await).await.unwrap(),
                _ => panic!("unrecognized source convention {}", source.id),
            };
            assert!(
                exists,
                "source must resolve in owning project at sealed cutoff: {}",
                source.id
            );
        }
        assert_eq!(
            links, evidence,
            "stored report_sources must match the public evidence provenance index exactly"
        );
    }
    async fn stored(&self, revision: u32) -> (String, String, Vec<u8>) {
        sqlx::query_as("SELECT sections_json,coverage_json,content_hash FROM development_reports WHERE project_id=? AND development_session_id=? AND revision=?")
            .bind(PROJECT).bind(SESSION).bind(revision).fetch_one(&mut self.db().await).await.unwrap()
    }
}

struct Canned(VecDeque<(String, Value)>);
impl github::ReadTransport for Canned {
    fn get(&mut self, path: &str) -> Result<github::HttpReply, github::SyncIssue> {
        let (expected, value) = self
            .0
            .pop_front()
            .expect("unexpected GET; no network exists in this fixture");
        assert_eq!(
            path, expected,
            "all requests must use registered repository and exact local head"
        );
        Ok(github::HttpReply {
            status: 200,
            body: serde_json::to_vec(&value).unwrap(),
            link: None,
            retry_after: None,
            rate_remaining: None,
            rate_reset: None,
        })
    }
}
async fn remote(store: &mut RoundStore, head: &str) {
    let b = github::Binding {
        project_id: PROJECT.into(),
        source_id: SOURCE.into(),
        principal_id: PRINCIPAL.into(),
        development_session_id: SESSION.into(),
        task_uuid: TASK.into(),
        pull_number: 7,
    };
    github::register(
        store,
        &b,
        &github::Target {
            repository: "example/test".into(),
            repository_id: 123,
            base_branch: "main".into(),
            interval_seconds: 60,
        },
    )
    .await
    .unwrap();
    let pr = json!({"number":7,"state":"open","merged":false,"draft":false,"updated_at":"2026-11-18T03:00:00Z","head":{"sha":head},"base":{"ref":"main","sha":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","repo":{"full_name":"example/test","id":123}}});
    let scripted = Canned(vec![
        ("/repos/example/test/pulls/7".into(),pr.clone()),
        ("/repos/example/test/rules/branches/main".into(),json!([{"type":"required_status_checks","parameters":{"strict_required_status_checks_policy":true,"required_status_checks":[{"context":"required-ci","integration_id":44}]}}])),
        (format!("/repos/example/test/commits/{head}/check-runs?filter=all&per_page=100&page=1"),json!({"total_count":1,"check_runs":[{"id":1,"name":"required-ci","head_sha":head,"status":"completed","conclusion":"success","app":{"id":44}}]})),
        ("/repos/example/test/pulls/7".into(),pr),
    ].into());
    let view = github::sync_with(store, &b, scripted).await.unwrap();
    assert_eq!(view.ci, github::CiState::Success);
    assert_eq!(view.last_success_head.as_deref(), Some(head));
}
fn finalize_input(version: u32, evidence_ids: Vec<String>) -> Finalize {
    Finalize {
        expected_session_version: version,
        summary: "Operator declaration: synthetic work is available for independent review".into(),
        evidence_ids,
        revise: version > 0,
    }
}
fn report_shape(report: &Sealed) {
    assert_eq!(
        report
            .sections
            .iter()
            .map(|s| s.code.as_str())
            .collect::<Vec<_>>(),
        vec!["A", "B", "C", "D", "E", "F", "G"]
    );
    let sources: BTreeSet<_> = report.sources.iter().map(|s| s.id.as_str()).collect();
    for section in &report.sections {
        assert!(!section.entries.is_empty());
        for entry in &section.entries {
            assert!(!entry.text.is_empty());
            assert!(
                entry.cutoff_sequence.parse::<i64>().unwrap()
                    <= report.cutoff_sequence.parse::<i64>().unwrap()
            );
            for source in &entry.source_ids {
                assert!(
                    sources.contains(source.as_str()),
                    "unresolved source {source}"
                );
            }
            if matches!(entry.kind, EntryKind::Fact | EntryKind::Declaration) {
                assert!(
                    !entry.source_ids.is_empty(),
                    "unattributed fact/declaration: {}",
                    entry.text
                );
            }
        }
    }
}

#[tokio::test]
async fn staging_sealing_automatically_includes_test_and_build_receipts_and_logs() {
    let (fixture, mut store) = Fixture::new(Environment::Staging).await;
    fixture
        .create(&mut store, PROJECT, SESSION, "create-staging")
        .await;

    let local = fixture.local_binding(PROJECT, SESSION, "native-staging");
    fixture.register_local(&mut store, &local).await;
    fixture.scan(&mut store, &local, 1).await;
    fixture.run(&mut store, &local, 2, None).await;
    fixture.run(&mut store, &local, 3, Some("passes")).await;

    reports::finalize(
        &mut store,
        &fixture.binding(PROJECT),
        SESSION,
        "finalize-staging",
        &finalize_input(0, Vec::new()),
    )
    .await
    .unwrap();
    let report = reports::report(&mut store, PROJECT, SESSION, Some(1))
        .await
        .unwrap();
    report_shape(&report);

    let quality = &report
        .sections
        .iter()
        .find(|section| section.code == "D")
        .unwrap()
        .entries;
    for (run, description) in [(2, "本地构建（预发布环境）"), (3, "本地测试（预发布环境）")]
    {
        let receipt = format!("evidence:{}", id(run));
        let log = format!("{receipt}:log");
        for evidence in [&receipt, &log] {
            assert!(
                report.sources.iter().any(|source| &source.id == evidence),
                "Staging must automatically seal source {evidence}"
            );
        }
        assert!(
            quality.iter().any(|entry| entry.text.contains(description)
                && entry.source_ids.contains(&receipt)
                && entry.source_ids.contains(&log)),
            "quality section must label {description} and link its receipt and log"
        );
    }
}

#[tokio::test]
async fn native_create_collect_finalize_read_and_explicit_late_revision_are_immutable() {
    let (f, mut store) = Fixture::new(Environment::Development).await;
    let b = f.binding(PROJECT);
    f.create(&mut store, PROJECT, SESSION, "create-native")
        .await;
    let create = Create {
        session_id: SESSION.into(),
        task_uuids: vec![TASK.into()],
        goal: "Trace synthetic native evidence without acceptance".into(),
    };
    assert!(
        reports::create(&mut store, &b, "create-native", &create)
            .await
            .unwrap()
            .replayed
    );
    let changed = Create {
        goal: "changed goal".into(),
        ..create
    };
    assert!(matches!(
        reports::create(&mut store, &b, "create-native", &changed).await,
        Err(reports::ReportError::Conflict)
    ));
    let local = f.local_binding(PROJECT, SESSION, "native-main");
    f.register_local(&mut store, &local).await;
    fs::write(f.tree.join("观察.txt"), "actual local modification\n").unwrap();
    f.scan(&mut store, &local, 1).await;
    f.run(&mut store, &local, 2, None).await;
    f.run(&mut store, &local, 3, Some("passes")).await;
    remote(&mut store, &f.head()).await;
    let remote_source = f.remote_success_source(&f.head()).await;
    let event_types: Vec<String> = sqlx::query_scalar(
        "SELECT event_type FROM development_events WHERE event_id IN (?,?,?) ORDER BY event_id",
    )
    .bind(id(1))
    .bind(id(2))
    .bind(id(3))
    .fetch_all(&mut f.db().await)
    .await
    .unwrap();
    assert_eq!(
        event_types.len(),
        3,
        "originating events must be produced by actual DDP05 collection"
    );
    assert!(
        event_types.contains(&"build.succeeded".into())
            && event_types.contains(&"test.succeeded".into())
    );
    let input = finalize_input(0, vec![id(1), id(2), id(3)]);
    let first = reports::finalize(&mut store, &b, SESSION, "final-native", &input)
        .await
        .unwrap();
    assert_eq!(first.revision, Some(1));
    let sealed = reports::report(&mut store, PROJECT, SESSION, None)
        .await
        .unwrap();
    report_shape(&sealed);
    f.trace_sources(&sealed).await;
    assert_eq!(sealed.revision, 1);
    assert_eq!(Some(sealed.content_hash.clone()), first.content_hash);
    assert!(
        sealed
            .sections
            .iter()
            .find(|s| s.code == "D")
            .unwrap()
            .entries
            .iter()
            .any(|e| {
                matches!(e.kind, EntryKind::Fact)
                    && e.source_ids.contains(&remote_source)
                    && e.text.contains(&f.head())
            }),
        "report quality facts must retain actual stored DDP06 observation and exact head"
    );
    let links = f.source_links(&sealed).await;
    for n in [1, 2, 3] {
        assert!(
            links.contains(&id(n)),
            "missing report_sources link to native evidence"
        );
    }
    let serialized = serde_json::to_string(&sealed).unwrap();
    assert!(
        serialized.contains(&f.head()),
        "exact Git SHA must be retained"
    );
    assert!(
        !serialized.contains(f.tree.to_str().unwrap()) && !serialized.contains("rustc.exe"),
        "private paths and argv must stay out of public report"
    );
    let before = f.stored(1).await;
    let replay = reports::finalize(&mut store, &b, SESSION, "final-native", &input)
        .await
        .unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.report_id, first.report_id);
    assert_eq!(replay.content_hash, first.content_hash);
    let changed = Finalize {
        summary: "changed declaration".into(),
        ..input
    };
    assert!(matches!(
        reports::finalize(&mut store, &b, SESSION, "final-native", &changed).await,
        Err(reports::ReportError::Conflict)
    ));
    f.run(&mut store, &local, 4, Some("fails")).await;
    let late_replay = reports::finalize(
        &mut store,
        &b,
        SESSION,
        "final-native",
        &finalize_input(0, vec![id(1), id(2), id(3)]),
    )
    .await
    .unwrap();
    assert!(late_replay.replayed);
    assert_eq!(late_replay.revision, Some(1));
    assert_eq!(late_replay.content_hash, first.content_hash);
    assert_eq!(
        serde_json::to_string(
            &reports::report(&mut store, PROJECT, SESSION, None)
                .await
                .unwrap()
        )
        .unwrap(),
        serialized,
        "late fact must not silently reseal latest revision"
    );
    assert!(
        reports::finalize(
            &mut store,
            &b,
            SESSION,
            "no-implicit-revision",
            &Finalize {
                revise: false,
                ..finalize_input(1, vec![id(4)])
            }
        )
        .await
        .is_err()
    );
    let revised = reports::finalize(
        &mut store,
        &b,
        SESSION,
        "explicit-revision",
        &finalize_input(1, vec![id(4)]),
    )
    .await
    .unwrap();
    assert_eq!(revised.revision, Some(2));
    assert_eq!(revised.report_id, first.report_id);
    let latest = reports::report(&mut store, PROJECT, SESSION, None)
        .await
        .unwrap();
    report_shape(&latest);
    f.trace_sources(&latest).await;
    assert_eq!(latest.revision, 2);
    let first_close = |doc: &reports::Sealed| {
        doc.sections[0]
            .entries
            .iter()
            .find(|entry| entry.text.starts_with("本轮首次收尾时间为 "))
            .map(|entry| (entry.text.clone(), entry.source_ids.clone()))
            .unwrap()
    };
    assert_eq!(first_close(&sealed), first_close(&latest));
    assert!(
        latest.sections[0]
            .entries
            .iter()
            .any(|entry| entry.text.starts_with("第 2 版报告的封存取证时间"))
    );
    assert_ne!(latest.content_hash, sealed.content_hash);
    assert!(
        latest.cutoff_sequence.parse::<i64>().unwrap()
            > sealed.cutoff_sequence.parse::<i64>().unwrap()
    );
    assert!(f.source_links(&latest).await.contains(&id(4)));
    assert!(!f.source_links(&sealed).await.contains(&id(4)));
    assert_eq!(
        f.stored(1).await,
        before,
        "sealed bytes and hash are immutable"
    );
    assert_eq!(
        serde_json::to_string(
            &reports::report(&mut store, PROJECT, SESSION, Some(1))
                .await
                .unwrap()
        )
        .unwrap(),
        serialized
    );
    let detail = reports::session(&mut store, PROJECT, SESSION)
        .await
        .unwrap();
    assert_eq!(detail.revisions.len(), 2);
    assert_eq!(detail.session.latest_revision, 2);
    assert_eq!(detail.session.session_status, "done");
    assert_eq!(detail.task_uuids, vec![TASK]);
    assert_eq!(
        reports::sessions(&mut store, PROJECT, None, 20)
            .await
            .unwrap()
            .len(),
        1
    );
    f.task_unchanged().await;
    store.close().await.unwrap();
    let mut reopened = RoundStore::open(&f.db, &f.identity).await.unwrap();
    assert_eq!(
        reports::report(&mut reopened, PROJECT, SESSION, None)
            .await
            .unwrap()
            .content_hash,
        latest.content_hash
    );
    reopened.close().await.unwrap();
}

#[tokio::test]
async fn cross_session_and_project_evidence_never_enter_current_report() {
    let (f, mut store) = Fixture::new(Environment::Development).await;
    f.create(&mut store, PROJECT, SESSION, "create-current")
        .await;
    f.create(&mut store, PROJECT, OTHER_SESSION, "create-other-session")
        .await;
    f.create(&mut store, FOREIGN, SESSION, "create-other-project")
        .await;
    for (project, session, worktree, n) in [
        (PROJECT, OTHER_SESSION, "other-session", 20),
        (FOREIGN, SESSION, "other-project", 21),
    ] {
        let b = f.local_binding(project, session, worktree);
        f.register_local(&mut store, &b).await;
        f.scan(&mut store, &b, n).await;
    }
    let b = f.binding(PROJECT);
    for n in [20, 21, 99] {
        assert!(
            reports::finalize(
                &mut store,
                &b,
                SESSION,
                &format!("bad-reference-{n}"),
                &finalize_input(0, vec![id(n)])
            )
            .await
            .is_err(),
            "unavailable/foreign evidence cannot be attributed by supplied ID"
        );
    }
    reports::finalize(
        &mut store,
        &b,
        SESSION,
        "seal-with-gaps",
        &finalize_input(0, vec![]),
    )
    .await
    .unwrap();
    let sealed = reports::report(&mut store, PROJECT, SESSION, None)
        .await
        .unwrap();
    report_shape(&sealed);
    f.trace_sources(&sealed).await;
    let links = f.source_links(&sealed).await;
    assert!(!links.contains(&id(20)) && !links.contains(&id(21)));
    let text = serde_json::to_string(&sealed).unwrap();
    assert!(!text.contains(&id(20)) && !text.contains(&id(21)));
    assert!(
        !sealed.gaps.is_empty(),
        "missing Git/test/build/remote data must retain coverage gaps"
    );
    assert!(
        sealed
            .sections
            .iter()
            .flat_map(|s| &s.entries)
            .any(|e| matches!(e.kind, EntryKind::Gap))
    );
    assert!(
        reports::report(&mut store, FOREIGN, OTHER_SESSION, None)
            .await
            .is_err()
    );
    f.task_unchanged().await;
    store.close().await.unwrap();
}

#[tokio::test]
async fn old_sha_tests_builds_and_remote_success_are_not_current_quality_facts() {
    let (f, mut store) = Fixture::new(Environment::Development).await;
    f.create(&mut store, PROJECT, SESSION, "create-old-sha")
        .await;
    let local = f.local_binding(PROJECT, SESSION, "native-main");
    f.register_local(&mut store, &local).await;
    f.scan(&mut store, &local, 30).await;
    f.run(&mut store, &local, 31, None).await;
    f.run(&mut store, &local, 32, Some("passes")).await;
    let old = f.head();
    remote(&mut store, &old).await;
    let remote_source = f.remote_success_source(&old).await;
    fs::write(f.tree.join("观察.txt"), "new committed head\n").unwrap();
    git(&f.git, &f.tree, &["add", "观察.txt"]);
    git(&f.git, &f.tree, &["commit", "-m", "synthetic new head"]);
    assert_ne!(f.head(), old);
    f.scan(&mut store, &local, 33).await;
    reports::finalize(
        &mut store,
        &f.binding(PROJECT),
        SESSION,
        "seal-old-head",
        &finalize_input(0, vec![]),
    )
    .await
    .unwrap();
    let report = reports::report(&mut store, PROJECT, SESSION, None)
        .await
        .unwrap();
    report_shape(&report);
    f.trace_sources(&report).await;
    assert!(!report.gaps.is_empty());
    let quality = report.sections.iter().find(|s| s.code == "D").unwrap();
    let current = f.head();
    // Retaining an old success is legitimate only with attribution, both SHAs
    // and an explicit applicability gap. It must never become current quality.
    for n in [31, 32] {
        let evidence = format!("evidence:{}", id(n));
        let old_run = quality
            .entries
            .iter()
            .find(|e| e.source_ids.contains(&evidence))
            .expect("historical run remains traceable");
        assert!(matches!(old_run.kind, EntryKind::Declaration));
        assert!(old_run.text.contains(&old) && old_run.text.contains(&current));
        assert!(
            report
                .sections
                .iter()
                .flat_map(|s| &s.entries)
                .any(|e| { matches!(e.kind, EntryKind::Gap) && e.source_ids.contains(&evidence) }),
            "old success requires an attributed current-quality gap"
        );
    }
    assert!(
        report.sections.iter().flat_map(|s| &s.entries).any(|e| {
            matches!(e.kind, EntryKind::Gap)
                && e.source_ids.contains(&remote_source)
                && e.text.contains(&old)
                && e.text.contains(&current)
        }),
        "old remote success must have an explicit gap against the new local head"
    );
    f.task_unchanged().await;
    store.close().await.unwrap();
}
