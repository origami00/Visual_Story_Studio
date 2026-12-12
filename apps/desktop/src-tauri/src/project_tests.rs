//! Exercise real Windows project handles, migrations and command receipts in isolation.
#![cfg(windows)]

use crate::{binding::Binding, folder::FolderGuard, ids, manuscripts::Work, project::Project};
use rusqlite::{Connection, OpenFlags};
use std::{fs, path::PathBuf};
use tempfile::TempDir;

struct Fixture {
    _temp: TempDir,
    profile: PathBuf,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("bindings");
        let root = temp.path().join("试写 甲");
        fs::create_dir(&profile).unwrap();
        fs::create_dir(&root).unwrap();
        Self {
            _temp: temp,
            profile,
            root,
        }
    }

    fn create(&self) -> Result<Project, String> {
        Project::create(&self.profile, FolderGuard::open(&self.root)?, "合成项目")
    }

    fn open(&self) -> Result<Project, String> {
        Project::open(&self.profile, FolderGuard::open(&self.root)?, None)
    }

    fn database(&self, flags: OpenFlags) -> Connection {
        Connection::open_with_flags(self.root.join("data/project.sqlite3"), flags).unwrap()
    }
}

fn command() -> String {
    ids::new_id().unwrap()
}

fn check_work(project: &Project, original: &Work, revision: i64, text: &str) {
    let view = project.view().unwrap();
    assert_eq!(view.summary.id, project.id());
    assert_eq!(view.works.len(), 1);
    let work = &view.works[0];
    assert_eq!(work.id, original.id);
    assert_eq!(work.document_id, original.document_id);
    assert_eq!(work.title, original.title);
    assert_eq!(work.revision, revision);
    assert!(
        work.chapters[0].text == text,
        "the reopened text must match exactly"
    );
}

fn check_disk_text(db: &Connection, work: &Work, revision: i64, text: &str) {
    // Inspect the UTF-8 bytes independently of the application's JSON decoder.
    let bytes: Vec<u8> = db
        .query_row(
            "SELECT CAST(json_extract(b.content_json,'$.text') AS BLOB)
         FROM documents d JOIN document_items i ON i.document_id=d.id
         JOIN content_blocks b ON b.id=i.standalone_content_block_id
         WHERE d.id=?1 AND d.work_id=?2 AND d.revision=?3 AND b.revision=?3
           AND i.item_type='standalone_content' AND i.section_id IS NULL",
            rusqlite::params![work.document_id, work.id, revision],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(bytes.len(), text.len());
    assert!(bytes == text.as_bytes(), "stored UTF-8 bytes differ");
}

fn check_disk(db: &Connection, work: &Work, revision: i64, text: &str) {
    check_disk_text(db, work, revision, text);

    // One creation plus one operation for each revision increment in this fixture.
    let valid: bool = db.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM story_nodes)
            AND NOT EXISTS(SELECT 1 FROM document_node_links)
            AND (SELECT count(*) FROM command_receipts)=?1
            AND (SELECT count(*) FROM edit_operations)=?1
            AND (SELECT count(*) FROM edit_sessions)=?1
            AND (SELECT count(*) FROM command_receipts r
                 JOIN edit_operations o ON o.id=r.operation_id AND o.command_id=r.command_id
                 JOIN edit_sessions s ON s.id=o.session_id AND s.id=r.session_id
                 WHERE s.status='closed' AND s.document_id=?2 AND r.environment_id='development')=?1",
        rusqlite::params![revision, work.document_id],
        |row| row.get(0),
    ).unwrap();
    assert!(valid, "unexpected story structure or command history");
}

#[test]
fn standalone_text_replays_once_and_continues_across_folder_and_recent_opens() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let id = project.id().to_owned();
    let view = project.view().unwrap();
    assert_eq!(view.summary.title, "合成项目");
    assert!(view.works.is_empty());

    let create_id = command();
    let work = project.create_work("第一部", &create_id).unwrap();
    assert_eq!(work.title, "第一部");
    assert_eq!(work.revision, 1);
    assert!(work.chapters[0].text.is_empty());
    let doc = &work.document_id;
    let body = format!("　开头 \r\n{}\n\n尾声\t  ", " 光🎬影\t\n".repeat(5500));
    assert!(body.len() > 64 * 1024);
    let save_id = command();
    assert_eq!(project.save_text(doc, 1, &body, &save_id).unwrap(), 2);
    assert_eq!(project.save_text(doc, 1, &body, &save_id).unwrap(), 2);
    assert_eq!(
        project.save_text(doc, 1, "改稿", &save_id).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    assert_eq!(
        project.save_text(doc, 2, &body, &save_id).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    assert_eq!(
        project.save_text(doc, 1, "过期", &command()).unwrap_err(),
        "REVISION_CONFLICT"
    );
    drop(project);
    check_disk(
        &f.database(OpenFlags::SQLITE_OPEN_READ_ONLY),
        &work,
        2,
        &body,
    );

    let mut reopened = f.open().unwrap();
    assert_eq!(reopened.id(), id);
    reopened.authorize(&f.profile).unwrap();
    check_work(&reopened, &work, 2, &body);
    let retry = reopened.create_work("第一部", &create_id).unwrap();
    assert_eq!(retry.id, work.id);
    assert_eq!(retry.document_id, *doc);
    assert_eq!(retry.revision, 2);
    assert!(retry.chapters[0].text == body);
    let continued = format!("{body}\n续写🌙\r\n ");
    assert_eq!(
        reopened.save_text(doc, 2, &continued, &command()).unwrap(),
        3
    );
    drop(reopened);

    let recent = Binding::read(&f.profile, &id).unwrap();
    let mut again = Project::open(
        &f.profile,
        FolderGuard::open(&recent.path).unwrap(),
        Some(&id),
    )
    .unwrap();
    assert_eq!(again.id(), id);
    check_work(&again, &work, 3, &continued);
    // Even a delayed replay of the first save must not roll back the second one.
    assert_eq!(again.save_text(doc, 1, &body, &save_id).unwrap(), 2);
    check_work(&again, &work, 3, &continued);
    drop(again);
    check_disk(
        &f.database(OpenFlags::SQLITE_OPEN_READ_ONLY),
        &work,
        3,
        &continued,
    );
}

#[test]
fn active_project_excludes_a_second_writer_and_cannot_be_recreated() {
    let f = Fixture::new();
    let mut active = f.create().unwrap();
    let busy = f.open().err().expect("second writer must be refused");
    assert!(busy.contains("占用"), "{busy}");
    let work = active.create_work("独占", &command()).unwrap();
    drop(active);
    assert!(f.create().is_err());
    assert!(
        Project::open(
            &f.profile,
            FolderGuard::open(&f.root).unwrap(),
            Some(&command())
        )
        .is_err()
    );
    check_work(&f.open().unwrap(), &work, 1, "");
}

#[test]
fn opening_an_empty_folder_or_creating_over_existing_data_never_writes() {
    let f = Fixture::new();
    assert!(f.open().is_err());
    assert_eq!(fs::read_dir(&f.root).unwrap().count(), 0);
    for data in [b"".as_slice(), b"\0\xffexisting data"] {
        let f = Fixture::new();
        let path = f.root.join("data/project.sqlite3");
        fs::create_dir(f.root.join("data")).unwrap();
        fs::write(&path, data).unwrap();
        assert!(f.create().is_err());
        assert!(f.open().is_err());
        assert_eq!(fs::read(&path).unwrap(), data);
        assert_eq!(fs::read_dir(&f.root).unwrap().count(), 1);
        assert_eq!(fs::read_dir(f.root.join("data")).unwrap().count(), 1);
        assert!(Binding::list(&f.profile).unwrap().is_empty());
    }
}

#[test]
fn abort_after_body_update_rolls_back_text_revision_and_receipt() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("回滚", &command()).unwrap();
    let doc = &work.document_id;
    let original = " \t保留\r\n原文🌙　";
    assert_eq!(project.save_text(doc, 1, original, &command()).unwrap(), 2);

    // This connection can see committed data only. Abort after the document and
    // receipt have been written, just before the transaction can finish.
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
    db.execute_batch(
        "CREATE TRIGGER test_abort_save AFTER INSERT ON edit_operations
         WHEN NEW.operation_type='document.save'
         BEGIN SELECT RAISE(ABORT, 'synthetic save failure'); END;",
    )
    .unwrap();
    let failed = command();
    let result = project.save_text(doc, 2, "新稿", &failed);
    assert_eq!(result.unwrap_err(), "MIGRATION_SQL_FAILED");
    check_work(&project, &work, 2, original);
    check_disk(&db, &work, 2, original);
    db.execute_batch("DROP TRIGGER test_abort_save").unwrap();
    drop(db);
    drop(project);

    let mut reopened = f.open().unwrap();
    check_work(&reopened, &work, 2, original);
    assert_eq!(reopened.save_text(doc, 2, "新稿", &failed).unwrap(), 3);
    drop(reopened);
    check_disk(
        &f.database(OpenFlags::SQLITE_OPEN_READ_ONLY),
        &work,
        3,
        "新稿",
    );
}

#[test]
fn checking_an_abandoned_deletion_never_applies_it_after_an_exclusive_lock() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("撤销", &command()).unwrap();
    let doc = &work.document_id;
    let previous = "已保存的原稿";
    project.save_text(doc, 1, previous, &command()).unwrap();
    let attempt = command();
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
    db.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert_eq!(
        project.save_text(doc, 2, "", &attempt).unwrap_err(),
        "PROJECT_BUSY"
    );
    assert_eq!(
        project
            .check_save(doc, None, 2, "", &attempt, previous)
            .unwrap_err(),
        "PROJECT_BUSY"
    );
    db.execute_batch("ROLLBACK").unwrap();
    assert!(
        !project
            .check_save(doc, None, 2, "", &attempt, previous)
            .unwrap()
    );
    assert_eq!(
        project
            .check_save(doc, None, 2, "", &attempt, "别的原稿")
            .unwrap_err(),
        "REVISION_CONFLICT"
    );
    check_disk(&db, &work, 2, previous);

    // If the earlier reply was lost after a real commit, observe it without
    // changing the receipt or treating later edits as the same revision.
    let saved = command();
    project.save_text(doc, 2, "新稿", &saved).unwrap();
    assert!(
        project
            .check_save(doc, None, 2, "新稿", &saved, previous)
            .unwrap()
    );
    assert_eq!(
        project
            .check_save(doc, None, 2, "异稿", &saved, previous)
            .unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    check_disk(&db, &work, 3, "新稿");
    project.save_text(doc, 3, "更新的稿件", &command()).unwrap();
    assert_eq!(
        project
            .check_save(doc, None, 2, "新稿", &saved, previous)
            .unwrap_err(),
        "REVISION_CONFLICT"
    );
    check_disk(&db, &work, 4, "更新的稿件");
}

#[test]
fn unreadable_body_never_becomes_an_empty_draft_or_a_new_revision() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("故障样本", &command()).unwrap();
    let doc = &work.document_id;
    assert_eq!(project.save_text(doc, 1, "原稿", &command()).unwrap(), 2);

    // Valid JSON can still be unreadable to the plain-text editor. Keep the
    // revisions current so a stale-version check alone cannot pass this test.
    let damaged = r#"{"text":null}"#;
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
    assert_eq!(
        db.execute(
            "UPDATE content_blocks SET content_json=?1 WHERE owner_document_id=?2",
            rusqlite::params![damaged, doc],
        )
        .unwrap(),
        1
    );
    drop(db);
    assert!(project.view().is_err());
    assert!(project.save_text(doc, 2, "", &command()).is_err());
    drop(project);

    // As in Store::install, reopening includes obtaining a complete view.
    assert!(f.open().and_then(|reopened| reopened.view()).is_err());
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_ONLY);
    let intact: bool = db
        .query_row(
            "SELECT b.content_json=?1 AND b.revision=2 AND d.revision=2
                 AND (SELECT count(*) FROM works)=1
                 AND (SELECT count(*) FROM documents)=1
                 AND (SELECT count(*) FROM content_blocks)=1
                 AND (SELECT count(*) FROM command_receipts)=2
                 AND (SELECT count(*) FROM edit_operations)=2
                 AND (SELECT count(*) FROM edit_sessions)=2
             FROM documents d JOIN content_blocks b ON b.owner_document_id=d.id
             WHERE d.id=?2 AND d.work_id=?3",
            rusqlite::params![damaged, doc, work.id],
            |row| row.get(0),
        )
        .unwrap();
    assert!(
        intact,
        "a failed read must preserve the original database rows"
    );
}

#[test]
fn alternating_saves_keep_two_works_separate_across_reopens() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let a = project.create_work("潮汐", &command()).unwrap();
    let b = project.create_work("月相", &command()).unwrap();
    assert_ne!(a.id, b.id);
    assert_ne!(a.document_id, b.document_id);
    let check_pair = |p: &Project, expected: [(&Work, i64, &str); 2]| {
        let view = p.view().unwrap();
        assert_eq!(view.works.len(), 2);
        let db = f.database(OpenFlags::SQLITE_OPEN_READ_ONLY);
        for (original, revision, text) in expected {
            let actual = view.works.iter().find(|w| w.id == original.id).unwrap();
            assert_eq!(actual.document_id, original.document_id);
            assert_eq!(actual.title, original.title);
            assert_eq!(actual.revision, revision);
            assert_eq!(actual.chapters[0].text, text);
            check_disk_text(&db, original, revision, text);
        }
    };
    let save = |p: &mut Project, w: &Work, revision: i64, text: &str| {
        assert_eq!(
            p.save_text(&w.document_id, revision, text, &command())
                .unwrap(),
            revision + 1
        );
    };
    let first = "　落潮。\n\n一叶小舟。🛶";
    let second = "月升\r\n\r\n云开。\t";
    save(&mut project, &a, 1, first);
    save(&mut project, &b, 1, second);
    let continued_a = format!("{first}\n船归。");
    save(&mut project, &a, 2, &continued_a);
    drop(project);

    let mut reopened = f.open().unwrap();
    check_pair(&reopened, [(&a, 3, &continued_a), (&b, 2, second)]);
    let continued_b = format!("{second}\r\n满月。🌕  ");
    save(&mut reopened, &b, 2, &continued_b);
    drop(reopened);
    check_pair(
        &f.open().unwrap(),
        [(&a, 3, &continued_a), (&b, 3, &continued_b)],
    );
}

#[path = "chapter_compat_tests.rs"]
mod chapter_compat_tests;
#[path = "chapter_tests.rs"]
mod chapter_tests;
#[path = "checkpoint_tests.rs"]
mod checkpoint_tests;
#[path = "history_event_tests.rs"]
mod history_event_tests;
#[path = "history_scale_tests.rs"]
mod history_scale_tests;
#[path = "structure_undo_tests.rs"]
mod structure_undo_tests;
#[path = "version_tests.rs"]
mod version_tests;
