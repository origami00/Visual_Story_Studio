use std::sync::OnceLock;

use rusqlite::Connection;

use crate::{ErrorCode, MIGRATIONS, MigrationError, Result, WithCode};

#[derive(Debug, PartialEq, Eq)]
struct Object {
    kind: String,
    name: String,
    table: String,
    sql: Option<String>,
}

type Schema = Vec<Object>;
static REFERENCES: [OnceLock<std::result::Result<Schema, String>>; 4] =
    [const { OnceLock::new() }; 4];

#[cfg(windows)]
pub(crate) fn verify_fixed_intake(db: &Connection) -> Result<()> {
    if db
        .prepare("SELECT 1 FROM main.sqlite_schema WHERE name IN ('sqlite_stat1', 'sqlite_stat4')")
        .code(ErrorCode::MigrationSchemaMismatch)?
        .exists([])
        .code(ErrorCode::MigrationSchemaMismatch)?
    {
        return Err(MigrationError::new(
            ErrorCode::MigrationSchemaMismatch,
            "fixed 001 intake has extra planner statistics objects",
        ));
    }
    verify(db, 1)
}

pub(crate) fn verify(db: &Connection, version: i64) -> Result<()> {
    let reference = REFERENCES[version as usize - 1]
        .get_or_init(|| reference_schema(version).map_err(|error| error.to_string()))
        .as_ref()
        .code(ErrorCode::MigrationSchemaMismatch)?;
    let actual = schema(db).code(ErrorCode::MigrationSchemaMismatch)?;
    for (expected, found) in reference.iter().zip(&actual) {
        if expected != found {
            return Err(MigrationError::new(
                ErrorCode::MigrationSchemaMismatch,
                format!(
                    "schema {version}: expected {} {}, found {} {} with different definition or identity",
                    expected.kind, expected.name, found.kind, found.name
                ),
            ));
        }
    }
    if actual.len() != reference.len() {
        return Err(MigrationError::new(
            ErrorCode::MigrationSchemaMismatch,
            format!(
                "schema {version}: expected {} objects, found {}",
                reference.len(),
                actual.len()
            ),
        ));
    }
    if version == 4 {
        let not_null: bool = db
            .query_row(
                "SELECT [notnull] FROM pragma_table_info('documents') WHERE name='work_id'",
                [],
                |row| row.get(0),
            )
            .code(ErrorCode::MigrationSchemaMismatch)?;
        if !not_null {
            return Err(MigrationError::new(
                ErrorCode::MigrationSchemaMismatch,
                "schema 4 documents.work_id is nullable",
            ));
        }
    }
    Ok(())
}

fn reference_schema(version: i64) -> rusqlite::Result<Schema> {
    let db = Connection::open_in_memory()?;
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;")?;
    for migration in MIGRATIONS.iter().take(version as usize) {
        let tx = db.unchecked_transaction()?;
        if migration.version == 2 {
            tx.execute_batch(
                "CREATE TEMP TABLE vss_migration_context(
                singleton INTEGER PRIMARY KEY CHECK(singleton=1), environment_id TEXT NOT NULL);
                INSERT INTO temp.vss_migration_context VALUES(1, 'reference');",
            )?;
        }
        tx.execute_batch(migration.sql)?;
        tx.commit()?;
    }
    schema(&db)
}

fn schema(db: &Connection) -> rusqlite::Result<Schema> {
    // Compare parsed catalog definitions including automatic indexes. SQLite's
    // planner-statistics tables are engine-maintained and outside the profile.
    let mut statement = db.prepare(
        "SELECT type, name, tbl_name, sql FROM main.sqlite_schema
         WHERE name NOT IN ('sqlite_stat1', 'sqlite_stat4') ORDER BY type, name",
    )?;
    statement
        .query_map([], |row| {
            Ok(Object {
                kind: row.get(0)?,
                name: row.get(1)?,
                table: row.get(2)?,
                sql: row.get(3)?,
            })
        })?
        .collect()
}
