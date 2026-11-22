//! SQLite persistence for the development dashboard ROUND path.
//!
//! Consumers supply a trusted local database directory and authenticated source binding.

mod canonical;
#[cfg(windows)]
pub(crate) use canonical::parse_payload;
mod database;
mod events;
#[cfg(windows)]
pub(crate) use events::{QueuedEvent, QueuedWriteError};
#[cfg(windows)]
mod observation;
mod projection;
mod registry;
mod replay;
use replay::ReceiptWindow;

use sqlx::SqliteConnection;

pub use database::{DatabaseError, Environment, StoreIdentity};
pub use events::{
    AgentExecution, EventInput, EventKind, EventReceipt, EventScope, EventWriteError,
};
pub use projection::{ProjectionError, SnapshotSeal, TaskState};
pub use registry::*;
pub(crate) use replay::{REPLAY_LIMIT, ReplayBatch, ReplayRow};

/// Owns one SQLite connection. Application callers serialize a single owner's operations.
pub struct RoundStore {
    pub(crate) connection: SqliteConnection,
    receipt_window: Option<ReceiptWindow>,
}

pub(crate) fn is_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte),
        })
}

impl RoundStore {
    pub(crate) fn from_connection(connection: SqliteConnection) -> Self {
        Self {
            connection,
            receipt_window: None,
        }
    }

    /// Publishes an initialized database under a new name in the trusted directory.
    pub async fn create(
        path: &std::path::Path,
        identity: &StoreIdentity,
    ) -> Result<Self, DatabaseError> {
        Ok(Self::from_connection(
            database::create(path, identity).await?,
        ))
    }

    /// Opens a previously initialized database after verifying its identity.
    pub async fn open(
        path: &std::path::Path,
        identity: &StoreIdentity,
    ) -> Result<Self, DatabaseError> {
        Ok(Self::from_connection(database::open(path, identity).await?))
    }

    #[cfg(windows)]
    async fn open_replay_reader(
        path: &std::path::Path,
        identity: &StoreIdentity,
    ) -> Result<Self, DatabaseError> {
        Ok(Self::from_connection(
            database::open_replay_reader(path, identity).await?,
        ))
    }

    /// Open both read paths on the same bound database. The second connection
    /// can start from the initial receipt summary without rescanning history.
    #[cfg(windows)]
    pub(crate) async fn open_replay_readers(
        path: &std::path::Path,
        identity: &StoreIdentity,
        project: &str,
    ) -> Result<(Self, Option<Self>), DatabaseError> {
        let mut snapshot = Self::open_replay_reader(path, identity).await?;
        snapshot.prepare_receipt_window(project).await;
        let stream = Self::open_replay_reader(path, identity)
            .await
            .ok()
            .map(|mut reader| {
                reader.receipt_window.clone_from(&snapshot.receipt_window);
                reader
            });
        Ok((snapshot, stream))
    }

    pub async fn backup(
        source: &std::path::Path,
        destination: &std::path::Path,
        identity: &StoreIdentity,
    ) -> Result<(), DatabaseError> {
        database::backup(source, destination, identity).await
    }

    /// Publishes a standalone restored copy under a new name and data generation.
    pub async fn restore(
        backup: &std::path::Path,
        destination: &std::path::Path,
        identity: &StoreIdentity,
        new_data_generation: &str,
    ) -> Result<(), DatabaseError> {
        database::restore(backup, destination, identity, new_data_generation).await
    }

    pub async fn close(self) -> Result<(), sqlx::Error> {
        sqlx::Connection::close(self.connection).await
    }
}
