//! DDP-09 data-volume evidence using a disposable, bound Windows store.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Instant;

use super::*;
use crate::{
    AgentExecution, EventScope, EventSourceKind, InitialTaskStatus, NewAgent, NewAgentSession,
    NewDevelopmentSession, NewEventSource, NewTask,
};
use serde_json::json;

mod load;

const ROOT_ENV: &str = "VSS_DDP09_SCALE_ROOT";
const READY: &str = "VSS_SCALE_AUTHENTICATED_READY";
const SOURCE: &str = "scale-history-source";
const PRINCIPAL: &str = "scale-history-principal";
const AGENTS: usize = 30;
const SESSIONS: usize = 10;
const WORKTREES: usize = 20;
const SAMPLES: usize = 20;

fn synthetic_id(kind: u32, n: usize) -> String {
    format!("{kind:08x}-0000-4000-8000-{n:012x}")
}

fn launch_options(scoped: bool) -> LaunchOptions {
    LaunchOptions {
        environment: Environment::Development,
        project_id: scoped.then(|| ALPHA.to_owned()),
        bootstrap: NONCE,
    }
}

fn profile_root() -> PathBuf {
    let requested = std::env::var_os(ROOT_ENV).expect("seeded scale fixture directory required");
    let root = std::fs::canonicalize(requested).unwrap();
    let temp = std::fs::canonicalize(std::env::temp_dir()).unwrap();
    assert_eq!(root.parent(), Some(temp.as_path()));
    assert!(
        root.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("vss-ddp09-scale-")
    );
    root
}

fn milliseconds(at: Instant) -> f64 {
    at.elapsed().as_secs_f64() * 1000.0
}

fn summary(samples: &[f64]) -> Value {
    let mut ordered = samples.to_vec();
    ordered.sort_by(f64::total_cmp);
    let percentile = |p: f64| ordered[(ordered.len() as f64 * p).ceil() as usize - 1];
    json!({
        "sample_count": ordered.len(),
        "first_ms": samples[0],
        "p50_ms": percentile(0.50),
        "p95_ms": percentile(0.95),
        "p99_ms": percentile(0.99),
        "max_ms": ordered.last().unwrap(),
        "values_ms": samples,
    })
}

#[tokio::test]
#[ignore = "child process for isolated DDP-09 scale measurements"]
async fn boot_seeded_runtime() {
    let root = profile_root();
    let runtime = Runtime::start_in(&root, launch_options(true), 0)
        .await
        .unwrap();
    runtime
        .run_verified(future::ready(()), |ready| {
            assert_eq!(ready.project_id.as_deref(), Some(ALPHA));
            println!("{READY} {}", ready.instance_id);
            Ok(())
        })
        .await
        .unwrap();
}

fn authenticated_boot(root: &Path, instance: &str) -> f64 {
    let executable = std::env::current_exe().unwrap();
    let mut command = Command::new(executable);
    command
        .args([
            "runtime::tests::scale::boot_seeded_runtime",
            "--ignored",
            "--exact",
            "--nocapture",
        ])
        .env(ROOT_ENV, root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    let started = Instant::now();
    let mut child = command.spawn().unwrap();
    let pipe = child.stdout.take().unwrap();
    let prefix = format!("{READY} {instance}");
    let (sender, receiver) = mpsc::sync_channel(1);
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(pipe).lines() {
            let Ok(line) = line else { break };
            if line.ends_with(&prefix) {
                let _ = sender.try_send(milliseconds(started));
            }
        }
    });
    let elapsed = receiver.recv_timeout(Duration::from_secs(15));
    let deadline = Instant::now() + Duration::from_secs(10);
    let success = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status.success();
        }
        if elapsed.is_err() || Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            break false;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    reader.join().unwrap();
    assert!(
        success,
        "scale runtime child failed to verify or cleanly exit"
    );
    elapsed.expect("authenticated startup receipt must match the seeded instance")
}

struct SeededScale {
    ready: ReadyStatus,
    sqlite: String,
    database_bytes: u64,
}

fn fixture_size(tasks: usize, events: usize) -> Value {
    json!({
        "projects": 1, "agents": AGENTS, "open_sessions": SESSIONS,
        "agent_sessions": SESSIONS, "worktree_records": WORKTREES,
        "tasks": tasks, "historical_events": events,
    })
}

fn profile_size() -> (usize, usize, usize) {
    if std::env::var_os("VSS_DDP09_SCALE_SMOKE").is_some_and(|value| value == "1") {
        (100, 1_000, 3)
    } else {
        (10_000, 1_000_000, SAMPLES)
    }
}

async fn seed_scale_fixture(base: &Path, tasks: usize, events: usize) -> SeededScale {
    assert!(std::fs::read_dir(base).unwrap().next().is_none());
    let mut runtime = Runtime::start_in(base, launch_options(false), 0)
        .await
        .unwrap();
    let ready = runtime.ready();
    let store = &mut runtime.store;
    store
        .register_project(NewProject {
            project_id: ALPHA,
            repository_id: "synthetic-scale",
            name: "Synthetic full-volume dashboard",
        })
        .await
        .unwrap();
    let agents: Vec<_> = (1..=AGENTS).map(|n| synthetic_id(0xa1000000, n)).collect();
    for (n, id) in agents.iter().enumerate() {
        store
            .register_agent(NewAgent {
                agent_uuid: id,
                agent_id: &format!("scale-agent-{}", n + 1),
                role: "Synthetic scale agent",
            })
            .await
            .unwrap();
        store.assign_project_agent(ALPHA, id).await.unwrap();
    }
    let development: Vec<_> = (1..=SESSIONS)
        .map(|n| synthetic_id(0xa2000000, n))
        .collect();
    let active_agents: Vec<_> = (1..=SESSIONS)
        .map(|n| synthetic_id(0xa3000000, n))
        .collect();
    for n in 0..SESSIONS {
        store
            .register_development_session(NewDevelopmentSession {
                project_id: ALPHA,
                session_id: &development[n],
                session_number: (n + 1) as i64,
                initiator: PRINCIPAL,
            })
            .await
            .unwrap();
        store
            .register_agent_session(NewAgentSession {
                project_id: ALPHA,
                agent_session_id: &active_agents[n],
                agent_uuid: &agents[n],
                development_session_id: &development[n],
                principal_id: PRINCIPAL,
            })
            .await
            .unwrap();
    }
    store
        .register_event_source(NewEventSource {
            project_id: ALPHA,
            source_id: SOURCE,
            principal_id: PRINCIPAL,
            source_kind: EventSourceKind::Agent,
        })
        .await
        .unwrap();
    for n in 1..=tasks {
        store
            .register_task(NewTask {
                project_id: ALPHA,
                task_uuid: &synthetic_id(0xa4000000, n),
                task_id: &format!("SCALE-{n:05}"),
                title: "Synthetic task projection",
                initial_status: InitialTaskStatus::Ready,
            })
            .await
            .unwrap();
    }
    for n in 1..=WORKTREES {
        let name = format!("synthetic-worktree-{n:02}");
        let locator = base.join(&name);
        std::fs::create_dir(&locator).unwrap();
        sqlx::query("INSERT INTO worktree_registry(project_id,worktree_id,controlled_locator) VALUES (?,?,?)")
            .bind(ALPHA).bind(&name).bind(locator.to_str().unwrap())
            .execute(&mut store.connection).await.unwrap();
    }
    let sessions: Vec<_> = (0..SESSIONS)
        .map(|n| {
            (
                development[n].as_str(),
                AgentExecution {
                    agent_uuid: &agents[n],
                    agent_session_id: &active_agents[n],
                },
            )
        })
        .collect();
    store
        .seed_scale_history(
            EventScope {
                project_id: ALPHA,
                source_id: SOURCE,
                principal_id: PRINCIPAL,
            },
            &sessions,
            events,
        )
        .await
        .unwrap();
    let counts: (i64, i64, i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM projects), (SELECT COUNT(*) FROM agents),
                (SELECT COUNT(*) FROM development_sessions WHERE session_status='in_progress'),
                (SELECT COUNT(*) FROM agent_sessions), (SELECT COUNT(*) FROM worktree_registry),
                (SELECT COUNT(*) FROM task_projection), (SELECT COUNT(*) FROM development_events)",
    )
    .fetch_one(&mut store.connection)
    .await
    .unwrap();
    assert_eq!(
        counts,
        (
            1,
            AGENTS as i64,
            SESSIONS as i64,
            SESSIONS as i64,
            WORKTREES as i64,
            tasks as i64,
            events as i64
        )
    );
    let invalid: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pragma_foreign_key_check")
        .fetch_one(&mut store.connection)
        .await
        .unwrap();
    assert_eq!(invalid, 0);
    let sqlite: String = sqlx::query_scalar("SELECT sqlite_version()")
        .fetch_one(&mut store.connection)
        .await
        .unwrap();
    let database = StoreFiles::in_root(&runtime.lease._root).database;
    runtime.serve(future::ready(())).await.unwrap();
    SeededScale {
        ready,
        sqlite,
        database_bytes: std::fs::metadata(database).unwrap().len(),
    }
}

#[tokio::test]
#[ignore = "prepares a disposable full-volume store for the native Release package"]
async fn prepare_release_store() {
    let root = profile_root();
    let (tasks, events, _) = profile_size();
    let started = Instant::now();
    let seed = seed_scale_fixture(&root, tasks, events).await;
    println!(
        "VSS_SCALE_FIXTURE_READY {}",
        json!({
            "instance_id": seed.ready.instance_id,
            "data_generation": seed.ready.data_generation,
            "sqlite": seed.sqlite,
            "database_bytes": seed.database_bytes,
            "seed_ms": milliseconds(started),
            "dataset": fixture_size(tasks, events),
        })
    );
}

#[tokio::test]
#[ignore = "bounded full-volume synthetic DDP-09 benchmark"]
async fn profile_full_history() {
    let (tasks, events, samples) = profile_size();
    let root = tempfile::Builder::new()
        .prefix("vss-ddp09-scale-")
        .tempdir()
        .unwrap();
    let base = root.path();
    let seed_started = Instant::now();
    let seed = seed_scale_fixture(base, tasks, events).await;
    let elapsed_seed = milliseconds(seed_started);
    println!("VSS_SCALE_SEEDED {events} events and {tasks} task projections");

    let startup: Vec<_> = (0..samples)
        .map(|_| authenticated_boot(base, &seed.ready.instance_id))
        .collect();
    let mut reader = Runtime::start_in(base, launch_options(true), 0)
        .await
        .unwrap();
    let mut overview = Vec::with_capacity(samples);
    let mut tail = Vec::with_capacity(samples);
    for _ in 0..samples {
        let started = Instant::now();
        let view = reader.store.round_snapshot(ALPHA).await.unwrap().unwrap();
        overview.push(milliseconds(started));
        assert_eq!(view.bounds.head, events as i64);
        assert_eq!(view.tasks.len(), tasks);
        assert_eq!(view.sessions.len(), SESSIONS);

        let cursor = events as i64 - crate::store::REPLAY_LIMIT as i64;
        assert!(view.bounds.floor <= cursor);
        let started = Instant::now();
        let page = reader
            .store
            .replay_after(ALPHA, cursor)
            .await
            .unwrap()
            .unwrap();
        tail.push(milliseconds(started));
        assert_eq!(page.bounds.head, events as i64);
        assert_eq!(
            page.events
                .iter()
                .map(|row| row.sequence)
                .collect::<Vec<_>>(),
            (cursor + 1..=events as i64).collect::<Vec<_>>()
        );
    }
    reader.serve(future::ready(())).await.unwrap();
    println!(
        "{}",
        json!({
            "profile": "ddp09-scale-storage-and-authenticated-native-startup",
            "smoke": tasks != 10_000,
            "sqlite": seed.sqlite,
            "seed_ms": elapsed_seed,
            "database_bytes": seed.database_bytes,
            "dataset": fixture_size(tasks, events),
            "startup_to_verified_status_ms": summary(&startup),
            "snapshot_store_query_ms": summary(&overview),
            "tail_store_replay_batch_ms": summary(&tail),
            "errors": 0
        })
    );
}

#[tokio::test]
async fn relocated_scale_fixture_preserves_the_managed_profile() {
    let source = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    let seed = seed_scale_fixture(source.path(), 2, 16).await;
    let dashboard = target.path().join("VisualStoryStudio").join("Dashboard");
    std::fs::create_dir_all(&dashboard).unwrap();
    let error = Runtime::start_in(target.path(), launch_options(true), 0)
        .await
        .err()
        .expect("a default Windows directory is not a private Dashboard root");
    assert!(matches!(
        error,
        RuntimeError::Path(PathError::UnsafePath(_))
    ));
    std::fs::remove_dir(&dashboard).unwrap();
    std::fs::remove_dir(dashboard.parent().unwrap()).unwrap();

    std::fs::rename(
        source.path().join("VisualStoryStudio"),
        target.path().join("VisualStoryStudio"),
    )
    .unwrap();
    let runtime = Runtime::start_in(target.path(), launch_options(true), 0)
        .await
        .unwrap();
    let ready = runtime.ready();
    assert_eq!(ready.instance_id, seed.ready.instance_id);
    assert_eq!(ready.data_generation, seed.ready.data_generation);
    assert_eq!(ready.project_id.as_deref(), Some(ALPHA));
    runtime
        .run_verified(future::ready(()), |_| Ok(()))
        .await
        .unwrap();
}
