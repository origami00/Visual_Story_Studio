use super::*;
use crate::{
    bootstrap,
    save::{self, ImportChapter},
    studio_tests,
};
use rusqlite::params;

fn id() -> String {
    ids::new_id().unwrap()
}

fn request() -> ImportManuscript {
    ImportManuscript {
        name: " 远山 ".into(),
        command_id: id(),
        chapters: [
            ("　回望", "  山川🌙\r\n\r\n末行\r"),
            ("回望 ", ""),
            ("后记", "灯火\n　 "),
        ]
        .into_iter()
        .map(|(title, text)| ImportChapter {
            title: title.into(),
            text: text.into(),
        })
        .collect(),
    }
}

fn counts(db: &Connection) -> Vec<i64> {
    [
        "works",
        "documents",
        "document_sections",
        "document_items",
        "content_blocks",
        "edit_sessions",
        "edit_operations",
        "command_receipts",
        "revisions",
        "save_checkpoints",
    ]
    .iter()
    .map(|table| {
        db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    })
    .collect()
}

#[test]
fn whole_import_rolls_back_and_the_same_command_can_retry() {
    let (mut db, project) = studio_tests::migrated_memory();
    let actor = id();
    let req = request();
    let empty = counts(&db);
    for statement in [
        "BEFORE INSERT ON document_sections WHEN NEW.sort_order=2",
        "BEFORE INSERT ON edit_operations",
        "BEFORE UPDATE OF status ON edit_sessions WHEN NEW.status='closed'",
    ] {
        db.execute_batch(&format!(
            "CREATE TEMP TRIGGER fail_import {statement} BEGIN SELECT RAISE(ABORT,'fixture'); END"
        ))
        .unwrap();
        assert_eq!(
            import_manuscript(&mut db, &project, &actor, &req).unwrap_err(),
            SQL_FAILED
        );
        db.execute_batch("DROP TRIGGER fail_import").unwrap();
        assert!(db.is_autocommit());
        assert_eq!(counts(&db), empty);
    }
    let work = import_manuscript(&mut db, &project, &actor, &req).unwrap();
    assert_eq!(counts(&db), [1, 1, 3, 3, 3, 1, 1, 1, 0, 0]);
    let linked: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM command_receipts r
          JOIN edit_operations o ON o.id=r.operation_id AND o.command_id=r.command_id
          JOIN edit_sessions s ON s.id=o.session_id AND s.id=r.session_id
          WHERE r.command_type='work.import' AND o.operation_type=r.command_type
            AND o.target_type='work' AND o.target_id=?1 AND s.document_id=?2
            AND s.status='closed' AND r.command_id=?3
            AND instr(o.operation_data_json || o.inverse_data_json || r.result_json,?4)=0)",
            params![work.id, work.document_id, req.command_id, "山川"],
            |r| r.get(0),
        )
        .unwrap();
    assert!(linked);
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}

#[test]
fn real_disk_retry_returns_the_live_work_without_touching_the_original() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("import.sqlite");
    let project = id();
    let actor = id();
    bootstrap::initialize(root.path(), &path, &project, "合成项目").unwrap();
    let mut db = studio_tests::migrate_and_connect(root.path(), &path, &project);
    let old = save::create_work(&mut db, &project, &actor, "原稿", &id()).unwrap();
    save::save(
        &mut db,
        &project,
        &actor,
        save::Edit {
            document: &old.document_id,
            chapter: None,
            expected: 1,
            text: "原稿\r\n",
            command: &id(),
        },
    )
    .unwrap();
    let original = manuscripts::get(&db, &project, &old.document_id).unwrap();
    let req = request();
    let first = import_manuscript(&mut db, &project, &actor, &req).unwrap();
    assert_ne!(first.id, old.id);
    assert_ne!(first.document_id, old.document_id);
    drop(db);

    let mut db = studio_tests::connect(&path);
    let before = db.total_changes();
    let work = import_manuscript(&mut db, &project, &actor, &req).unwrap();
    assert_eq!(work.id, first.id);
    assert_eq!(work.title, "远山");
    assert!(work.sectioned);
    assert_eq!(work.revision, 1);
    assert_eq!(work.chapters.len(), 3);
    for (i, (chapter, input)) in work.chapters.iter().zip(&req.chapters).enumerate() {
        assert_eq!(chapter.id, first.chapters[i].id);
        assert_eq!(chapter.title, input.title.trim());
        assert_eq!(chapter.block_revision, 1);
        assert!(chapter.text == input.text);
    }
    assert_ne!(work.chapters[0].id, work.chapters[1].id);
    assert_eq!(db.total_changes(), before);
    let edit = save::Edit {
        document: &work.document_id,
        chapter: Some(&work.chapters[1].id),
        expected: 1,
        text: "续写",
        command: &id(),
    };
    assert_eq!(save::save(&mut db, &project, &actor, edit).unwrap(), 2);
    drop(db);

    let mut db = studio_tests::connect(&path);
    let current = import_manuscript(&mut db, &project, &actor, &req).unwrap();
    assert_eq!(current.id, work.id);
    assert_eq!(current.revision, 2);
    assert!(current.chapters[1].text == "续写");
    let mut other = req.clone();
    other.chapters[0].text = other.chapters[0].text.replace("\r\n", "\n");
    assert_eq!(
        import_manuscript(&mut db, &project, &actor, &other).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    other = req.clone();
    other.chapters.swap(1, 2);
    assert_eq!(
        import_manuscript(&mut db, &project, &actor, &other).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    other.command_id = id();
    assert_eq!(
        import_manuscript(&mut db, &project, &actor, &other).unwrap_err(),
        "当前项目已有同名作品，请换一个名称。"
    );
    assert_eq!(db.total_changes(), 0);
    assert_eq!(manuscripts::list(&db, &project).unwrap().0.len(), 2);
    let untouched = manuscripts::get(&db, &project, &old.document_id).unwrap();
    assert!(serde_json::to_value(&untouched).unwrap() == serde_json::to_value(&original).unwrap());
    assert_eq!(
        db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
}
