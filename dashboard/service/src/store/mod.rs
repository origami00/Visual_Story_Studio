//! SQLite persistence for the development dashboard ROUND path.
//!
//! Consumers supply a trusted local database directory and authenticated source binding.

mod canonical;
mod database;
mod events;
#[cfg(windows)]
mod observation;
mod projection;
mod registry;
mod replay;

use sqlx::SqliteConnection;

pub use database::{DatabaseError, Environment, StoreIdentity};
pub use events::{
    AgentExecution, EventInput, EventKind, EventReceipt, EventScope, EventWriteError,
};
pub use projection::{ProjectionError, SnapshotSeal, TaskState};
pub use registry::*;
pub(crate) use replay::{
    REPLAY_LIMIT, ReplayBatch, ReplayBounds, ReplayRow, RoundSnapshot, SnapshotSession,
    SnapshotTask,
};

/// Owns one SQLite connection. Application callers serialize a single owner's operations.
pub struct RoundStore {
    connection: SqliteConnection,
}

pub(crate) fn is_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte),
        })
}

impl RoundStore {
    /// Publishes an initialized database under a new name in the trusted directory.
    pub async fn create(
        path: &std::path::Path,
        identity: &StoreIdentity,
    ) -> Result<Self, DatabaseError> {
        Ok(Self {
            connection: database::create(path, identity).await?,
        })
    }

    /// Opens a previously initialized database after verifying its identity.
    pub async fn open(
        path: &std::path::Path,
        identity: &StoreIdentity,
    ) -> Result<Self, DatabaseError> {
        Ok(Self {
            connection: database::open(path, identity).await?,
        })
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
