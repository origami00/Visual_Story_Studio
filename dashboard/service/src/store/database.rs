//! Dashboard SQLite lifecycle. Paths come from a trusted launcher and must remain
//! under stable local directories controlled by the same environment. DDP-02 owns
//! directory ACLs, reparse-point checks, and process/maintenance lock enforcement.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqliteSynchronous};
use sqlx::{Connection, SqliteConnection};
use tempfile::{NamedTempFile, TempDir};
use thiserror::Error;

use super::is_uuid;

// "VSDB": Dashboard file type, independent of the desktop and project databases.
const APPLICATION_ID: i32 = 0x5653_4442;
const SCHEMA_VERSION: i64 = 1;
const ROUND_MIGRATION: &str = include_str!("../../migrations/0001_round.sql");
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Environment {
    Development,
    Staging,
    Production,
}

impl Environment {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::Staging => "staging",
            Self::Production => "production",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreIdentity {
    pub app_identity: String,
    pub environment: Environment,
    pub instance_id: String,
    pub data_generation: String,
}

#[derive(Debug, Error)]
pub enum DatabaseError {
    #[error(
        "database identity requires an app identity and canonical instance and generation UUIDs"
    )]
    InvalidIdentity,
    #[error("database path must name a file and be valid UTF-8")]
    InvalidPath,
    #[error("unrecognized dashboard database")]
    InvalidDatabase,
    #[error("database identity differs from the trusted context")]
    IdentityMismatch,
    #[error("unsupported dashboard schema version {0}")]
    UnsupportedVersion(i64),
    #[error("dashboard migration history or checksum differs")]
    ChecksumMismatch,
    #[error("destination database or sidecar already exists")]
    TargetExists,
    #[error("database requires offline recovery of unexpected sidecars")]
    UnexpectedSidecar,
    #[error("snapshot must be a standalone SQLite database")]
    NotStandalone,
    #[error("database failed integrity or foreign key checks")]
    IntegrityCheck,
    #[error("restoration requires a new data generation")]
    SameGeneration,
    #[error("SQLite did not enable WAL")]
    WalUnavailable,
    #[error("database filesystem operation failed: {0}")]
    Io(#[from] io::Error),
    #[error("dashboard SQLite operation failed: {0}")]
    Sql(#[from] sqlx::Error),
}

pub(crate) async fn create(
    path: &Path,
    identity: &StoreIdentity,
) -> Result<SqliteConnection, DatabaseError> {
    validate_identity(identity)?;
    let path = absolute_path(path)?;
    let (_stage, staged) = staged_file(&path)?;

    let mut connection = standalone_connection(staged.path()).await?;
    let migration = initialize(&mut connection, identity, ROUND_MIGRATION).await;
    let closed = connection.close().await;
    migration?;
    closed?;
    verify_snapshot(staged.path(), identity).await?;

    // Once published, a subsequent WAL-open error leaves a valid labeled database.
    // The launcher can retry with open rather than try to initialize over it.
    publish(staged, &path)?;
    open(&path, identity).await
}

pub(crate) async fn open(
    path: &Path,
    identity: &StoreIdentity,
) -> Result<SqliteConnection, DatabaseError> {
    validate_identity(identity)?;
    let path = absolute_path(path)?;
    preflight(&path, identity, false).await?;

    let mut connection = SqliteConnection::connect_with(&options(&path)).await?;
    let ready = enable_wal(&mut connection, identity).await;
    if let Err(error) = ready {
        connection.close().await?;
        return Err(error);
    }
    Ok(connection)
}

/// Open a live, read-only view after the writer has established the WAL store.
#[cfg(windows)]
pub(crate) async fn open_replay_reader(
    path: &Path,
    identity: &StoreIdentity,
) -> Result<SqliteConnection, DatabaseError> {
    validate_identity(identity)?;
    let path = absolute_path(path)?;
    preflight(&path, identity, false).await?;
    let mut connection = SqliteConnection::connect_with(&options(&path).read_only(true)).await?;
    if let Err(error) = verify_metadata(&mut connection, identity).await {
        connection.close().await?;
        return Err(error);
    }
    Ok(connection)
}

pub(crate) async fn backup(
    source: &Path,
    destination: &Path,
    identity: &StoreIdentity,
) -> Result<(), DatabaseError> {
    validate_identity(identity)?;
    let source = absolute_path(source)?;
    let destination = absolute_path(destination)?;
    require_vacant(&destination)?;
    preflight(&source, identity, false).await?;
    let (_stage, staged) = staged_file(&destination)?;

    let mut connection = SqliteConnection::connect_with(&options(&source).read_only(true)).await?;
    let snapshot = vacuum_snapshot(&mut connection, staged.path(), identity).await;
    let closed = connection.close().await;
    snapshot?;
    closed?;
    verify_snapshot(staged.path(), identity).await?;
    publish(staged, &destination)
}

/// Restore a standalone backup to a vacant offline path. The launcher supplies
/// a fresh generation and controls the later switch after validating projections.
pub(crate) async fn restore(
    backup: &Path,
    destination: &Path,
    identity: &StoreIdentity,
    new_data_generation: &str,
) -> Result<(), DatabaseError> {
    validate_identity(identity)?;
    if new_data_generation == identity.data_generation {
        return Err(DatabaseError::SameGeneration);
    }
    let mut restored_identity = identity.clone();
    restored_identity.data_generation = new_data_generation.to_owned();
    validate_identity(&restored_identity)?;

    let backup = absolute_path(backup)?;
    let destination = absolute_path(destination)?;
    require_vacant(&destination)?;
    preflight(&backup, identity, true).await?;
    let (_stage, mut staged) = staged_file(&destination)?;
    io::copy(&mut File::open(backup)?, staged.as_file_mut())?;
    verify_snapshot(staged.path(), identity).await?;

    let mut connection = standalone_connection(staged.path()).await?;
    // A single committed statement updates the generation in the rollback-mode copy.
    let updated =
        sqlx::query("UPDATE storage_identity SET data_generation = ? WHERE singleton = 1")
            .bind(new_data_generation)
            .execute(&mut connection)
            .await;
    let closed = connection.close().await;
    updated?;
    closed?;
    verify_snapshot(staged.path(), &restored_identity).await?;
    publish(staged, &destination)
}

fn validate_identity(identity: &StoreIdentity) -> Result<(), DatabaseError> {
    if identity.app_identity.trim().is_empty()
        || identity.app_identity.contains('\0')
        || !is_uuid(&identity.instance_id)
        || !is_uuid(&identity.data_generation)
    {
        return Err(DatabaseError::InvalidIdentity);
    }
    Ok(())
}

fn options(path: &Path) -> SqliteConnectOptions {
    SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(false)
        .foreign_keys(true)
        .busy_timeout(BUSY_TIMEOUT)
        .synchronous(SqliteSynchronous::Full)
        .pragma("trusted_schema", "OFF")
}

async fn standalone_connection(path: &Path) -> Result<SqliteConnection, DatabaseError> {
    Ok(
        SqliteConnection::connect_with(&options(path).journal_mode(SqliteJournalMode::Delete))
            .await?,
    )
}

fn migration_checksum(script: &str) -> [u8; 32] {
    // Git may check out the embedded migration with CRLF on Windows.
    Sha256::digest(script.replace("\r\n", "\n").as_bytes()).into()
}

async fn initialize(
    connection: &mut SqliteConnection,
    identity: &StoreIdentity,
    script: &'static str,
) -> Result<(), DatabaseError> {
    let mut transaction = connection.begin_with("BEGIN IMMEDIATE").await?;
    let result = apply_migration(&mut transaction, identity, script).await;
    if let Err(error) = result {
        transaction.rollback().await?;
        return Err(error.into());
    }
    transaction.commit().await?;
    Ok(())
}

async fn apply_migration(
    connection: &mut SqliteConnection,
    identity: &StoreIdentity,
    script: &'static str,
) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(script).execute(&mut *connection).await?;
    sqlx::query(
        "INSERT INTO storage_identity (singleton, app_identity, environment, instance_id, data_generation)
         VALUES (1, ?, ?, ?, ?)",
    )
    .bind(&identity.app_identity)
    .bind(identity.environment.as_str())
    .bind(&identity.instance_id)
    .bind(&identity.data_generation)
    .execute(&mut *connection)
    .await?;
    sqlx::query("INSERT INTO schema_migrations (version, checksum) VALUES (?, ?)")
        .bind(SCHEMA_VERSION)
        .bind(migration_checksum(script).as_slice())
        .execute(&mut *connection)
        .await?;
    sqlx::raw_sql("PRAGMA application_id = 0x56534442; PRAGMA user_version = 1;")
        .execute(connection)
        .await?;
    Ok(())
}

async fn enable_wal(
    connection: &mut SqliteConnection,
    identity: &StoreIdentity,
) -> Result<(), DatabaseError> {
    verify_metadata(connection, identity).await?;
    let mode: String = sqlx::query_scalar("PRAGMA journal_mode = WAL")
        .fetch_one(&mut *connection)
        .await?;
    if mode != "wal" {
        return Err(DatabaseError::WalUnavailable);
    }
    Ok(())
}

fn verify_header(path: &Path, standalone: bool) -> Result<(), DatabaseError> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(DatabaseError::InvalidDatabase);
    }
    let mut header = [0; 100];
    File::open(path)?.read_exact(&mut header).map_err(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            DatabaseError::InvalidDatabase
        } else {
            DatabaseError::Io(error)
        }
    })?;
    let application_id = i32::from_be_bytes([header[68], header[69], header[70], header[71]]);
    if &header[..16] != b"SQLite format 3\0" || application_id != APPLICATION_ID {
        return Err(DatabaseError::InvalidDatabase);
    }
    let version = i32::from_be_bytes([header[60], header[61], header[62], header[63]]);
    require_version(i64::from(version))?;

    let rollback_mode = match [header[18], header[19]] {
        [1, 1] => true,
        [2, 2] => false,
        _ => return Err(DatabaseError::InvalidDatabase),
    };
    if standalone && !rollback_mode {
        return Err(DatabaseError::NotStandalone);
    }
    require_sidecars(path, rollback_mode, standalone)
}

fn require_sidecars(
    path: &Path,
    rollback_mode: bool,
    standalone: bool,
) -> Result<(), DatabaseError> {
    for suffix in ["-journal", "-wal", "-shm"] {
        if let Some(metadata) = metadata_if_present(&sidecar(path, suffix))? {
            if standalone {
                return Err(DatabaseError::NotStandalone);
            }
            if rollback_mode || suffix == "-journal" || !metadata.is_file() {
                return Err(DatabaseError::UnexpectedSidecar);
            }
        }
    }
    Ok(())
}

async fn preflight(
    path: &Path,
    identity: &StoreIdentity,
    standalone: bool,
) -> Result<(), DatabaseError> {
    verify_header(path, standalone)?;
    let mut connection = immutable_connection(path).await?;
    let result = verify_metadata(&mut connection, identity).await;
    let closed = connection.close().await;
    result?;
    closed?;
    Ok(())
}

async fn immutable_connection(path: &Path) -> Result<SqliteConnection, DatabaseError> {
    // A normal read-only SQLite connection can create or write WAL sidecars. Inspect
    // only the main database with locking and WAL recovery disabled. Initialization
    // and offline recovery publish committed rollback-mode images. The live writer
    // must leave identity, schema and migration history untouched while in WAL mode.
    Ok(SqliteConnection::connect_with(&options(path).read_only(true).immutable(true)).await?)
}

async fn verify_metadata(
    connection: &mut SqliteConnection,
    identity: &StoreIdentity,
) -> Result<(), DatabaseError> {
    let application_id: i32 = sqlx::query_scalar("PRAGMA main.application_id")
        .fetch_one(&mut *connection)
        .await?;
    if application_id != APPLICATION_ID {
        return Err(DatabaseError::InvalidDatabase);
    }
    let version = sqlx::query_scalar("PRAGMA main.user_version")
        .fetch_one(&mut *connection)
        .await?;
    require_version(version)?;

    let bindings: Vec<(i64, String, String, String, String)> = sqlx::query_as(
        "SELECT singleton, app_identity, environment, instance_id, data_generation
         FROM main.storage_identity LIMIT 2",
    )
    .fetch_all(&mut *connection)
    .await?;
    match bindings.as_slice() {
        [(1, app, environment, instance, generation)]
            if app == &identity.app_identity
                && environment == identity.environment.as_str()
                && instance == &identity.instance_id
                && generation == &identity.data_generation => {}
        _ => return Err(DatabaseError::IdentityMismatch),
    }

    let migrations: Vec<(i64, Vec<u8>)> =
        sqlx::query_as("SELECT version, checksum FROM main.schema_migrations LIMIT 2")
            .fetch_all(connection)
            .await?;
    match migrations.as_slice() {
        [(SCHEMA_VERSION, checksum)]
            if checksum.as_slice() == migration_checksum(ROUND_MIGRATION) =>
        {
            Ok(())
        }
        _ => Err(DatabaseError::ChecksumMismatch),
    }
}

fn require_version(version: i64) -> Result<(), DatabaseError> {
    if version != SCHEMA_VERSION {
        return Err(DatabaseError::UnsupportedVersion(version));
    }
    Ok(())
}

async fn vacuum_snapshot(
    connection: &mut SqliteConnection,
    destination: &Path,
    identity: &StoreIdentity,
) -> Result<(), DatabaseError> {
    verify_metadata(connection, identity).await?;
    sqlx::query("VACUUM main INTO ?")
        .bind(destination.to_str().ok_or(DatabaseError::InvalidPath)?)
        .execute(connection)
        .await?;
    Ok(())
}

async fn verify_snapshot(path: &Path, identity: &StoreIdentity) -> Result<(), DatabaseError> {
    verify_header(path, true)?;
    let mut connection = immutable_connection(path).await?;
    let checks = verify_snapshot_contents(&mut connection, identity).await;
    let closed = connection.close().await;
    checks?;
    closed?;
    Ok(())
}

async fn verify_snapshot_contents(
    connection: &mut SqliteConnection,
    identity: &StoreIdentity,
) -> Result<(), DatabaseError> {
    verify_metadata(connection, identity).await?;
    let integrity: String = sqlx::query_scalar("PRAGMA main.integrity_check(1)")
        .fetch_one(&mut *connection)
        .await?;
    if integrity != "ok"
        || sqlx::query("PRAGMA main.foreign_key_check")
            .fetch_optional(connection)
            .await?
            .is_some()
    {
        return Err(DatabaseError::IntegrityCheck);
    }
    Ok(())
}

fn absolute_path(path: &Path) -> Result<PathBuf, DatabaseError> {
    if path.file_name().is_none() {
        return Err(DatabaseError::InvalidPath);
    }
    let path = std::path::absolute(path)?;
    if path.to_str().is_none() {
        return Err(DatabaseError::InvalidPath);
    }
    Ok(path)
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name: OsString = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn metadata_if_present(path: &Path) -> Result<Option<fs::Metadata>, io::Error> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn require_vacant(path: &Path) -> Result<(), DatabaseError> {
    if metadata_if_present(path)?.is_some() {
        return Err(DatabaseError::TargetExists);
    }
    for suffix in ["-journal", "-wal", "-shm"] {
        if metadata_if_present(&sidecar(path, suffix))?.is_some() {
            return Err(DatabaseError::TargetExists);
        }
    }
    Ok(())
}

fn staged_file(destination: &Path) -> Result<(TempDir, NamedTempFile), DatabaseError> {
    require_vacant(destination)?;
    let parent = destination.parent().ok_or(DatabaseError::InvalidPath)?;
    let stage = tempfile::Builder::new()
        .prefix(".dashboard-")
        .tempdir_in(parent)?;
    let file = NamedTempFile::new_in(stage.path())?;
    Ok((stage, file))
}

fn publish(staged: NamedTempFile, destination: &Path) -> Result<(), DatabaseError> {
    require_vacant(destination)?;
    staged.as_file().sync_all()?;
    staged.persist_noclobber(destination).map_err(|error| {
        if error.error.kind() == io::ErrorKind::AlreadyExists {
            DatabaseError::TargetExists
        } else {
            DatabaseError::Io(error.error)
        }
    })?;
    #[cfg(unix)]
    File::open(destination.parent().ok_or(DatabaseError::InvalidPath)?)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn identity(environment: Environment) -> StoreIdentity {
        StoreIdentity {
            app_identity: format!("vss.dashboard.{}", environment.as_str()),
            environment,
            instance_id: "00000000-0000-4000-8000-000000000001".to_owned(),
            data_generation: "00000000-0000-4000-8000-000000000002".to_owned(),
        }
    }

    fn files(root: &Path) -> BTreeMap<OsString, Vec<u8>> {
        fs::read_dir(root)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                (entry.file_name(), fs::read(entry.path()).unwrap())
            })
            .collect()
    }

    async fn sample_count(connection: &mut SqliteConnection) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM fixture_events")
            .fetch_one(connection)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn opens_trusted_db_and_rejects_foreign_identity_without_touching_live_wal() {
        let root = tempfile::tempdir().unwrap();
        for environment in [
            Environment::Development,
            Environment::Staging,
            Environment::Production,
        ] {
            let directory = root.path().join(environment.as_str());
            fs::create_dir(&directory).unwrap();
            let path = directory.join("驾驶舱 #数据库.sqlite");
            let owner = identity(environment);
            let mut writer = create(&path, &owner).await.unwrap();
            sqlx::raw_sql(
                "CREATE TABLE fixture_events(id INTEGER PRIMARY KEY);
                 INSERT INTO fixture_events VALUES (1);",
            )
            .execute(&mut writer)
            .await
            .unwrap();
            let foreign_keys: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
                .fetch_one(&mut writer)
                .await
                .unwrap();
            assert_eq!(foreign_keys, 1);
            let sqlite_version: String = sqlx::query_scalar("SELECT sqlite_version()")
                .fetch_one(&mut writer)
                .await
                .unwrap();
            assert_eq!(sqlite_version, "3.54.1");
            let before = files(&directory);
            assert!(fs::metadata(sidecar(&path, "-wal")).unwrap().len() > 32);
            assert!(sidecar(&path, "-shm").exists());

            let mut wrong_app = owner.clone();
            wrong_app.app_identity.push_str(".wrong");
            let mut wrong_environment = owner.clone();
            wrong_environment.environment = if environment == Environment::Development {
                Environment::Staging
            } else {
                Environment::Development
            };
            let mut wrong_instance = owner.clone();
            wrong_instance.instance_id = "00000000-0000-4000-8000-000000000099".to_owned();
            let mut old_generation = owner.clone();
            old_generation.data_generation = "00000000-0000-4000-8000-000000000098".to_owned();
            for wrong in [wrong_app, wrong_environment, wrong_instance, old_generation] {
                assert!(matches!(
                    open(&path, &wrong).await,
                    Err(DatabaseError::IdentityMismatch)
                ));
                assert_eq!(files(&directory), before);
            }

            let mut malformed = owner.clone();
            malformed.instance_id.push_str("-invalid");
            assert!(matches!(
                open(&path, &malformed).await,
                Err(DatabaseError::InvalidIdentity)
            ));
            assert_eq!(files(&directory), before);

            let mut reader = open(&path, &owner).await.unwrap();
            assert_eq!(sample_count(&mut reader).await, 1);
            reader.close().await.unwrap();
            writer.close().await.unwrap();
        }
    }

    #[tokio::test]
    async fn rejects_empty_unlabeled_and_unexpected_journal_without_side_effects() {
        let root = tempfile::tempdir().unwrap();
        let empty = root.path().join("empty.sqlite");
        fs::write(&empty, []).unwrap();
        let unlabeled = root.path().join("unlabeled.sqlite");
        File::create(&unlabeled).unwrap();
        let mut connection = standalone_connection(&unlabeled).await.unwrap();
        sqlx::query("CREATE TABLE fixture_legacy(id INTEGER PRIMARY KEY)")
            .execute(&mut connection)
            .await
            .unwrap();
        connection.close().await.unwrap();
        let owner = identity(Environment::Development);
        let path = root.path().join("unexpected.sqlite");
        let connection = create(&path, &owner).await.unwrap();
        connection.close().await.unwrap();
        fs::write(sidecar(&path, "-journal"), b"original journal bytes").unwrap();
        let before = files(root.path());

        for path in [empty, unlabeled] {
            assert!(matches!(
                open(&path, &owner).await,
                Err(DatabaseError::InvalidDatabase)
            ));
            assert!(matches!(
                create(&path, &owner).await,
                Err(DatabaseError::TargetExists)
            ));
        }
        assert!(matches!(
            open(&path, &owner).await,
            Err(DatabaseError::UnexpectedSidecar)
        ));
        assert_eq!(files(root.path()), before);
    }

    #[tokio::test]
    async fn rejects_unknown_versions_and_checksum_changes_before_writing() {
        let root = tempfile::tempdir().unwrap();
        let owner = identity(Environment::Development);
        let path = root.path().join("versions.sqlite");
        let connection = create(&path, &owner).await.unwrap();
        connection.close().await.unwrap();
        for (version, pragma) in [
            (0, "PRAGMA user_version = 0"),
            (2, "PRAGMA user_version = 2"),
        ] {
            let mut connection = standalone_connection(&path).await.unwrap();
            sqlx::query(pragma).execute(&mut connection).await.unwrap();
            connection.close().await.unwrap();
            let before = files(root.path());
            assert!(matches!(
                open(&path, &owner).await,
                Err(DatabaseError::UnsupportedVersion(observed)) if observed == version
            ));
            assert_eq!(files(root.path()), before);
        }

        let mut connection = standalone_connection(&path).await.unwrap();
        sqlx::raw_sql(
            "PRAGMA user_version = 1;
             UPDATE schema_migrations SET checksum = zeroblob(32);",
        )
        .execute(&mut connection)
        .await
        .unwrap();
        connection.close().await.unwrap();
        let before = files(root.path());
        assert!(matches!(
            open(&path, &owner).await,
            Err(DatabaseError::ChecksumMismatch)
        ));
        assert_eq!(files(root.path()), before);
    }

    #[tokio::test]
    async fn failed_migration_rolls_back_schema_identity_and_version() {
        let stage = NamedTempFile::new().unwrap();
        let mut connection = standalone_connection(stage.path()).await.unwrap();
        let owner = identity(Environment::Development);
        // A competing migration record makes the final INSERT fail after DDL
        // and the first identity write have succeeded in the same transaction.
        let failing = concat!(
            include_str!("../../migrations/0001_round.sql"),
            "\nINSERT INTO schema_migrations(version, checksum) VALUES (1, zeroblob(32));"
        );
        let error = initialize(&mut connection, &owner, failing)
            .await
            .unwrap_err();
        assert!(
            matches!(error, DatabaseError::Sql(error) if error.as_database_error().is_some_and(
                |error| error.is_unique_violation()
            ))
        );
        let tables: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
        )
        .fetch_one(&mut connection)
        .await
        .unwrap();
        assert_eq!(tables, 0);
        for mark in ["PRAGMA application_id", "PRAGMA user_version"] {
            assert_eq!(
                sqlx::query_scalar::<_, i64>(mark)
                    .fetch_one(&mut connection)
                    .await
                    .unwrap(),
                0
            );
        }
        initialize(&mut connection, &owner, ROUND_MIGRATION)
            .await
            .unwrap();
        connection.close().await.unwrap();
        verify_snapshot(stage.path(), &owner).await.unwrap();
    }

    #[tokio::test]
    async fn concurrent_first_creation_has_one_published_winner() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("first.sqlite");
        let first = identity(Environment::Development);
        let mut second = first.clone();
        second.instance_id = "00000000-0000-4000-8000-000000000003".to_owned();
        let (left, right) = tokio::join!(create(&path, &first), create(&path, &second));
        let (connection, winner, loser) = match (left, right) {
            (Ok(connection), Err(DatabaseError::TargetExists)) => (connection, first, second),
            (Err(DatabaseError::TargetExists), Ok(connection)) => (connection, second, first),
            other => panic!("unexpected creation results: {other:?}"),
        };
        connection.close().await.unwrap();
        assert_eq!(files(root.path()).len(), 1);
        assert!(matches!(
            open(&path, &loser).await,
            Err(DatabaseError::IdentityMismatch)
        ));
        open(&path, &winner).await.unwrap().close().await.unwrap();
    }

    #[tokio::test]
    async fn backup_captures_committed_wal_and_restore_preserves_originals() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("original.sqlite");
        let snapshot = root.path().join("backup #副本.sqlite");
        let destination = root.path().join("restore.sqlite");
        let owner = identity(Environment::Development);
        let mut original = create(&source, &owner).await.unwrap();
        sqlx::raw_sql(
            "PRAGMA wal_autocheckpoint = 0;
             CREATE TABLE fixture_events(id INTEGER PRIMARY KEY);
             INSERT INTO fixture_events VALUES (1);",
        )
        .execute(&mut original)
        .await
        .unwrap();
        let mut pending = original.begin().await.unwrap();
        sqlx::query("INSERT INTO fixture_events VALUES (2)")
            .execute(&mut *pending)
            .await
            .unwrap();
        backup(&source, &snapshot, &owner).await.unwrap();
        pending.commit().await.unwrap();
        assert_eq!(sample_count(&mut original).await, 2);
        original.close().await.unwrap();

        let new_generation = "00000000-0000-4000-8000-000000000004";
        let original_bytes = fs::read(&source).unwrap();
        let snapshot_bytes = fs::read(&snapshot).unwrap();
        assert!(matches!(
            backup(&source, &snapshot, &owner).await,
            Err(DatabaseError::TargetExists)
        ));
        assert!(matches!(
            restore(&snapshot, &destination, &owner, &owner.data_generation).await,
            Err(DatabaseError::SameGeneration)
        ));
        assert!(matches!(
            restore(&source, &destination, &owner, new_generation).await,
            Err(DatabaseError::NotStandalone)
        ));
        let sidecar_collision = sidecar(&destination, "-wal");
        fs::write(&sidecar_collision, b"preexisting sidecar").unwrap();
        let before = files(root.path());
        assert!(matches!(
            restore(&snapshot, &destination, &owner, new_generation).await,
            Err(DatabaseError::TargetExists)
        ));
        assert_eq!(files(root.path()), before);
        fs::remove_file(&sidecar_collision).unwrap();
        restore(&snapshot, &destination, &owner, new_generation)
            .await
            .unwrap();
        assert_eq!(fs::read(&source).unwrap(), original_bytes);
        assert_eq!(fs::read(&snapshot).unwrap(), snapshot_bytes);
        assert!(matches!(
            open(&destination, &owner).await,
            Err(DatabaseError::IdentityMismatch)
        ));
        let mut recovered_owner = owner;
        recovered_owner.data_generation = new_generation.to_owned();
        verify_snapshot(&destination, &recovered_owner)
            .await
            .unwrap();
        let mut recovered = open(&destination, &recovered_owner).await.unwrap();
        assert_eq!(sample_count(&mut recovered).await, 1);
        recovered.close().await.unwrap();
    }

    #[tokio::test]
    async fn invalid_snapshot_never_publishes_or_changes_input() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source.sqlite");
        let snapshot = root.path().join("bad-backup.sqlite");
        let destination = root.path().join("restore.sqlite");
        let owner = identity(Environment::Staging);
        let connection = create(&source, &owner).await.unwrap();
        connection.close().await.unwrap();
        backup(&source, &snapshot, &owner).await.unwrap();
        let mut connection = standalone_connection(&snapshot).await.unwrap();
        sqlx::raw_sql(
            "PRAGMA foreign_keys = OFF;
             CREATE TABLE fixture_parent(id INTEGER PRIMARY KEY);
             CREATE TABLE fixture_child(parent_id INTEGER REFERENCES fixture_parent(id));
             INSERT INTO fixture_child VALUES (99);",
        )
        .execute(&mut connection)
        .await
        .unwrap();
        connection.close().await.unwrap();
        let before = files(root.path());
        assert!(matches!(
            restore(
                &snapshot,
                &destination,
                &owner,
                "00000000-0000-4000-8000-000000000098"
            )
            .await,
            Err(DatabaseError::IntegrityCheck)
        ));
        assert_eq!(files(root.path()), before);
    }

    #[test]
    fn migration_checksum_uses_canonical_lf() {
        assert_eq!(
            migration_checksum("a\r\nb\r\n"),
            migration_checksum("a\nb\n")
        );
        assert_ne!(migration_checksum("a\nb"), migration_checksum("a\nc"));
    }
}
