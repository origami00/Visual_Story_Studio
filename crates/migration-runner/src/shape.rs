use std::sync::{Mutex, OnceLock};

use rusqlite::Connection;

use crate::{ErrorCode, MigrationError, Result, WithCode, lineage};

#[derive(Debug, PartialEq, Eq)]
struct Object {
    kind: String,
    name: String,
    table: String,
    sql: Option<String>,
}

type Schema = Vec<Object>;
#[cfg(feature = "desktop-development-d09")]
const REFERENCE_COUNT: usize = crate::DESKTOP_MAXIMUM_SCHEMA as usize;
#[cfg(not(feature = "desktop-development-d09"))]
const REFERENCE_COUNT: usize = lineage::D09_SCHEMA as usize;
static REFERENCES: [OnceLock<std::result::Result<Schema, String>>; REFERENCE_COUNT] =
    [const { OnceLock::new() }; REFERENCE_COUNT];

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
    let reference = usize::try_from(version)
        .ok()
        .and_then(|v| v.checked_sub(1))
        .and_then(|index| REFERENCES.get(index))
        .ok_or_else(|| {
            MigrationError::new(ErrorCode::MigrationGap, "no reference for this schema")
        })?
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
    if version >= 4 {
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

// No user database, connection, identity or verification result is cached.
// Build only the missing immutable catalogs. A concurrent upgrade may reuse
// those catalog definitions but never the outcome of a project check.
pub(crate) fn prepare_references(from: i64, through: i64) -> Result<()> {
    static BUILD: Mutex<()> = Mutex::new(());
    if from < 1 || from >= through || through > REFERENCE_COUNT as i64 {
        return Err(MigrationError::new(
            ErrorCode::MigrationGap,
            "unexpected reference range",
        ));
    }
    let entries = &REFERENCES[from as usize..through as usize];
    if entries.iter().all(|entry| entry.get().is_some()) {
        return Ok(());
    }
    let _single_builder = BUILD.lock().map_err(|_| {
        MigrationError::new(
            ErrorCode::MigrationSchemaMismatch,
            "reference catalog builder was interrupted",
        )
    })?;
    let Some(last) = entries.iter().rposition(|entry| entry.get().is_none()) else {
        return Ok(());
    };
    replay_reference(from + last as i64 + 1, |db, version| {
        if version > from {
            let entry = &REFERENCES[version as usize - 1];
            if entry.get().is_none() {
                let value = schema(db)?;
                // Another independent read may have initialized this entry.
                let _ = entry.set(Ok(value));
            }
        }
        Ok(())
    })
    .code(ErrorCode::MigrationSchemaMismatch)?;
    Ok(())
}

fn reference_schema(version: i64) -> rusqlite::Result<Schema> {
    let db = replay_reference(version, |_, _| Ok(()))?;
    schema(&db)
}

fn replay_reference(
    version: i64,
    mut after_commit: impl FnMut(&Connection, i64) -> rusqlite::Result<()>,
) -> rusqlite::Result<Connection> {
    let db = Connection::open_in_memory()?;
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;")?;
    for migration in lineage::scripts().take(version as usize) {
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
        after_commit(&db, migration.version)?;
    }
    Ok(db)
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

#[cfg(all(test, feature = "desktop-development-story"))]
mod tests {
    use super::*;

    #[test]
    fn references_never_cache_a_project_verdict_or_accept_an_extra_or_changed_index() {
        let last = REFERENCE_COUNT as i64;
        prepare_references(4, last).unwrap();
        let db = replay_reference(last, |_, _| Ok(())).unwrap();
        verify(&db, last).unwrap();
        db.execute_batch("CREATE INDEX vss_extra ON documents(work_id);")
            .unwrap();
        assert!(verify(&db, last).is_err());
        db.execute_batch("DROP INDEX vss_extra;").unwrap();
        verify(&db, last).unwrap();
        db.execute_batch(
            "DROP INDEX idx_board_items_story_node;
             CREATE INDEX idx_board_items_story_node ON board_items(id);",
        )
        .unwrap();
        assert!(verify(&db, last).is_err());
        assert!(prepare_references(0, last).is_err());
        assert!(prepare_references(4, last + 1).is_err());
    }

    #[test]
    fn pending_references_match_separate_replays_at_each_version() {
        let last = REFERENCE_COUNT as i64;
        std::thread::scope(|scope| {
            let other = scope.spawn(|| prepare_references(5, last - 1));
            prepare_references(4, last).unwrap();
            other.join().unwrap().unwrap();
        });
        for version in 5..=last {
            let reference = REFERENCES[version as usize - 1]
                .get()
                .unwrap()
                .as_ref()
                .unwrap();
            assert_eq!(
                reference,
                &reference_schema(version).unwrap(),
                "schema {version}"
            );
        }
    }

    // Run alone in a clean process to compare exactly the same 005..MAX
    // reference catalogs. Do not turn shared-runner wall time into an invariant.
    #[test]
    #[ignore = "isolated reference replay measurement"]
    fn measure_cold_pending_references() {
        let last = REFERENCE_COUNT as i64;
        let start = std::time::Instant::now();
        let original: Vec<_> = (5..=last).map(|v| reference_schema(v).unwrap()).collect();
        let elapsed = start.elapsed();
        assert!(REFERENCES.iter().all(|entry| entry.get().is_none()));
        let start = std::time::Instant::now();
        prepare_references(4, last).unwrap();
        let together = start.elapsed();
        for (index, expected) in original.iter().enumerate() {
            assert_eq!(
                expected,
                REFERENCES[index + 4].get().unwrap().as_ref().unwrap()
            );
        }
        eprintln!(
            "matched {} reference catalogs; SQL scripts {} -> {last}; cold elapsed {elapsed:?} -> {together:?}",
            original.len(),
            (5..=last).sum::<i64>()
        );
    }
}
