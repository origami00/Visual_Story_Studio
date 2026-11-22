//! Experimental in-memory summaries of immutable receipt ranges.

use super::*;

#[derive(Default)]
struct ReceiptWindows {
    project: String,
    head: Option<i64>,
    windows: Vec<ReceiptWindow>,
}

struct ReceiptWindow {
    bucket: i64,
    first: i64,
    last: i64,
    earliest: f64,
    latest: f64,
}

impl ReceiptWindows {
    async fn floor(
        &mut self,
        connection: &mut SqliteConnection,
        project: &str,
        head: i64,
        cutoff: f64,
    ) -> i64 {
        if self.project != project || self.head.is_some_and(|previous| previous > head) {
            self.project = project.into();
            self.head = None;
            self.windows.clear();
        }
        if self.head != Some(head) {
            let start = self.head.map_or(i64::MIN, |previous| previous + 1);
            let rows: Vec<(i64, i64, i64, f64, f64)> = sqlx::query_as(
                "SELECT sequence_number / 4096 AS bucket, MIN(sequence_number), MAX(sequence_number),
                        MIN(julianday(received_at)), MAX(julianday(received_at))
                 FROM development_events
                 WHERE project_id = ? AND sequence_number BETWEEN ? AND ?
                   AND julianday(received_at) IS NOT NULL
                 GROUP BY bucket ORDER BY bucket",
            )
            .bind(project)
            .bind(start)
            .bind(head)
            .fetch_all(&mut *connection)
            .await
            .unwrap();
            for (bucket, first, last, earliest, latest) in rows {
                if let Some(previous) = self.windows.last_mut().filter(|row| row.bucket == bucket) {
                    previous.last = last;
                    previous.earliest = previous.earliest.min(earliest);
                    previous.latest = previous.latest.max(latest);
                } else {
                    self.windows.push(ReceiptWindow {
                        bucket,
                        first,
                        last,
                        earliest,
                        latest,
                    });
                }
            }
            self.head = Some(head);
        }
        let Some(window) = self
            .windows
            .iter()
            .rev()
            .find(|window| window.earliest < cutoff)
        else {
            return 0;
        };
        if window.latest < cutoff {
            return window.last;
        }
        sqlx::query_scalar(
            "SELECT COALESCE(MAX(sequence_number),0) FROM development_events
             WHERE project_id=? AND sequence_number BETWEEN ? AND ?
               AND julianday(received_at) < ?",
        )
        .bind(project)
        .bind(window.first)
        .bind(window.last)
        .bind(cutoff)
        .fetch_one(connection)
        .await
        .unwrap()
    }
}

async fn observe(store: &mut RoundStore, windows: &mut ReceiptWindows) -> i64 {
    let mut tx = store.connection.begin().await.unwrap();
    let (head, cutoff): (i64, f64) = sqlx::query_as(
        "SELECT COALESCE(MAX(sequence_number),0),julianday('now','-7 days') FROM development_events",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let floor = windows.floor(&mut tx, PROJECT, head, cutoff).await;
    tx.commit().await.unwrap();
    floor
}

pub(super) async fn compare_with_history_windows(
    store: &mut RoundStore,
    layout: &str,
    expected_floor: i64,
) {
    let mut windows = ReceiptWindows::default();
    let started = Instant::now();
    assert_eq!(observe(store, &mut windows).await, expected_floor);
    let build_ms = started.elapsed().as_secs_f64() * 1000.0;
    let mut warm = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let started = Instant::now();
        assert_eq!(observe(store, &mut windows).await, expected_floor);
        warm.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    let mut changed = Vec::with_capacity(SAMPLES);
    for n in 1..=SAMPLES {
        let receipt = now(store).await;
        event(store, PROJECT, n as i64, &receipt).await;
        let started = Instant::now();
        assert_eq!(observe(store, &mut windows).await, expected_floor);
        changed.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    println!(
        "VSS_RECEIPT_SUMMARIES {}",
        json!({
            "layout":layout, "window_count":windows.windows.len(), "build_ms":build_ms,
            "warm_read":summarize(warm), "one_new_event_read":summarize(changed),
        })
    );
}

async fn compare(
    store: &mut RoundStore,
    windows: &mut ReceiptWindows,
    project: &str,
    clock: &str,
) -> i64 {
    let mut tx = store.connection.begin().await.unwrap();
    let (head, at): (i64, f64) = sqlx::query_as(
        "SELECT COALESCE(MAX(sequence_number),0),julianday(?) FROM development_events",
    )
    .bind(clock)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let expected: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(sequence_number),0) FROM development_events
         WHERE project_id=? AND julianday(received_at) < ?",
    )
    .bind(project)
    .bind(at)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(windows.floor(&mut tx, project, head, at).await, expected);
    tx.commit().await.unwrap();
    expected
}

#[tokio::test]
async fn window_summaries_match_reference_when_receipts_arrive_late_and_the_clock_moves() {
    let mut store = fixture().await;
    seed(&mut store, 2).await;
    let mut windows = ReceiptWindows::default();
    let low = "2000-01-01T00:00:00.000Z";
    let equal = "2000-01-02T00:00:00.000Z";
    let high = "2100-01-01T00:00:00.000Z";
    assert_eq!(compare(&mut store, &mut windows, PROJECT, low).await, 0);
    event(&mut store, PROJECT, 1, equal).await;
    event(&mut store, "synthetic-b", 2, low).await;
    event(&mut store, PROJECT, 3, "unparseable-receipt-time").await;
    assert_eq!(compare(&mut store, &mut windows, PROJECT, equal).await, 0);
    assert_eq!(
        compare(&mut store, &mut windows, PROJECT, high).await,
        HISTORY + 1
    );
    assert_eq!(
        compare(&mut store, &mut windows, "synthetic-b", high).await,
        HISTORY + 2
    );
    assert_eq!(compare(&mut store, &mut windows, PROJECT, low).await, 0);
}

#[tokio::test]
async fn window_summary_uses_the_read_transaction_head_during_concurrent_append() {
    use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode};

    let root = tempfile::tempdir().unwrap();
    let options = SqliteConnectOptions::new()
        .filename(root.path().join("synthetic.sqlite"))
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal);
    let mut reader = fixture_on(SqliteConnection::connect_with(&options).await.unwrap()).await;
    let mut writer = RoundStore {
        connection: SqliteConnection::connect_with(&options).await.unwrap(),
    };
    let old = "2000-01-01T00:00:00.000Z";
    let current = now(&mut writer).await;
    event(&mut writer, PROJECT, 1, &current).await;

    let mut windows = ReceiptWindows::default();
    let mut tx = reader.connection.begin().await.unwrap();
    let (head, cutoff): (i64, f64) = sqlx::query_as(
        "SELECT MAX(sequence_number), julianday('now','-7 days') FROM development_events",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(head, 1);
    event(&mut writer, PROJECT, 2, old).await;
    assert_eq!(windows.floor(&mut tx, PROJECT, head, cutoff).await, 0);
    tx.commit().await.unwrap();
    assert_eq!(observe(&mut reader, &mut windows).await, 2);
}
