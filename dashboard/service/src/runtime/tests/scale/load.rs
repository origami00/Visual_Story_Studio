//! Synthetic native HTTP and Edge benchmark with a private test controller.

use std::io::{self, Write};

use sha2::{Digest, Sha256};
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};
use tokio::sync::mpsc;

use super::*;
use crate::api::ingest::LoadProbe;

#[tokio::test]
#[ignore = "use the Windows load controller with a freshly built production dist"]
async fn serve_load_fixture() {
    let root = tempfile::Builder::new()
        .prefix("vss-ddp09-load-")
        .tempdir()
        .unwrap();
    let (tasks, history) = profile_size();
    let started = Instant::now();
    let seed = seed_scale_fixture(root.path(), tasks, history).await;
    let seeded_ms = milliseconds(started);
    let dist = PathBuf::from(
        std::env::var_os("VSS_DASHBOARD_FIXTURE_DIST").expect("load requires the built dist"),
    );
    let mut options = launch_options(true);
    getrandom::fill(&mut options.bootstrap).unwrap();
    let mut runtime = Runtime::start_in(root.path(), options, 0)
        .await
        .unwrap()
        .with_browser(&dist)
        .unwrap();
    assert_eq!(runtime.ready().data_generation, seed.ready.data_generation);
    assert_eq!(runtime.ready().instance_id, seed.ready.instance_id);
    let database = StoreFiles::in_root(&runtime.lease._root).database;
    let readers = json!({
        "overview": runtime.replay_reader.is_some(),
        "sse": runtime.stream_reader.is_some(),
    });
    let session = synthetic_id(0xa2000000, 1);
    let agent_session = synthetic_id(0xa3000000, 1);
    let agent = synthetic_id(0xa1000000, 1);
    let task = synthetic_id(0xa4000000, 1);
    let store = &mut runtime.store;
    store
        .assign_development_session_task(ALPHA, &session, &task)
        .await
        .unwrap();
    store
        .assign_agent_session_task(ALPHA, &agent_session, &session, &task)
        .await
        .unwrap();
    let probe = Arc::new(LoadProbe::default());
    runtime.load_probe = Some(Arc::clone(&probe));
    let approve = runtime.browser_approver();
    let (audit, mut audit_receiver) = mpsc::channel::<()>(1);
    runtime
        .run_verified(
            async {
                while audit_receiver.recv().await.is_some() {
                    let receipt = audit_events(&database, history as i64).await;
                    control_line("VSS_LOAD_AUDIT ", &receipt).unwrap();
                }
            },
            |ready| {
                control_line(
                    "VSS_LOAD_READY ",
                    &json!({
                        "origin": ready.origin,
                        "project_id": ready.project_id,
                        "instance_id": ready.instance_id,
                        "data_generation": ready.data_generation,
                        "session_id": session,
                        "dataset": fixture_size(tasks, history),
                        "readers": readers,
                        "sqlite": seed.sqlite,
                        "seed_ms": seeded_ms,
                        "database_bytes": seed.database_bytes,
                    }),
                )?;
                std::thread::Builder::new()
                    .name("dashboard-load-control".into())
                    .spawn(move || {
                        let mut input = io::stdin().lock();
                        while let Ok(Some(frame)) = control::read_control_frame(&mut input) {
                            match frame.as_slice() {
                                b"writer" => {
                                    let mut bearer = [0; 32];
                                    let mut csrf = [0; 32];
                                    getrandom::fill(&mut bearer).unwrap();
                                    getrandom::fill(&mut csrf).unwrap();
                                    probe.install(AdapterOptions {
                                        project_id: ALPHA.into(),
                                        source_id: SOURCE.into(),
                                        principal_id: PRINCIPAL.into(),
                                        development_session_id: session.clone(),
                                        agent_uuid: agent.clone(),
                                        agent_session_id: agent_session.clone(),
                                        task_uuid: task.clone(),
                                        bearer,
                                        csrf,
                                    });
                                    let receipt = json!({
                                        "bearer": hex::encode(bearer), "csrf": hex::encode(csrf),
                                    });
                                    bearer.fill(0);
                                    csrf.fill(0);
                                    if control_line("VSS_LOAD_WRITER ", &receipt).is_err() {
                                        break;
                                    }
                                }
                                b"audit" => {
                                    if audit.blocking_send(()).is_err() {
                                        break;
                                    }
                                }
                                _ => match control::parse_control_command(&frame) {
                                    ControlCommand::Stop => break,
                                    ControlCommand::Pair(code) if approve(&code) => {
                                        println!("VSS_PAIR_ACCEPTED")
                                    }
                                    _ => println!("VSS_PAIR_REJECTED"),
                                },
                            }
                        }
                    })?;
                Ok(())
            },
        )
        .await
        .unwrap();
}

fn control_line(prefix: &str, receipt: &Value) -> io::Result<()> {
    let mut output = io::stdout().lock();
    writeln!(output, "{prefix}{receipt}")?;
    output.flush()
}

async fn audit_events(database: &Path, history: i64) -> Value {
    let mut reader = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(database)
            .read_only(true),
    )
    .await
    .unwrap();
    let rows: Vec<(i64, String, String, String)> = sqlx::query_as(
        "SELECT sequence_number, event_id, project_id, source_id
         FROM development_events WHERE sequence_number > ? ORDER BY sequence_number",
    )
    .bind(history)
    .fetch_all(&mut reader)
    .await
    .unwrap();
    reader.close().await.unwrap();

    let mut ids: Vec<_> = rows.iter().map(|(_, id, _, _)| id.as_str()).collect();
    ids.sort_unstable();
    let mut hash = Sha256::new();
    for id in ids {
        hash.update(id);
        hash.update(b"\n");
    }
    json!({
        "count": rows.len(),
        "first_sequence": rows.first().map(|row| row.0),
        "last_sequence": rows.last().map_or(history, |row| row.0),
        "contiguous": rows.iter().enumerate().all(|(i, row)| row.0 == history + i as i64 + 1),
        "expected_scope": rows.iter().all(|row| row.2 == ALPHA && row.3 == SOURCE),
        "sorted_event_id_sha256": hex::encode(hash.finalize()),
    })
}
