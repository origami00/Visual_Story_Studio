//! In-memory summaries of the append-only event receipts for one project.

use sqlx::SqliteConnection;

#[derive(Clone)]
pub(in crate::store) struct ReceiptWindow {
    project: String,
    head: Option<i64>,
    ranges: Vec<ReceiptRange>,
}

#[derive(Clone)]
struct ReceiptRange {
    bucket: i64,
    first_sequence: i64,
    last_sequence: i64,
    earliest_receipt: f64,
    latest_receipt: f64,
}

impl ReceiptWindow {
    pub(super) fn new(project: &str) -> Self {
        Self {
            project: project.into(),
            head: None,
            ranges: Vec::new(),
        }
    }

    pub(super) fn project(&self) -> &str {
        &self.project
    }

    /// Advance through committed sequences in the caller's read snapshot.
    /// Receipt times can arrive out of order and the clock can move in either direction.
    pub(super) async fn advance(
        &mut self,
        connection: &mut SqliteConnection,
        head: i64,
    ) -> Result<(), sqlx::Error> {
        if self.head == Some(head) {
            return Ok(());
        }
        if self.head.is_some_and(|previous| previous > head) {
            self.head = None;
            self.ranges.clear();
        }

        let start = self.head.map_or(i64::MIN, |previous| previous + 1);
        let ranges: Vec<(i64, i64, i64, f64, f64)> = sqlx::query_as(
            "SELECT sequence_number / 4096 AS bucket, MIN(sequence_number), MAX(sequence_number),
                    MIN(julianday(received_at)), MAX(julianday(received_at))
             FROM development_events
             WHERE project_id = ? AND sequence_number BETWEEN ? AND ?
               AND julianday(received_at) IS NOT NULL
             GROUP BY bucket ORDER BY bucket",
        )
        .bind(&self.project)
        .bind(start)
        .bind(head)
        .fetch_all(connection)
        .await?;

        for (bucket, first_sequence, last_sequence, earliest_receipt, latest_receipt) in ranges {
            if let Some(previous) = self.ranges.last_mut().filter(|last| last.bucket == bucket) {
                previous.last_sequence = last_sequence;
                previous.earliest_receipt = previous.earliest_receipt.min(earliest_receipt);
                previous.latest_receipt = previous.latest_receipt.max(latest_receipt);
            } else {
                self.ranges.push(ReceiptRange {
                    bucket,
                    first_sequence,
                    last_sequence,
                    earliest_receipt,
                    latest_receipt,
                });
            }
        }
        self.head = Some(head);
        Ok(())
    }

    pub(super) async fn floor(
        &mut self,
        connection: &mut SqliteConnection,
        head: i64,
        cutoff: f64,
    ) -> Result<i64, sqlx::Error> {
        self.advance(connection, head).await?;
        let Some(range) = self
            .ranges
            .iter()
            .rev()
            .find(|range| range.earliest_receipt < cutoff)
        else {
            return Ok(0);
        };
        if range.latest_receipt < cutoff {
            return Ok(range.last_sequence);
        }

        // Only the newest range containing an expired receipt can supply the floor.
        sqlx::query_scalar(
            "SELECT COALESCE(MAX(sequence_number),0) FROM development_events
             WHERE project_id = ? AND sequence_number BETWEEN ? AND ?
               AND julianday(received_at) < ?",
        )
        .bind(&self.project)
        .bind(range.first_sequence)
        .bind(range.last_sequence)
        .bind(cutoff)
        .fetch_one(connection)
        .await
    }
}
