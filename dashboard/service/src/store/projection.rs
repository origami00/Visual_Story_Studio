use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sqlx::{Connection, SqliteConnection};

use super::RoundStore;
use super::canonical::sha256;

const PROJECTION_VERSION: i64 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskState {
    pub task_uuid: String,
    pub status: String,
    pub row_version: i64,
    pub last_event_sequence: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnapshotSeal {
    pub watermark: i64,
    pub changed_tasks: usize,
    pub hash: [u8; 32],
}

#[derive(Debug, thiserror::Error)]
pub enum ProjectionError {
    #[error("project is unknown")]
    UnknownProject,
    #[error("task projection checkpoint failed verification")]
    InvalidCheckpoint,
    #[error("a committed task event does not match the reconstructed task state")]
    InvalidHistory,
    #[error("projection encoding failed")]
    Encoding(#[from] serde_json::Error),
    #[error("SQLite projection operation failed")]
    Sql(#[from] sqlx::Error),
}

/// A checkpoint records the changed rows. Registered task definitions supply
/// initial rows, including tasks registered after an earlier checkpoint.
#[derive(Serialize, Deserialize)]
struct Checkpoint {
    project_id: String,
    projection_version: i64,
    watermark: i64,
    changed: Vec<TaskState>,
}

type ProjectionRow = (String, String, i64, Option<i64>);
type TransitionRow = (i64, String, i64, i64);

impl From<ProjectionRow> for TaskState {
    fn from((task_uuid, status, row_version, last_event_sequence): ProjectionRow) -> Self {
        Self {
            task_uuid,
            status,
            row_version,
            last_event_sequence,
        }
    }
}

impl Checkpoint {
    fn seal(&self, payload: &[u8]) -> SnapshotSeal {
        SnapshotSeal {
            watermark: self.watermark,
            changed_tasks: self.changed.len(),
            hash: sha256(payload),
        }
    }
}

impl RoundStore {
    pub async fn task_state(
        &mut self,
        project_id: &str,
        task_uuid: &str,
    ) -> Result<Option<TaskState>, ProjectionError> {
        let row: Option<ProjectionRow> = sqlx::query_as(
            "SELECT task_uuid, status, row_version, last_event_sequence
             FROM task_projection WHERE project_id = ? AND task_uuid = ?",
        )
        .bind(project_id)
        .bind(task_uuid)
        .fetch_optional(&mut self.connection)
        .await?;
        Ok(row.map(TaskState::from))
    }

    /// Saves a checkpoint at an actual committed project event watermark.
    pub async fn save_checkpoint(
        &mut self,
        project_id: &str,
    ) -> Result<SnapshotSeal, ProjectionError> {
        let mut tx = self.connection.begin_with("BEGIN IMMEDIATE").await?;
        ensure_project(&mut tx, project_id).await?;
        let checkpoint = current_checkpoint(&mut tx, project_id).await?;
        let payload = serde_json::to_vec(&checkpoint)?;
        let seal = checkpoint.seal(&payload);
        sqlx::query(
            "INSERT INTO state_snapshots(project_id,watermark,projection_version,payload,payload_hash)
             VALUES(?, ?, ?, ?, ?)
             ON CONFLICT(project_id,watermark,projection_version) DO NOTHING",
        )
        .bind(project_id)
        .bind(seal.watermark)
        .bind(PROJECTION_VERSION)
        .bind(&payload)
        .bind(seal.hash.as_slice())
        .execute(&mut *tx)
        .await?;
        let stored: (Vec<u8>, Vec<u8>) = sqlx::query_as(
            "SELECT payload,payload_hash FROM state_snapshots
             WHERE project_id = ? AND watermark = ? AND projection_version = ?",
        )
        .bind(project_id)
        .bind(seal.watermark)
        .bind(PROJECTION_VERSION)
        .fetch_one(&mut *tx)
        .await?;
        if stored.0 != payload || stored.1.as_slice() != seal.hash {
            return Err(ProjectionError::InvalidCheckpoint);
        }
        tx.commit().await?;
        Ok(seal)
    }

    /// Rebuilds the project's task projection in one transaction and verifies the
    /// reconstructed rows against a deterministic seal before release.
    pub async fn rebuild_task_projection(
        &mut self,
        project_id: &str,
    ) -> Result<SnapshotSeal, ProjectionError> {
        let mut tx = self.connection.begin_with("BEGIN IMMEDIATE").await?;
        ensure_project(&mut tx, project_id).await?;
        let mut expected = registered_tasks(&mut tx, project_id).await?;
        let end = event_watermark(&mut tx, project_id).await?;
        let start = load_checkpoint(&mut tx, project_id, end, &mut expected).await?;

        apply_events_after(&mut tx, project_id, start, &mut expected).await?;

        sqlx::query("DELETE FROM task_projection WHERE project_id = ?")
            .bind(project_id)
            .execute(&mut *tx)
            .await?;
        for task in expected.values() {
            sqlx::query(
                "INSERT INTO task_projection(project_id,task_uuid,status,row_version,last_event_sequence)
                 VALUES(?, ?, ?, ?, ?)",
            )
            .bind(project_id)
            .bind(&task.task_uuid)
            .bind(&task.status)
            .bind(task.row_version)
            .bind(task.last_event_sequence)
            .execute(&mut *tx)
            .await?;
        }
        let observed = projection_rows(&mut tx, project_id).await?;
        if !observed.iter().eq(expected.values()) {
            return Err(ProjectionError::InvalidHistory);
        }
        let checkpoint = Checkpoint {
            project_id: project_id.to_owned(),
            projection_version: PROJECTION_VERSION,
            watermark: end,
            changed: observed
                .into_iter()
                .filter(|task| task.row_version > 0)
                .collect(),
        };
        let seal = checkpoint.seal(&serde_json::to_vec(&checkpoint)?);
        tx.commit().await?;
        Ok(seal)
    }
}

async fn ensure_project(
    db: &mut SqliteConnection,
    project_id: &str,
) -> Result<(), ProjectionError> {
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM projects WHERE project_id = ?)")
            .bind(project_id)
            .fetch_one(db)
            .await?;
    if !exists {
        return Err(ProjectionError::UnknownProject);
    }
    Ok(())
}

async fn event_watermark(db: &mut SqliteConnection, project_id: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE(MAX(sequence_number), 0) FROM development_events WHERE project_id = ?",
    )
    .bind(project_id)
    .fetch_one(db)
    .await
}

async fn projection_rows(
    db: &mut SqliteConnection,
    project_id: &str,
) -> Result<Vec<TaskState>, sqlx::Error> {
    let rows: Vec<ProjectionRow> = sqlx::query_as(
        "SELECT task_uuid, status, row_version, last_event_sequence
         FROM task_projection WHERE project_id = ? ORDER BY task_uuid",
    )
    .bind(project_id)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(TaskState::from).collect())
}

async fn registered_tasks(
    db: &mut SqliteConnection,
    project_id: &str,
) -> Result<BTreeMap<String, TaskState>, sqlx::Error> {
    let initial: Vec<(String, String)> = sqlx::query_as(
        "SELECT task_uuid,initial_status FROM development_tasks WHERE project_id = ?",
    )
    .bind(project_id)
    .fetch_all(db)
    .await?;
    Ok(initial
        .into_iter()
        .map(|(task_uuid, status)| {
            (
                task_uuid.clone(),
                TaskState {
                    task_uuid,
                    status,
                    row_version: 0,
                    last_event_sequence: None,
                },
            )
        })
        .collect())
}

async fn apply_events_after(
    db: &mut SqliteConnection,
    project_id: &str,
    start: i64,
    expected: &mut BTreeMap<String, TaskState>,
) -> Result<(), ProjectionError> {
    let transitions: Vec<TransitionRow> = sqlx::query_as(
        "SELECT sequence_number,task_uuid,expected_version,result_task_version
             FROM development_events
             WHERE project_id = ? AND event_type = 'task.started' AND sequence_number > ?
             ORDER BY sequence_number",
    )
    .bind(project_id)
    .bind(start)
    .fetch_all(db)
    .await?;
    for (sequence, task_uuid, expected_version, actual_version) in transitions {
        let task = expected
            .get_mut(&task_uuid)
            .ok_or(ProjectionError::InvalidHistory)?;
        apply_transition(task, sequence, expected_version, actual_version)?;
    }
    Ok(())
}

async fn current_checkpoint(
    db: &mut SqliteConnection,
    project_id: &str,
) -> Result<Checkpoint, ProjectionError> {
    let watermark = event_watermark(db, project_id).await?;
    let mut expected = registered_tasks(db, project_id).await?;
    apply_events_after(db, project_id, 0, &mut expected).await?;
    if !projection_rows(db, project_id)
        .await?
        .iter()
        .eq(expected.values())
    {
        return Err(ProjectionError::InvalidCheckpoint);
    }
    Ok(Checkpoint {
        project_id: project_id.to_owned(),
        projection_version: PROJECTION_VERSION,
        watermark,
        changed: expected
            .into_values()
            .filter(|task| task.row_version > 0)
            .collect(),
    })
}

async fn load_checkpoint(
    db: &mut SqliteConnection,
    project_id: &str,
    end: i64,
    tasks: &mut BTreeMap<String, TaskState>,
) -> Result<i64, ProjectionError> {
    let checkpoint: Option<(i64, Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT watermark,payload,payload_hash FROM state_snapshots
         WHERE project_id = ? AND projection_version = ? ORDER BY watermark DESC LIMIT 1",
    )
    .bind(project_id)
    .bind(PROJECTION_VERSION)
    .fetch_optional(&mut *db)
    .await?;
    let Some((watermark, payload, checksum)) = checkpoint else {
        return Ok(0);
    };
    if !(0..=end).contains(&watermark) || checksum.as_slice() != sha256(&payload) {
        return Err(ProjectionError::InvalidCheckpoint);
    }
    let checkpoint: Checkpoint =
        serde_json::from_slice(&payload).map_err(|_| ProjectionError::InvalidCheckpoint)?;
    if checkpoint.project_id != project_id
        || checkpoint.projection_version != PROJECTION_VERSION
        || checkpoint.watermark != watermark
        || !checkpoint
            .changed
            .windows(2)
            .all(|rows| rows[0].task_uuid < rows[1].task_uuid)
    {
        return Err(ProjectionError::InvalidCheckpoint);
    }

    // Each saved delta must correspond to a durable transition at or before
    // the checkpoint. A hash alone only confirms the integrity of its bytes.
    let through_watermark: Vec<TransitionRow> = sqlx::query_as(
        "SELECT sequence_number, task_uuid, expected_version, result_task_version
         FROM development_events
         WHERE project_id = ? AND event_type = 'task.started' AND sequence_number <= ?
         ORDER BY task_uuid",
    )
    .bind(project_id)
    .bind(watermark)
    .fetch_all(db)
    .await?;
    if through_watermark.len() != checkpoint.changed.len() {
        return Err(ProjectionError::InvalidCheckpoint);
    }
    for ((sequence, task_uuid, previous, next), saved) in
        through_watermark.into_iter().zip(checkpoint.changed)
    {
        let task = tasks
            .get_mut(&task_uuid)
            .ok_or(ProjectionError::InvalidCheckpoint)?;
        apply_transition(task, sequence, previous, next)?;
        if *task != saved {
            return Err(ProjectionError::InvalidCheckpoint);
        }
    }
    Ok(watermark)
}

fn apply_transition(
    task: &mut TaskState,
    sequence: i64,
    expected_version: i64,
    version: i64,
) -> Result<(), ProjectionError> {
    if task.status != "ready"
        || task.row_version != expected_version
        || expected_version.checked_add(1) != Some(version)
    {
        return Err(ProjectionError::InvalidHistory);
    }
    task.status = "in_progress".to_owned();
    task.row_version = version;
    task.last_event_sequence = Some(sequence);
    Ok(())
}
