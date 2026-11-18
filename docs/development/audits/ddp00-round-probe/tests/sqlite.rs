use std::path::Path;
use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode};
use sqlx::{Connection, SqliteConnection};
use tempfile::TempDir;

fn fixture(case: &str) -> TempDir {
    tempfile::Builder::new()
        .prefix(&format!("sqlx-proof-{case}-"))
        .tempdir()
        .unwrap()
}

async fn connect(path: &Path) -> SqliteConnection {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal)
        .pragma("wal_autocheckpoint", "0")
        .busy_timeout(Duration::from_millis(120));
    SqliteConnection::connect_with(&options).await.unwrap()
}

async fn scalar<T>(db: &mut SqliteConnection, statement: &'static str) -> T
where
    T: for<'r> sqlx::Decode<'r, sqlx::Sqlite> + sqlx::Type<sqlx::Sqlite> + Send + Unpin,
{
    sqlx::query_scalar(statement).fetch_one(db).await.unwrap()
}

async fn assert_sound(db: &mut SqliteConnection) {
    assert_eq!(scalar::<String>(db, "PRAGMA integrity_check").await, "ok");
    assert!(
        sqlx::query("PRAGMA foreign_key_check")
            .fetch_all(db)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn connects_with_wal_json_and_foreign_keys() {
    let directory = fixture("settings");
    let path = directory.path().join("probe.sqlite");
    let mut first = connect(&path).await;
    let mut second = connect(&path).await;
    let version = scalar::<String>(&mut first, "SELECT sqlite_version()").await;
    assert_eq!(
        version, "3.54.1",
        "probe must use the audited bundled SQLite"
    );
    let options: Vec<String> = sqlx::query_scalar("PRAGMA compile_options")
        .fetch_all(&mut first)
        .await
        .unwrap();
    println!("sqlite_version={version}");
    println!("compile_options={}", options.join(","));
    sqlx::raw_sql("CREATE TABLE parent(id INTEGER PRIMARY KEY) STRICT; CREATE TABLE child(id INTEGER REFERENCES parent(id)) STRICT;")
        .execute(&mut first).await.unwrap();
    for db in [&mut first, &mut second] {
        assert_eq!(scalar::<String>(db, "PRAGMA journal_mode").await, "wal");
        assert_eq!(scalar::<i64>(db, "PRAGMA foreign_keys").await, 1);
        let error = sqlx::query("INSERT INTO child VALUES (123)")
            .execute(&mut *db)
            .await
            .unwrap_err();
        assert!(
            error
                .as_database_error()
                .unwrap()
                .is_foreign_key_violation()
        );
    }
    let value: i64 = sqlx::query_scalar("SELECT json_extract(?, '$.sequence')")
        .bind(r#"{"sequence":7}"#)
        .fetch_one(&mut first)
        .await
        .unwrap();
    assert_eq!(value, 7);
    assert_sound(&mut first).await;
    first.close().await.unwrap();
    second.close().await.unwrap();
}

#[tokio::test]
async fn wal_snapshot_includes_only_committed_rows() {
    let directory = fixture("snapshot");
    let source = directory.path().join("source.sqlite");
    let backup = directory.path().join("backup.sqlite");
    let mut writer = connect(&source).await;
    let mut reader = connect(&source).await;
    sqlx::raw_sql(
        "CREATE TABLE events(sequence INTEGER PRIMARY KEY) STRICT; INSERT INTO events VALUES (1);",
    )
    .execute(&mut writer)
    .await
    .unwrap();
    assert!(
        std::fs::metadata(directory.path().join("source.sqlite-wal"))
            .unwrap()
            .len()
            > 32
    );

    let mut pending = writer.begin().await.unwrap();
    sqlx::query("INSERT INTO events VALUES (2)")
        .execute(&mut *pending)
        .await
        .unwrap();
    let dest = backup.to_str().unwrap();
    sqlx::query("VACUUM main INTO ?")
        .bind(dest)
        .execute(&mut reader)
        .await
        .unwrap();
    pending.commit().await.unwrap();

    let options = SqliteConnectOptions::new()
        .filename(&backup)
        .read_only(true);
    let mut restored = SqliteConnection::connect_with(&options).await.unwrap();
    assert_eq!(
        scalar::<i64>(&mut restored, "SELECT sum(sequence) FROM events").await,
        1
    );
    assert_eq!(
        scalar::<i64>(&mut reader, "SELECT sum(sequence) FROM events").await,
        3
    );
    assert_sound(&mut restored).await;
    restored.close().await.unwrap();

    let backup_bytes = std::fs::read(&backup).unwrap();
    assert!(
        sqlx::query("VACUUM main INTO ?")
            .bind(dest)
            .execute(&mut reader)
            .await
            .is_err()
    );
    assert_eq!(std::fs::read(&backup).unwrap(), backup_bytes);

    let mut restored = SqliteConnection::connect_with(&options).await.unwrap();
    assert_eq!(
        scalar::<i64>(&mut restored, "SELECT count(*) FROM events").await,
        1
    );
    assert_eq!(
        scalar::<i64>(&mut restored, "SELECT sum(sequence) FROM events").await,
        1
    );
    assert_sound(&mut restored).await;
    restored.close().await.unwrap();
    reader.close().await.unwrap();
    writer.close().await.unwrap();
}

#[tokio::test]
async fn failed_migration_rolls_back_ddl_and_version() {
    let directory = fixture("rollback");
    let path = directory.path().join("probe.sqlite");
    let mut writer = connect(&path).await;
    let mut other = connect(&path).await;
    sqlx::raw_sql("CREATE TABLE versions(version INTEGER PRIMARY KEY) STRICT; INSERT INTO versions VALUES(1);")
        .execute(&mut writer).await.unwrap();
    let mut migration = writer.begin().await.unwrap();
    sqlx::raw_sql("CREATE TABLE new_projection(id INTEGER PRIMARY KEY) STRICT; INSERT INTO versions VALUES(2);")
        .execute(&mut *migration).await.unwrap();
    let busy = sqlx::query("INSERT INTO versions VALUES(99)")
        .execute(&mut other)
        .await
        .unwrap_err();
    assert_eq!(
        busy.as_database_error().unwrap().code().as_deref(),
        Some("5")
    );
    let error = sqlx::query("INSERT INTO versions VALUES(2)")
        .execute(&mut *migration)
        .await
        .unwrap_err();
    assert!(error.as_database_error().unwrap().is_unique_violation());
    migration.rollback().await.unwrap();
    writer.close().await.unwrap();
    other.close().await.unwrap();
    let mut reopened = connect(&path).await;
    assert_eq!(
        scalar::<i64>(&mut reopened, "SELECT sum(version) FROM versions").await,
        1
    );
    assert_eq!(
        scalar::<i64>(
            &mut reopened,
            "SELECT count(*) FROM sqlite_schema WHERE name='new_projection'"
        )
        .await,
        0
    );
    assert_sound(&mut reopened).await;
    reopened.close().await.unwrap();
}
