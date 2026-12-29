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
            ("　回望", "  山川🌙\r\n\r\n\t末行\r"),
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
    // Lose the first success response and contend for the write lock on
    // reopen. A busy retry must not consume or replace the earlier receipt.
    db.busy_timeout(std::time::Duration::ZERO).unwrap();
    let mut locker = studio_tests::connect(&path);
    let busy = locker
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    assert_eq!(
        import_manuscript(&mut db, &project, &actor, &req).unwrap_err(),
        "PROJECT_BUSY"
    );
    busy.rollback().unwrap();
    drop(locker);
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

    // An empty chapter chosen by the author is still an import baseline.
    let doc = &work.document_id;
    let empty = &work.chapters[1].id;
    let entries = crate::history::list(&db, &project, doc, empty).unwrap();
    let draft = entries
        .iter()
        .find(|row| row.entry.name == "导入初稿")
        .unwrap();
    let preview =
        crate::history::preview(&db, &project, &actor, doc, empty, &draft.entry.id).unwrap();
    assert!(preview.is_empty());
    crate::history::restore_version(
        &mut db,
        &project,
        &actor,
        crate::history::Restore {
            document: doc,
            chapter: empty,
            expected: 2,
            id: &draft.entry.id,
            preview: &preview,
            command: &id(),
        },
    )
    .unwrap();
    drop(db);
    let db = studio_tests::connect(&path);
    let restored = manuscripts::get(&db, &project, doc).unwrap();
    assert_eq!(restored.revision, 3);
    assert_eq!(&restored.chapters[1].id, empty);
    assert!(restored.chapters[1].text.is_empty());
    assert!(restored.chapters[0].text == req.chapters[0].text);
    assert_eq!(
        db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
}

#[test]
fn input_is_scoped_and_invalid_requests_leave_no_rows() {
    let (mut db, project) = studio_tests::migrated_memory();
    let actor = id();
    let wire = json!({"name":"远山","chapters":[{"title":"序","text":"甲"}],"commandId":id()});
    let req: ImportManuscript = serde_json::from_value(wire.clone()).unwrap();
    let mut unknown = wire.clone();
    unknown["projectId"] = json!(project);
    assert!(serde_json::from_value::<ImportManuscript>(unknown).is_err());
    let mut unknown = wire;
    unknown["chapters"][0]["id"] = json!(id());
    assert!(serde_json::from_value::<ImportManuscript>(unknown).is_err());
    let changes = db.total_changes();
    for (field, value, message) in [
        ("name", "　", "IMPORT_INVALID_NAME"),
        ("name", "　\u{feff} \u{feff}", "IMPORT_INVALID_NAME"),
        ("name", "甲\n", "IMPORT_INVALID_NAME"),
        ("name", "甲\u{fffe}", "IMPORT_INVALID_NAME"),
        ("title", "", "IMPORT_INVALID_CHAPTER_TITLE"),
        (
            "title",
            "\u{feff}　\u{feff}",
            "IMPORT_INVALID_CHAPTER_TITLE",
        ),
        ("title", "名\0称", "IMPORT_INVALID_CHAPTER_TITLE"),
        ("title", "名\u{ffff}称", "IMPORT_INVALID_CHAPTER_TITLE"),
        ("text", "\r\n　\t\u{feff}", "IMPORT_TEXT_EMPTY"),
        ("text", "甲\0乙", "IMPORT_TEXT_NUL"),
        ("text", "甲\u{000c}乙", "IMPORT_TEXT_INVALID"),
        ("text", "甲\u{0085}乙", "IMPORT_TEXT_INVALID"),
        ("text", "甲\u{fffe}乙", "IMPORT_TEXT_INVALID"),
        ("text", "甲\u{ffff}乙", "IMPORT_TEXT_INVALID"),
        ("commandId", "no", "COMMAND_INVALID"),
    ] {
        let mut bad = req.clone();
        match field {
            "name" => bad.name = value.into(),
            "title" => bad.chapters[0].title = value.into(),
            "text" => bad.chapters[0].text = value.into(),
            _ => bad.command_id = value.into(),
        }
        assert_eq!(
            import_manuscript(&mut db, &project, &actor, &bad).unwrap_err(),
            message
        );
    }
    assert_eq!(
        import_manuscript(&mut db, &id(), &actor, &req).unwrap_err(),
        "TARGET_NOT_FOUND"
    );
    assert_eq!(
        import_manuscript(&mut db, &project, "", &req).unwrap_err(),
        "COMMAND_PERMISSION_DENIED"
    );
    assert_eq!(db.total_changes(), changes);
    assert!(valid_title("\u{feff}远\u{feff}山\u{feff}"));
    let work = import_manuscript(&mut db, &project, &actor, &req).unwrap();
    assert!(work.sectioned && work.chapters.len() == 1 && work.chapters[0].title == "序");
    assert_eq!(
        import_manuscript(&mut db, &project, &id(), &req).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    assert_eq!(
        save::create_work(&mut db, &project, &actor, "另一部", &req.command_id).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    db.execute(
        "UPDATE edit_sessions SET editor_type='screenplay' WHERE document_id=?1",
        [&work.document_id],
    )
    .unwrap();
    let changes = db.total_changes();
    assert_eq!(
        import_manuscript(&mut db, &project, &actor, &req).unwrap_err(),
        "HISTORY_INVALID"
    );
    assert_eq!(db.total_changes(), changes);
}

#[test]
fn unavailable_import_cannot_be_reported_as_a_new_write_failure_or_recreated() {
    let (mut db, project) = studio_tests::migrated_memory();
    let actor = id();
    let req = request();
    let first = import_manuscript(&mut db, &project, &actor, &req).unwrap();
    db.execute(
        "UPDATE works SET archived_at=updated_at WHERE id=?1",
        [&first.id],
    )
    .unwrap();
    // Another work can use the title once the original import was archived.
    let new = save::create_work(&mut db, &project, &actor, &req.name, &id()).unwrap();
    let before = db.total_changes();
    assert_eq!(
        import_manuscript(&mut db, &project, &actor, &req).unwrap_err(),
        "MIGRATION_COMMIT_UNKNOWN"
    );
    assert_eq!(db.total_changes(), before);
    assert_eq!(manuscripts::list(&db, &project).unwrap().0[0].id, new.id);
    db.execute(
        "UPDATE works SET archived_at=updated_at WHERE id=?1",
        [&new.id],
    )
    .unwrap();
    db.execute("UPDATE works SET archived_at=NULL WHERE id=?1", [&first.id])
        .unwrap();
    assert_eq!(
        import_manuscript(&mut db, &project, &actor, &req)
            .unwrap()
            .id,
        first.id
    );
}

#[test]
fn limits_count_scalars_and_body_bytes_across_all_chapters() {
    let (mut db, project) = studio_tests::migrated_memory();
    let actor = id();
    let mut req = request();
    req.chapters.clear();
    assert_eq!(req.validate().unwrap_err(), "IMPORT_INVALID_CHAPTER_COUNT");
    req.chapters = vec![
        ImportChapter {
            title: "同名".into(),
            text: String::new()
        };
        2001
    ];
    assert_eq!(req.validate().unwrap_err(), "IMPORT_INVALID_CHAPTER_COUNT");
    req.chapters.pop();
    req.name = "𠮷".repeat(101);
    assert_eq!(req.validate().unwrap_err(), "IMPORT_INVALID_NAME");
    req.name.pop();
    req.chapters[1999].title = "🌙".repeat(101);
    assert_eq!(req.validate().unwrap_err(), "IMPORT_INVALID_CHAPTER_TITLE");
    req.chapters[1999].title.pop();
    req.chapters[0].text = "字".repeat((MAX_BYTES - 5) / 3);
    req.chapters[1999].text = "灯\r\n!".into();
    assert_eq!(req.validate().unwrap_err(), "IMPORT_TEXT_TOO_LARGE");
    req.chapters[1999].text.pop();
    let work = import_manuscript(&mut db, &project, &actor, &req).unwrap();
    assert_eq!(work.chapters.len(), 2000);
    assert_eq!(
        work.chapters.iter().map(|c| c.text.len()).sum::<usize>(),
        MAX_BYTES
    );
    assert_eq!(counts(&db), [1, 1, 2000, 2000, 2000, 1, 1, 1, 0, 0]);
    let last = &work.chapters[1999].id;
    save::save(
        &mut db,
        &project,
        &actor,
        save::Edit {
            document: &work.document_id,
            chapter: Some(last),
            expected: 1,
            text: "灯\r\n火",
            command: &id(),
        },
    )
    .unwrap();
    // The only new aggregate must not include the unrelated 8 MiB chapter.
    let (snapshots, bytes): (i64, i64) = db
        .query_row(
            "SELECT count(*),sum(octet_length(snapshot_json)) FROM revisions",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(snapshots, 1);
    assert!(bytes < req.chapters[0].text.len() as i64);
    let entries = crate::history::list(&db, &project, &work.document_id, last).unwrap();
    let draft = entries
        .iter()
        .find(|row| row.entry.name == "导入初稿")
        .unwrap();
    let preview = crate::history::preview(
        &db,
        &project,
        &actor,
        &work.document_id,
        last,
        &draft.entry.id,
    )
    .unwrap();
    assert!(preview == req.chapters[1999].text);
}

#[test]
fn saved_import_is_visible_in_catalog_search_and_lossless_export() {
    use crate::project_search::{self, Kind, Mode, Query};
    let (mut db, project) = studio_tests::migrated_memory();
    let actor = id();
    let original = save::create_work(&mut db, &project, &actor, "原稿", &id()).unwrap();
    let req = request();
    let work = import_manuscript(&mut db, &project, &actor, &req).unwrap();
    let before = db.total_changes();
    let list = crate::project::works::test_list(&db, &project, "远山").unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, work.id);
    assert_eq!(list[0].chapter_count, Some(3));
    assert_eq!(
        list[0].character_count,
        Some(req.chapters.iter().map(|c| c.text.chars().count()).sum())
    );
    let query = Query {
        mode: Mode::Literal,
        project_id: project.clone(),
        work_id: original.id,
        document_id: original.document_id,
        request_id: id(),
        text: "山川".into(),
        filter_work_id: Some(work.id.clone()),
        world_id: None,
        kinds: vec![Kind::Text],
    };
    let results = project_search::capture(&db, query, &false.into()).unwrap();
    assert_eq!(results.hits.len(), 1);
    let resolved = project_search::resolve(&db, &results, &results.hits[0].id).unwrap();
    assert_eq!(
        resolved.hit.target.context.chapter_id.as_ref(),
        Some(&work.chapters[0].id)
    );
    let export: crate::export::Request = serde_json::from_value(json!({
        "projectId":project, "workId":work.id, "documentId":work.document_id,
        "revision":1, "chapterIds":[work.chapters[0].id],
        "options":{"format":"txt","split":false,"includeWork":false,"includeChapter":false,
            "separation":"none","indent":false,"lineEnding":"original","bom":false,"fileStem":""}
    }))
    .unwrap();
    let selected =
        crate::project::Project::fixture_export_work(&db, &project, &actor, &export).unwrap();
    let preview = crate::export::preview(&selected, &export.options, None).unwrap();
    let display = serde_json::to_value(preview).unwrap();
    assert!(display["sample"] == req.chapters[0].text);
    assert_eq!(display["truncated"], false);
    assert_eq!(db.total_changes(), before);
}

#[test]
fn first_small_edit_keeps_one_restorable_import_and_only_edits_count_as_writing() {
    use crate::{chapters, history, writing_activity};
    let (mut db, project) = studio_tests::migrated_memory();
    let actor = id();
    let req = request();
    let work = import_manuscript(&mut db, &project, &actor, &req).unwrap();
    let doc = &work.document_id;
    let chapter = &work.chapters[0].id;
    let original = &req.chapters[0].text;
    let activity = |db: &Connection, expected_revision| {
        let now = ids::now_ms();
        let tx = db.unchecked_transaction().unwrap();
        let report = writing_activity::report(
            &tx,
            &project,
            &actor,
            writing_activity::ActivityQuery {
                project_id: project.clone(),
                work_id: work.id.clone(),
                document_id: doc.clone(),
                expected_revision,
                session_start_revision: Some(1),
                day_start: now - 3_600_000,
                day_end: now + 3_600_000,
            },
        )
        .unwrap();
        tx.commit().unwrap();
        assert!(report.day_complete && report.session_complete);
        report.operations
    };
    assert!(activity(&db, 1).is_empty());
    // A reorder must not lose the imported block or switch to its namesake.
    chapters::edit(
        &mut db,
        &project,
        &actor,
        chapters::Request {
            document: doc,
            id: chapter,
            expected: 1,
            action: &chapters::ChapterAction::Move { index: 1 },
            command: &id(),
        },
    )
    .unwrap();
    for (expected, suffix) in [(2, "甲"), (3, "甲乙")] {
        let edit = save::Edit {
            document: doc,
            chapter: Some(chapter),
            expected,
            text: &format!("{original}{suffix}"),
            command: &id(),
        };
        assert_eq!(
            save::save(&mut db, &project, &actor, edit).unwrap(),
            expected + 1
        );
        assert_eq!(
            save::save(&mut db, &project, &actor, edit).unwrap(),
            expected + 1
        );
    }
    let rows = history::list(&db, &project, doc, chapter).unwrap();
    let initial: Vec<_> = rows.iter().filter(|r| r.entry.name == "导入初稿").collect();
    assert_eq!(initial.len(), 1);
    let entry = &initial[0].entry;
    assert_eq!(entry.source, "system");
    assert_eq!(entry.revision, 2);
    let preview = history::preview(&db, &project, &actor, doc, chapter, &entry.id).unwrap();
    assert!(&preview == original);
    assert!(history::preview(&db, &project, &actor, doc, &work.chapters[1].id, &entry.id).is_err());
    let restored = history::restore_version(
        &mut db,
        &project,
        &actor,
        history::Restore {
            document: doc,
            chapter,
            expected: 4,
            id: &entry.id,
            preview: &preview,
            command: &id(),
        },
    )
    .unwrap();
    assert_eq!(restored.revision, 5);
    assert_eq!(&restored.chapters[1].id, chapter);
    assert!(&restored.chapters[1].text == original);
    assert!(restored.chapters[0].text.is_empty());
    assert_eq!(
        activity(&db, 5)
            .iter()
            .map(|o| (o.revision, o.inserted, o.removed))
            .collect::<Vec<_>>(),
        [(4, 1, 0), (3, 1, 0)]
    );
}
