// Shared by the two synthetic Windows test binaries, never by the app.
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

pub const BODY: &str = "　独立旧稿。\r\n第二行 🪶\n\n结束。\t \n";
pub const LEGACY_SCHEMA: i64 = 4;

#[derive(Deserialize, Serialize)]
pub struct Source {
    pub project: String,
    pub work: String,
    pub document: String,
    pub chapter: String,
    pub version: String,
    pub database_sha: String,
    pub binding_sha: String,
    pub marker_sha: String,
    pub receipts: i64,
}

pub fn fixture_root() -> PathBuf {
    let token = std::env::var("VSS_UPGRADE_TEST_TOKEN").expect("run the upgrade service driver");
    assert!(crate::ids::valid_id(&token));
    let path = std::env::temp_dir().join(format!("vss-upgrade-services-{token}"));
    let guard = crate::folder::FolderGuard::open(&path).expect("isolated fixture directory");
    let path = guard.path().to_owned();
    assert_eq!(fs::read_to_string(path.join("challenge")).unwrap(), token);
    path
}

pub fn write_new(path: &Path, bytes: &[u8]) {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .unwrap();
    file.write_all(bytes).unwrap();
    file.sync_all().unwrap();
}

pub fn source(root: &Path) -> Source {
    let source: Source =
        serde_json::from_slice(&fs::read(root.join("source.json")).unwrap()).unwrap();
    for id in [
        &source.project,
        &source.work,
        &source.document,
        &source.chapter,
        &source.version,
    ] {
        assert!(crate::ids::valid_id(id));
    }
    source
}

pub fn digest(path: &Path) -> String {
    format!("{:x}", Sha256::digest(fs::read(path).unwrap()))
}

pub fn binding(root: &Path, project: &str) -> PathBuf {
    root.join("bindings")
        .join(format!("{project}.dev-project.json"))
}

pub fn database(root: &Path) -> PathBuf {
    root.join("data").join("project.sqlite3")
}

pub fn inspect(path: &Path, expected_schema: i64) -> (String, i64) {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let schema: i64 = db
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(schema, expected_schema);
    let verdict: String = db
        .pragma_query_value(None, "integrity_check", |r| r.get(0))
        .unwrap();
    assert_eq!(verdict, "ok");
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
    let body = db
        .query_row(
            "SELECT json_extract(content_json, '$.text') FROM content_blocks
         WHERE json_extract(content_json, '$.text') = ?1",
            [BODY],
            |r| r.get(0),
        )
        .unwrap();
    let receipts = db
        .query_row("SELECT count(*) FROM command_receipts", [], |r| r.get(0))
        .unwrap();
    (body, receipts)
}
