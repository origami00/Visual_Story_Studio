//! Native diagnostic for the real correlated query with synthetic receipt distributions.

use std::time::Instant;

use serde_json::{Value, json};

use super::*;

const HISTORY: i64 = 250_000;
const TASKS: i64 = 10_000;
const PROJECT: &str = "synthetic-a";
const SAMPLES: usize = 8;

mod sequence_windows;
use sequence_windows::compare_with_history_windows;

async fn seed(store: &mut RoundStore, layout: i64) {
    sqlx::query(
        "WITH RECURSIVE nums(i) AS (VALUES(1) UNION ALL SELECT i + 1 FROM nums WHERE i < ?)
         INSERT INTO development_events (event_id, project_id, source_id, principal_id,
            event_type, schema_version, idempotency_key, canonical_hash, development_session_id,
            occurred_at, received_at, payload_json)
         SELECT printf('probe-event-%012d', i),
                CASE WHEN i % 37 = 0 THEN 'synthetic-b' ELSE 'synthetic-a' END,
                'synthetic-source', 'synthetic-private-principal', 'synthetic.observed', 1,
                printf('probe-key-%012d', i), zeroblob(32), '00000000-0000-4000-8000-000000000002',
                strftime('%Y-%m-%dT%H:%M:%fZ','now'),
                CASE WHEN (? = 1 AND i IN (21,963)) OR (? = 2 AND i <= 225000)
                          OR (? = 3 AND i % 31 = 0)
                     THEN strftime('%Y-%m-%dT%H:%M:%fZ','now','-8 days')
                     ELSE strftime('%Y-%m-%dT%H:%M:%fZ','now','-3 hours') END, '{}'
         FROM nums",
    )
    .bind(HISTORY)
    .bind(layout)
    .bind(layout)
    .bind(layout)
    .execute(&mut store.connection)
    .await
    .unwrap();
    sqlx::query(
        "WITH RECURSIVE nums(i) AS (VALUES(2) UNION ALL SELECT i + 1 FROM nums WHERE i < ?)
         INSERT INTO development_tasks(project_id,task_uuid,task_id,title,initial_status)
         SELECT ?, printf('synthetic-task-%06d',i), printf('SYNTHETIC-%06d',i),
                'Synthetic task projection', 'ready' FROM nums",
    )
    .bind(TASKS)
    .bind(PROJECT)
    .execute(&mut store.connection)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO task_projection(project_id,task_uuid,status,row_version)
         SELECT project_id,task_uuid,'ready',0 FROM development_tasks
         WHERE project_id=? AND task_uuid LIKE 'synthetic-task-%'",
    )
    .bind(PROJECT)
    .execute(&mut store.connection)
    .await
    .unwrap();
}

fn summarize(mut timings: Vec<f64>) -> Value {
    timings.sort_by(f64::total_cmp);
    let p = |fraction: f64| timings[(timings.len() as f64 * fraction).ceil() as usize - 1];
    json!({"samples":timings.len(),"p50_ms":p(0.5),"p95_ms":p(0.95),"max_ms":timings.last()})
}

async fn sample(store: &mut RoundStore, sql: &str, expected_floor: i64) -> Value {
    // Queries here are assembled solely from module literals and fixed test fragments.
    let plan = sqlx::query(sqlx::AssertSqlSafe(format!("EXPLAIN QUERY PLAN {sql}")))
        .bind(PROJECT)
        .fetch_all(&mut store.connection)
        .await
        .unwrap()
        .iter()
        .map(|row| row.get::<String, _>(3))
        .collect::<Vec<_>>();
    let mut times = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let start = Instant::now();
        let row: ProjectRead = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(PROJECT)
            .fetch_one(&mut store.connection)
            .await
            .unwrap();
        times.push(start.elapsed().as_secs_f64() * 1000.0);
        assert_eq!((row.2, row.3), (HISTORY, expected_floor));
    }
    json!({"latency":summarize(times), "plan":plan})
}

#[tokio::test]
#[ignore = "synthetic native SQLite profiling, runs outside the normal unit suite"]
async fn profile_exact_replay_floor() {
    let floor = "COALESCE((SELECT MAX(sequence_number) FROM development_events
                     WHERE project_id = p.project_id
                       AND julianday(received_at) < julianday('now', '-7 days')), 0)";
    assert!(PROJECT_READ_SQL.contains(floor));
    let control = PROJECT_READ_SQL.replace(floor, "0");
    let explicit = PROJECT_READ_SQL.replace(
        floor,
        &floor.replace(
            "FROM development_events",
            "FROM development_events INDEXED BY qa_receipt_window",
        ),
    );
    let bounded = PROJECT_READ_SQL.replace(
        floor,
        "COALESCE(
           (SELECT MAX(sequence_number) FROM (
              SELECT sequence_number, received_at
              FROM development_events INDEXED BY development_events_project_sequence
              WHERE project_id=p.project_id ORDER BY sequence_number DESC LIMIT 4096
            ) WHERE julianday(received_at) < julianday('now', '-7 days')),
           (SELECT MAX(sequence_number) FROM development_events INDEXED BY qa_receipt_window
            WHERE project_id=p.project_id AND julianday(received_at) < julianday('now','-7 days')),
           0)",
    );
    for (layout, name) in [
        (0, "all hot"),
        (1, "sparse expired rows under a hot suffix"),
        (2, "mostly expired history with a long hot suffix"),
        (3, "interspersed receipt times"),
    ] {
        let mut store = fixture().await;
        seed(&mut store, layout).await;
        let edge = project_read(&mut store.connection, PROJECT)
            .await
            .unwrap()
            .unwrap();
        let mut snapshots = Vec::with_capacity(SAMPLES);
        for _ in 0..SAMPLES {
            let start = Instant::now();
            let overview = store.round_snapshot(PROJECT).await.unwrap().unwrap();
            snapshots.push(start.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(overview.tasks.len() as i64, TASKS);
            assert_eq!(
                (overview.bounds.head, overview.bounds.floor),
                (HISTORY, edge.3)
            );
        }
        let original = sample(&mut store, PROJECT_READ_SQL, edge.3).await;
        let anchor = sample(&mut store, &control, 0).await;
        sqlx::query("CREATE INDEX qa_receipt_window ON development_events(project_id,julianday(received_at),sequence_number)")
            .execute(&mut store.connection).await.unwrap();
        let automatic = sample(&mut store, PROJECT_READ_SQL, edge.3).await;
        let forced = sample(&mut store, &explicit, edge.3).await;
        let short_suffix = sample(&mut store, &bounded, edge.3).await;
        sqlx::query("ANALYZE development_events")
            .execute(&mut store.connection)
            .await
            .unwrap();
        let with_statistics = sample(&mut store, PROJECT_READ_SQL, edge.3).await;
        let sqlite: String = sqlx::query_scalar("SELECT sqlite_version()")
            .fetch_one(&mut store.connection)
            .await
            .unwrap();
        println!(
            "VSS_REPLAY_WINDOW {}",
            json!({
                "sqlite":sqlite, "layout":name, "global_head":HISTORY, "expected_floor":edge.3,
                "original_query":original, "snapshot_store_query":summarize(snapshots),
                "anchor_without_floor":anchor, "index_automatic":automatic,
                "range_forced":forced, "short_suffix_then_range":short_suffix,
                "index_after_analyze":with_statistics
            })
        );
        sqlx::query("DROP INDEX qa_receipt_window")
            .execute(&mut store.connection)
            .await
            .unwrap();
        compare_with_history_windows(&mut store, name, edge.3).await;
    }
}
