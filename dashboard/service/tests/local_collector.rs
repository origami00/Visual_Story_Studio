#![cfg(windows)]
//! Independent G03 native-entry tests. Every path and database is synthetic.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use vss_dashboard_service::collectors::local::{LocalAction, LocalBinding, LocalPaths, execute};
use vss_dashboard_service::*;

const P: &str = "10000000-0000-4000-8000-000000000001";
const S: &str = "30000000-0000-4000-8000-000000000001";
const T: &str = "50000000-0000-4000-8000-000000000001";
fn id(n: u32) -> String {
    format!("60000000-0000-4000-8000-{n:012}")
}
fn installed(name: &str) -> PathBuf {
    let out = Command::new("where.exe").arg(name).output().unwrap();
    assert!(out.status.success());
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
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}
struct Fixture {
    _root: tempfile::TempDir,
    db: PathBuf,
    base: PathBuf,
    trees: Vec<PathBuf>,
    inbox: PathBuf,
    git: PathBuf,
    identity: StoreIdentity,
}
impl Fixture {
    async fn new() -> (Self, RoundStore) {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().join("合成主仓库");
        fs::create_dir(&base).unwrap();
        let git_exe = installed("git.exe");
        git(&git_exe, &base, &["init", "--initial-branch=qa-main"]);
        git(&git_exe, &base, &["config", "user.name", "Synthetic QA"]);
        git(
            &git_exe,
            &base,
            &["config", "user.email", "qa@example.invalid"],
        );
        for name in ["暂存.txt", "未暂存.txt"] {
            fs::write(base.join(name), "initial\n").unwrap();
        }
        fs::write(base.join("probe.rs"), "#[test] fn passes(){assert_eq!(2+2,4);} #[test] fn fails(){panic!(\"synthetic expected failure\");} fn main(){}\n").unwrap();
        git(&git_exe, &base, &["add", "."]);
        git(&git_exe, &base, &["commit", "-m", "synthetic initial"]);
        let mut trees = Vec::new();
        for n in 0..2 {
            let tree = root.path().join(format!("中文工作树{n}"));
            git(
                &git_exe,
                &base,
                &[
                    "worktree",
                    "add",
                    "-b",
                    &format!("qa-{n}"),
                    tree.to_str().unwrap(),
                ],
            );
            trees.push(tree);
        }
        let inbox = root.path().join("独立回执");
        fs::create_dir(&inbox).unwrap();
        let identity = StoreIdentity {
            app_identity: "vss.dashboard.development".into(),
            environment: Environment::Development,
            instance_id: id(90),
            data_generation: id(91),
        };
        let db = root.path().join("development.sqlite");
        let mut store = RoundStore::create(&db, &identity).await.unwrap();
        for (p, r) in [(P, "synthetic"), ("other-project", "other")] {
            store
                .register_project(NewProject {
                    project_id: p,
                    repository_id: r,
                    name: r,
                })
                .await
                .unwrap();
        }
        store
            .register_development_session(NewDevelopmentSession {
                project_id: P,
                session_id: S,
                session_number: 1,
                initiator: "synthetic-owner",
            })
            .await
            .unwrap();
        store
            .register_task(NewTask {
                project_id: P,
                task_uuid: T,
                task_id: "QA",
                title: "Synthetic",
                initial_status: InitialTaskStatus::Ready,
            })
            .await
            .unwrap();
        store
            .assign_development_session_task(P, S, T)
            .await
            .unwrap();
        store
            .register_event_source(NewEventSource {
                project_id: P,
                source_id: "local-qa",
                principal_id: "qa-principal",
                source_kind: EventSourceKind::Operator,
            })
            .await
            .unwrap();
        (
            Self {
                _root: root,
                db,
                base,
                trees,
                inbox,
                git: git_exe,
                identity,
            },
            store,
        )
    }
    fn binding(&self, n: usize) -> LocalBinding {
        LocalBinding {
            project_id: P.into(),
            source_id: "local-qa".into(),
            principal_id: "qa-principal".into(),
            development_session_id: S.into(),
            task_uuid: T.into(),
            worktree_id: format!("qa-worktree-{n}"),
        }
    }
    fn paths(&self, n: usize) -> LocalPaths {
        LocalPaths {
            worktree: self.trees[n].clone(),
            common_dir: self.base.join(".git"),
            git_exe: self.git.clone(),
            inbox: self.inbox.clone(),
        }
    }
    async fn db(&self) -> SqliteConnection {
        SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&self.db))
            .await
            .unwrap()
    }
    async fn count(&self, table: &str) -> i64 {
        sqlx::query_scalar(match table {
            "git_snapshots" => "SELECT count(*) FROM git_snapshots",
            "development_events" => "SELECT count(*) FROM development_events",
            "test_runs" => "SELECT count(*) FROM test_runs",
            "build_runs" => "SELECT count(*) FROM build_runs",
            _ => panic!("unsupported QA table"),
        })
        .fetch_one(&mut self.db().await)
        .await
        .unwrap()
    }
    fn receipt(&self, n: u32, kind: &str, code: i32, command: Vec<String>, log: Vec<u8>) -> Value {
        let run = id(n);
        fs::write(self.inbox.join(format!("{run}.log")), &log).unwrap();
        json!({"schema_version":1,"run_id":run,"kind":kind,"project_id":P,"worktree_id":"qa-worktree-0","source_id":"local-qa","development_session_id":S,"task_uuid":T,"source_sha":git(&self.git,&self.trees[0], &["rev-parse","HEAD"]),"environment":"development","command":command,"started_at":"2026-11-18T03:00:00Z","finished_at":"2026-11-18T03:00:01Z","exit_code":code,"log_sha256":hex::encode(Sha256::digest(&log)),"total_count":1,"failed_count":if code==0 {0}else{1},"skipped_count":0})
    }
    fn write(&self, n: u32, v: &Value) {
        fs::write(
            self.inbox.join(format!("{}.json", id(n))),
            serde_json::to_vec(v).unwrap(),
        )
        .unwrap();
    }
}

#[tokio::test]
async fn two_linked_worktrees_persist_exact_git_changes_and_scope() {
    let (f, mut store) = Fixture::new().await;
    for n in 0..2 {
        let b = f.binding(n);
        execute(&mut store, &b, LocalAction::Register { paths: f.paths(n) })
            .await
            .unwrap();
        execute(
            &mut store,
            &b,
            LocalAction::Scan {
                snapshot_id: id(70 + n as u32),
            },
        )
        .await
        .unwrap();
        fs::write(f.trees[n].join("暂存.txt"), format!("stage {n}\n")).unwrap();
        git(&f.git, &f.trees[n], &["add", "暂存.txt"]);
        fs::write(f.trees[n].join("未暂存.txt"), "unstaged\n").unwrap();
        fs::write(f.trees[n].join("新增中文.txt"), "untracked\n").unwrap();
        for name in [".env", "secrets", "assets", "backups"] {
            let p = f.trees[n].join(name);
            if name == ".env" {
                fs::write(p, "SYNTHETIC_ONLY").unwrap();
            } else {
                fs::create_dir(&p).unwrap();
                fs::write(p.join("excluded.txt"), "SYNTHETIC_ONLY").unwrap();
            }
        }
        execute(
            &mut store,
            &b,
            LocalAction::Scan {
                snapshot_id: id(n as u32 + 1),
            },
        )
        .await
        .unwrap();
        let rows:Vec<(String,String)>=sqlx::query_as("SELECT relative_path,git_status FROM file_changes WHERE git_snapshot_id=? ORDER BY relative_path").bind(id(n as u32+1)).fetch_all(&mut f.db().await).await.unwrap();
        assert_eq!(
            rows.len(),
            3,
            "excluded files must never enter observations: {rows:?}"
        );
        assert!(rows.contains(&("暂存.txt".into(), "M ".into())));
        assert!(rows.contains(&("未暂存.txt".into(), " M".into())));
        assert!(rows.contains(&("新增中文.txt".into(), "??".into())));
    }
    assert_eq!(f.count("git_snapshots").await, 4);
    let before = f.count("development_events").await;
    let events: Vec<String> =
        sqlx::query_scalar("SELECT event_type FROM development_events ORDER BY sequence_number")
            .fetch_all(&mut f.db().await)
            .await
            .unwrap();
    assert_eq!(before, 4);
    assert_eq!(
        events
            .iter()
            .filter(|name| *name == "project.updated")
            .count(),
        2
    );
    assert_eq!(
        events
            .iter()
            .filter(|name| *name == "git.working_tree_changed")
            .count(),
        2
    );
    execute(
        &mut store,
        &f.binding(0),
        LocalAction::Scan { snapshot_id: id(1) },
    )
    .await
    .unwrap();
    assert_eq!(
        f.count("git_snapshots").await,
        4,
        "stable retry cannot duplicate a capture"
    );
    store
        .register_event_source(NewEventSource {
            project_id: P,
            source_id: "second-local-qa",
            principal_id: "second-principal",
            source_kind: EventSourceKind::Operator,
        })
        .await
        .unwrap();
    let mut second = f.binding(0);
    second.source_id = "second-local-qa".into();
    second.principal_id = "second-principal".into();
    assert!(
        execute(
            &mut store,
            &second,
            LocalAction::Scan {
                snapshot_id: id(12)
            }
        )
        .await
        .is_err()
    );
    assert!(
        execute(&mut store, &second, LocalAction::Import { run_id: id(99) })
            .await
            .is_err()
    );
    assert!(
        execute(
            &mut store,
            &second,
            LocalAction::Register { paths: f.paths(0) }
        )
        .await
        .is_err()
    );
    let moved = f._root.path().join("registered-tree-moved");
    fs::rename(&f.trees[0], &moved).unwrap();
    fs::create_dir(&f.trees[0]).unwrap();
    fs::copy(moved.join(".git"), f.trees[0].join(".git")).unwrap();
    assert!(
        execute(
            &mut store,
            &f.binding(0),
            LocalAction::Scan {
                snapshot_id: id(13)
            }
        )
        .await
        .is_err(),
        "replacement directory must not inherit registration"
    );
    assert_eq!(f.count("git_snapshots").await, 4);
    let mut cross = f.binding(0);
    cross.project_id = "other-project".into();
    assert!(
        execute(
            &mut store,
            &cross,
            LocalAction::Scan {
                snapshot_id: id(10)
            }
        )
        .await
        .is_err()
    );
    let mut wrong = f.paths(0);
    wrong.worktree = f.base.clone();
    assert!(
        execute(
            &mut store,
            &f.binding(0),
            LocalAction::Register { paths: wrong }
        )
        .await
        .is_err()
    );
    store.revoke_event_source(P, "local-qa").await.unwrap();
    assert!(
        execute(
            &mut store,
            &f.binding(0),
            LocalAction::Scan {
                snapshot_id: id(11)
            }
        )
        .await
        .is_err()
    );
    assert_eq!(f.count("development_events").await, before);
    store.close().await.unwrap();
    let reopened = RoundStore::open(&f.db, &f.identity).await.unwrap();
    assert_eq!(f.count("git_snapshots").await, 4);
    reopened.close().await.unwrap();
}

#[tokio::test]
async fn actual_test_build_receipts_retries_failures_and_invalid_inputs() {
    let (f, mut store) = Fixture::new().await;
    let b = f.binding(0);
    execute(&mut store, &b, LocalAction::Register { paths: f.paths(0) })
        .await
        .unwrap();
    let rustc = installed("rustc.exe");
    let testexe = f.inbox.join("synthetic-tests.exe");
    let buildargs = vec![
        "--edition=2024".to_owned(),
        "--test".into(),
        "probe.rs".into(),
        "-o".into(),
        testexe.to_str().unwrap().into(),
    ];
    let out = Command::new(&rustc)
        .current_dir(&f.trees[0])
        .args(&buildargs)
        .output()
        .unwrap();
    assert!(out.status.success());
    let mut argv = vec![rustc.to_string_lossy().into_owned()];
    argv.extend(buildargs);
    let v = f.receipt(20, "build", 0, argv, [out.stdout, out.stderr].concat());
    let mut v = v;
    for key in ["total_count", "failed_count", "skipped_count"] {
        v.as_object_mut().unwrap().remove(key);
    }
    f.write(20, &v);
    execute(&mut store, &b, LocalAction::Import { run_id: id(20) })
        .await
        .unwrap();
    for (n, test) in [(21, "passes"), (22, "fails")] {
        let out = Command::new(&testexe)
            .args(["--exact", test])
            .output()
            .unwrap();
        let v = f.receipt(
            n,
            "test",
            out.status.code().unwrap(),
            vec![
                testexe.to_string_lossy().into_owned(),
                "--exact".into(),
                test.into(),
            ],
            [out.stdout, out.stderr].concat(),
        );
        f.write(n, &v);
        execute(&mut store, &b, LocalAction::Import { run_id: id(n) })
            .await
            .unwrap();
        execute(&mut store, &b, LocalAction::Import { run_id: id(n) })
            .await
            .unwrap();
    }
    assert_eq!(f.count("test_runs").await, 2);
    assert_eq!(f.count("build_runs").await, 1);
    let codes: Vec<i64> =
        sqlx::query_scalar("SELECT exit_code FROM test_runs ORDER BY test_run_id")
            .fetch_all(&mut f.db().await)
            .await
            .unwrap();
    assert_eq!(codes, vec![0, 101]);
    let before = f.count("development_events").await;
    for (n, field, value) in [
        (30, "log_sha256", json!("0".repeat(64))),
        (31, "schema_version", json!(2)),
        (32, "exit_code", Value::Null),
        (33, "failed_count", Value::Null),
        (34, "worktree_id", json!("unknown")),
        (35, "project_id", json!("other-project")),
    ] {
        let mut v = f.receipt(
            n,
            "test",
            0,
            vec!["synthetic-test".into()],
            b"synthetic invalid".to_vec(),
        );
        if value.is_null() {
            v.as_object_mut().unwrap().remove(field);
        } else {
            v[field] = value;
        }
        f.write(n, &v);
        assert!(
            execute(&mut store, &b, LocalAction::Import { run_id: id(n) })
                .await
                .is_err(),
            "invalid {field} accepted"
        );
    }
    assert!(
        execute(&mut store, &b, LocalAction::Import { run_id: id(99) })
            .await
            .is_err()
    );
    let mut conflict: Value =
        serde_json::from_slice(&fs::read(f.inbox.join(format!("{}.json", id(21)))).unwrap())
            .unwrap();
    conflict["exit_code"] = json!(1);
    f.write(21, &conflict);
    assert!(
        execute(&mut store, &b, LocalAction::Import { run_id: id(21) })
            .await
            .is_err()
    );
    assert_eq!(f.count("development_events").await, before);
    assert_eq!(f.count("test_runs").await, 2);

    // A real successful receipt remains attached to the revision actually tested.
    let mut original: Value =
        serde_json::from_slice(&fs::read(f.inbox.join(format!("{}.json", id(21)))).unwrap())
            .unwrap();
    original["exit_code"] = json!(0);
    let old_sha = original["source_sha"].as_str().unwrap().to_owned();
    fs::write(
        f.trees[0].join("new-revision.txt"),
        "later synthetic revision",
    )
    .unwrap();
    git(&f.git, &f.trees[0], &["add", "new-revision.txt"]);
    git(&f.git, &f.trees[0], &["commit", "-m", "advance after test"]);
    let current_sha = git(&f.git, &f.trees[0], &["rev-parse", "HEAD"]);
    assert_ne!(current_sha, old_sha);
    let success_before: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM development_events WHERE event_type='test.succeeded'",
    )
    .fetch_one(&mut f.db().await)
    .await
    .unwrap();
    for n in 40..44 {
        let mut receipt = original.clone();
        receipt["run_id"] = json!(id(n));
        fs::copy(
            f.inbox.join(format!("{}.log", id(21))),
            f.inbox.join(format!("{}.log", id(n))),
        )
        .unwrap();
        match n {
            41 => {
                for k in ["total_count", "failed_count", "skipped_count"] {
                    receipt.as_object_mut().unwrap().remove(k);
                }
            }
            42 => {
                receipt["total_count"] = json!(0);
            }
            43 => {
                receipt["skipped_count"] = json!(1);
            }
            _ => {}
        }
        f.write(n, &receipt);
        execute(&mut store, &b, LocalAction::Import { run_id: id(n) })
            .await
            .unwrap();
        let saved: String =
            sqlx::query_scalar("SELECT source_sha FROM test_runs WHERE test_run_id=?")
                .bind(id(n))
                .fetch_one(&mut f.db().await)
                .await
                .unwrap();
        assert_eq!(saved, old_sha);
    }
    let success_after: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM development_events WHERE event_type='test.succeeded'",
    )
    .fetch_one(&mut f.db().await)
    .await
    .unwrap();
    assert_eq!(
        success_after,
        success_before + 1,
        "only positive known coverage produces success; all four receipts retain old SHA"
    );
    assert_eq!(f.count("test_runs").await, 6);
    for n in 41..44 {
        let notification: String =
            sqlx::query_scalar("SELECT event_type FROM development_events WHERE event_id=?")
                .bind(id(n))
                .fetch_one(&mut f.db().await)
                .await
                .unwrap();
        assert_eq!(notification, "project.updated");
    }
}

#[tokio::test]
async fn hardlinked_tracked_file_is_rejected_without_persisting_facts() {
    let (f, mut store) = Fixture::new().await;
    let binding = f.binding(0);
    execute(
        &mut store,
        &binding,
        LocalAction::Register { paths: f.paths(0) },
    )
    .await
    .unwrap();
    // Both paths are harmless fresh synthetic data. The source sits outside all Git roots.
    let outside = f._root.path().join("outside-ordinary-file.txt");
    fs::write(&outside, "synthetic outside content\n").unwrap();
    let tracked = f.trees[0].join("未暂存.txt");
    fs::remove_file(&tracked).unwrap();
    fs::hard_link(&outside, &tracked).unwrap();
    let original = fs::read(&outside).unwrap();
    assert!(
        execute(
            &mut store,
            &binding,
            LocalAction::Scan {
                snapshot_id: id(80)
            }
        )
        .await
        .is_err(),
        "a tracked hardlink must be rejected before Git inspects it"
    );
    assert_eq!(fs::read(&outside).unwrap(), original);
    assert_eq!(f.count("git_snapshots").await, 0);
    assert_eq!(f.count("development_events").await, 0);
    let facts: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM file_changes) + (SELECT count(*) FROM evidence)",
    )
    .fetch_one(&mut f.db().await)
    .await
    .unwrap();
    assert_eq!(
        facts, 0,
        "failed collection must leave neither change nor evidence rows"
    );
}
