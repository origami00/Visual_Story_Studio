use rusqlite::{Connection, OpenFlags, backup::Backup};
use std::{path::Path, time::Duration};

fn online_backup(source: &Connection, target: &mut Connection) -> rusqlite::Result<()> {
    Backup::new(source, target)?.run_to_completion(8, Duration::from_millis(10), None)
}

fn assert_contents(db: &Connection) -> rusqlite::Result<()> {
    let title: String = db.query_row("SELECT title FROM scenes WHERE id = 1", [], |row| {
        row.get(0)
    })?;
    assert_eq!(title, "Synthetic scene");
    let mut statement = db.prepare("SELECT id, scene_id, label FROM shots ORDER BY id")?;
    let shots = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    assert_eq!(
        shots,
        [
            (10, 1, "setup".to_owned()),
            (20, 1, "committed in WAL".to_owned())
        ]
    );
    let integrity: String = db.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    assert_eq!(integrity, "ok");
    assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
    Ok(())
}

#[test]
fn backup_and_restore_committed_wal_frames() -> Result<(), Box<dyn std::error::Error>> {
    let directory = std::env::var("VSS_SQLITE_SPIKE_TEMP")?;
    let directory = Path::new(&directory);
    let source_path = directory.join("source.sqlite3");
    let backup_path = directory.join("backup.sqlite3");
    let restore_path = directory.join("restored.sqlite3");
    assert!(!source_path.exists() && !backup_path.exists() && !restore_path.exists());

    let source = Connection::open(&source_path)?;
    let version: String = source.query_row("SELECT sqlite_version()", [], |row| row.get(0))?;
    let json_result: i64 = source.query_row(
        r#"SELECT json_extract('{"scene":{"id":7}}', '$.scene.id')"#,
        [],
        |row| row.get(0),
    )?;
    assert_eq!(json_result, 7);
    eprintln!("SQLite version={version}, JSON extraction={json_result}");
    let mode: String = source.query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))?;
    assert_eq!(mode, "wal");
    source.execute_batch(
        "PRAGMA foreign_keys=ON;
         PRAGMA wal_autocheckpoint=0;
         CREATE TABLE scenes(id INTEGER PRIMARY KEY, title TEXT NOT NULL);
         CREATE TABLE shots(id INTEGER PRIMARY KEY, scene_id INTEGER NOT NULL REFERENCES scenes(id), label TEXT NOT NULL);
         INSERT INTO scenes VALUES(1, 'Synthetic scene');
         INSERT INTO shots VALUES(10, 1, 'setup');",
    )?;
    let checkpoint: i64 =
        source.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
    assert_eq!(checkpoint, 0);
    let wal_path = directory.join("source.sqlite3-wal");
    assert_eq!(wal_path.metadata()?.len(), 0);
    source.execute("INSERT INTO shots VALUES(20, 1, 'committed in WAL')", [])?;
    let wal_size = wal_path.metadata()?.len();
    assert!(wal_size > 32);
    let source_before = std::fs::read(&source_path)?;
    let wal_before = std::fs::read(&wal_path)?;

    let mut target = Connection::open(&backup_path)?;
    online_backup(&source, &mut target)?;
    drop(target);

    let snapshot = Connection::open_with_flags(&backup_path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    assert_contents(&snapshot)?;
    let mut restored = Connection::open(&restore_path)?;
    online_backup(&snapshot, &mut restored)?;
    drop(restored);
    drop(snapshot);
    let restored = Connection::open_with_flags(&restore_path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    assert_contents(&restored)?;
    assert_contents(&source)?;
    assert_eq!(std::fs::read(&source_path)?, source_before);
    assert_eq!(std::fs::read(&wal_path)?, wal_before);
    eprintln!("journal_mode={mode}, active WAL bytes={wal_size}");
    eprintln!(
        "Snapshot and restored rows match; integrity_check=ok; foreign_key_check returned no rows"
    );
    eprintln!("Source database and WAL bytes unchanged while connection remained open");
    Ok(())
}
