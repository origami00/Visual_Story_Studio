use std::io::{self, ErrorKind};
use std::path::Path;

use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior};

use crate::{Environment, IsolationError, files};

const SCHEMA_VERSION: i32 = 1;

fn mismatch(path: &Path) -> IsolationError {
    IsolationError::BindingMismatch(path.to_path_buf())
}

fn connect(path: &Path, access: OpenFlags) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(path, access | OpenFlags::SQLITE_OPEN_NOFOLLOW)
}

fn require_binding(
    connection: &Connection,
    path: &Path,
    environment: Environment,
) -> Result<(), IsolationError> {
    let app_id: i32 = connection.pragma_query_value(None, "application_id", |row| row.get(0))?;
    let version: i32 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version != SCHEMA_VERSION || app_id != environment.profile().sqlite_application_id {
        return Err(mismatch(path));
    }
    let binding: Option<(String, String)> = connection
        .query_row(
            "SELECT environment, application_id FROM fnd009_binding WHERE singleton = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    match binding {
        Some((id, application_id))
            if id == environment.name()
                && application_id == environment.profile().application_id =>
        {
            Ok(())
        }
        _ => Err(mismatch(path)),
    }
}

fn validate_sidecars(path: &Path) -> Result<(), IsolationError> {
    for suffix in ["-journal", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        // SQLite owns these files. Check for redirection before the connection opens.
        drop(files::open_regular(Path::new(&name), false)?);
    }
    Ok(())
}

pub(crate) fn read(
    path: &Path,
    environment: Environment,
) -> Result<Option<Vec<u8>>, IsolationError> {
    let Some(_file) = files::open_regular(path, false)? else {
        return Ok(None);
    };
    validate_sidecars(path)?;
    let mut connection = connect(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let snapshot = connection.transaction()?;
    require_binding(&snapshot, path, environment)?;
    let result = snapshot
        .query_row(
            "SELECT value FROM fnd009_sample WHERE singleton = 1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    snapshot.commit()?;
    Ok(result)
}

pub(crate) fn write(
    path: &Path,
    environment: Environment,
    bytes: &[u8],
) -> Result<(), IsolationError> {
    let Some(_file) = files::open_regular(path, false)? else {
        match create(path, environment, bytes) {
            Ok(()) => return Ok(()),
            // A concurrent first writer published a database. Reopen through the normal checks.
            Err(IsolationError::Io(error)) if error.kind() == ErrorKind::AlreadyExists => {
                return write_existing(path, environment, bytes);
            }
            Err(error) => return Err(error),
        }
    };
    write_existing(path, environment, bytes)
}

fn write_existing(
    path: &Path,
    environment: Environment,
    bytes: &[u8],
) -> Result<(), IsolationError> {
    let _file = files::open_regular(path, false)?.ok_or(io::Error::from(ErrorKind::NotFound))?;
    validate_sidecars(path)?;
    // Validate existing ownership through a read-only connection before allowing SQLite
    // to start a write transaction. Check again within the write transaction.
    let inspection = connect(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    require_binding(&inspection, path, environment)?;
    drop(inspection);

    let mut connection = connect(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let update = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    require_binding(&update, path, environment)?;
    write_sample(&update, bytes)?;
    update.commit()?;
    Ok(())
}

fn create(path: &Path, environment: Environment, bytes: &[u8]) -> Result<(), IsolationError> {
    let (stage, file) = files::Stage::new(path)?;
    drop(file);
    let mut connection = connect(stage.path(), OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let setup = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    setup.execute_batch(
        "CREATE TABLE fnd009_binding (
            singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
            environment TEXT NOT NULL,
            application_id TEXT NOT NULL
        ) STRICT;
        CREATE TABLE fnd009_sample (
            singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
            value BLOB NOT NULL
        ) STRICT;",
    )?;
    let profile = environment.profile();
    setup.pragma_update(None, "application_id", profile.sqlite_application_id)?;
    setup.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    setup.execute(
        "INSERT INTO fnd009_binding VALUES (1, ?1, ?2)",
        (environment.name(), profile.application_id),
    )?;
    write_sample(&setup, bytes)?;
    setup.commit()?;
    drop(connection);
    // Publish only a committed database, and preserve an existing database if another
    // first writer created one. SQLite uses its default rollback journal for this fixture.
    stage.publish(path, false)?;
    Ok(())
}

fn write_sample(connection: &Connection, bytes: &[u8]) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO fnd009_sample VALUES (1, ?1)
         ON CONFLICT(singleton) DO UPDATE SET value = excluded.value",
        [bytes],
    )?;
    Ok(())
}
