//! Exercise chapter history against an isolated on-disk project and the real D10 schema.
use super::*;
use crate::chapters::ChapterAction;
use rusqlite::types::Value;
use std::collections::BTreeMap;

pub(super) type DatabaseState = BTreeMap<String, Vec<Vec<Value>>>;

pub(super) fn database_state(db: &Connection) -> DatabaseState {
    // Compare schema and every row, since a failed history write can affect
    // live text, snapshots, operations, sessions, and receipts at once.
    let mut tables = db
        .prepare("SELECT name FROM sqlite_schema WHERE type='table'")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    tables.push("sqlite_schema".into());
    tables
        .into_iter()
        .map(|table| {
            let quoted_name = table.replace('"', "\"\"");
            let query = format!("SELECT * FROM \"{quoted_name}\"");
            let count = db.prepare(&query).unwrap().column_count();
            let order = (1..=count)
                .map(|column| column.to_string())
                .collect::<Vec<_>>()
                .join(",");
            let rows = db
                .prepare(&format!("{query} ORDER BY {order}"))
                .unwrap()
                .query_map([], |row| (0..count).map(|column| row.get(column)).collect())
                .unwrap()
                .collect::<rusqlite::Result<Vec<Vec<Value>>>>()
                .unwrap();
            (table, rows)
        })
        .collect()
}

pub(super) fn check_database(db: &Connection, expected: &DatabaseState) {
    let actual = database_state(db);
    assert!(actual.keys().eq(expected.keys()));
    for (table, rows) in expected {
        assert_eq!(&actual[table], rows, "unexpected changes to {table}");
    }
}

pub(super) fn inject_damage(db: &mut Connection, trigger: &str, statement: &str, id: &str) {
    // Reinstall the original schema protection in the same fixture transaction.
    let tx = db.transaction().unwrap();
    let definition: String = tx
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE type='trigger' AND name=?1",
            [trigger],
            |row| row.get(0),
        )
        .unwrap();
    tx.execute_batch(&format!("DROP TRIGGER \"{trigger}\""))
        .unwrap();
    assert_eq!(tx.execute(statement, [id]).unwrap(), 1);
    tx.execute_batch(&definition).unwrap();
    tx.commit().unwrap();
}

fn save_draft(project: &mut Project, doc: &str, chapter: &str, revision: i64, text: &str) {
    assert_eq!(
        project
            .save_chapter(doc, chapter, revision, text, &command())
            .unwrap(),
        revision + 1
    );
}

#[test]
fn stars_are_a_scoped_append_only_preference_on_the_original_named_snapshot() {
    use crate::history::stars::StarRequest;
    let f = Fixture::new();
    let mut p = f.create().unwrap();
    let work = p.create_work("星图", &command()).unwrap();
    let doc = &work.document_id;
    let id = &work.chapters[0].id;
    save_draft(&mut p, doc, id, 1, "春潮。");
    let version = p
        .name_version(doc, id, 2, "留档", "附注", &command())
        .unwrap();
    let other = p
        .name_version(doc, id, 2, "留档", "附注", &command())
        .unwrap();
    let automatic = p
        .history_list(doc, id)
        .unwrap()
        .into_iter()
        .find(|r| r.entry.kind == "automatic")
        .unwrap()
        .entry
        .id;
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_ONLY);
    let sealed = database_state(&db);
    let request = |key: &str, subject: &str, known_mark: i64| StarRequest {
        document_id: doc.clone(),
        chapter_id: id.clone(),
        expected_revision: 2,
        snapshot_id: subject.into(),
        known_mark,
        command_id: key.into(),
    };
    let key = command();
    assert!(p.star_version(request(&key, &automatic, 0)).is_err());
    let mut foreign = request(&key, &version, 0);
    foreign.chapter_id = command();
    assert!(p.star_version(foreign).is_err());
    check_database(&db, &sealed);
    p.star_version(request(&key, &version, 0)).unwrap();
    let first = database_state(&db);
    p.star_version(request(&key, &version, 0)).unwrap();
    assert_eq!(
        p.star_version(request(&key, &other, 0)).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    assert_eq!(
        p.star_version(request(&command(), &version, 0))
            .unwrap_err(),
        "REVISION_CONFLICT"
    );
    check_database(&db, &first);
    drop(p);
    let mut p = f.open().unwrap();
    let list = p.history_list(doc, id).unwrap();
    assert_eq!(
        list.iter().find(|r| r.entry.id == version).unwrap().mark_no,
        1
    );
    assert_eq!(
        list.iter().find(|r| r.entry.id == other).unwrap().mark_no,
        0
    );
    p.star_version(request(&command(), &version, 1)).unwrap();
    assert_eq!(
        p.history_list(doc, id)
            .unwrap()
            .iter()
            .find(|r| r.entry.id == version)
            .unwrap()
            .mark_no,
        2
    );
    assert_eq!(p.history_preview(doc, id, &version).unwrap(), "春潮。");
    let final_state = database_state(&db);
    for table in [
        "revisions",
        "documents",
        "document_items",
        "content_blocks",
        "revision_subjects",
    ] {
        assert_eq!(final_state[table], sealed[table]);
    }
    let corrupt = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
    assert_eq!(
        corrupt
            .execute(
                "UPDATE edit_operations SET operation_data_json=json_remove(
        operation_data_json,'$.chapter_id') WHERE command_id=?1",
                [&key]
            )
            .unwrap(),
        1
    );
    let damaged = database_state(&db);
    assert!(p.history_list(doc, id).is_err());
    assert!(p.star_version(request(&command(), &version, 0)).is_err());
    check_database(&db, &damaged);
}

#[test]
fn manual_versions_keep_same_names_distinct_and_seal_each_command() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("版本备注", &command()).unwrap();
    let doc = &work.document_id;
    let chapter = &work.chapters[0].id;
    let name = "第一稿";
    let first_note = "核对尾行 e\u{301} 🌙";
    let second_note = "重新读过开头";
    let first_body = "　初稿\r\n\r\n逐字🌙\t ";
    let second_body = "二稿\n月落 e\u{301}\r\n ";
    save_draft(&mut project, doc, chapter, 1, first_body);
    let first_command = command();
    let first = project
        .name_version(doc, chapter, 2, name, first_note, &first_command)
        .unwrap();
    assert!(ids::valid_id(&first));
    check_work(&project, &work, 2, first_body);
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_ONLY);
    let named = database_state(&db);
    assert_eq!(
        project
            .name_version(doc, chapter, 2, name, first_note, &first_command)
            .unwrap(),
        first
    );
    for (revision, title, note) in [
        (2, "异名", first_note),
        (2, name, "异文"),
        (3, name, first_note),
    ] {
        assert_eq!(
            project
                .name_version(doc, chapter, revision, title, note, &first_command)
                .unwrap_err(),
            "IDEMPOTENCY_KEY_REUSED"
        );
    }
    check_database(&db, &named);

    save_draft(&mut project, doc, chapter, 2, second_body);
    let second = project
        .name_version(doc, chapter, 3, name, second_note, &command())
        .unwrap();
    assert!(ids::valid_id(&second));
    assert_ne!(first, second);
    drop(project);

    let mut project = f.open().unwrap();
    check_work(&project, &work, 3, second_body);
    let before_replay = database_state(&db);
    assert_eq!(
        project
            .name_version(doc, chapter, 2, name, first_note, &first_command)
            .unwrap(),
        first
    );
    let rows = project.history_list(doc, chapter).unwrap();
    assert_eq!(
        rows.iter().filter(|row| row.entry.kind == "manual").count(),
        2
    );
    for (id, revision, note, body) in [
        (&first, 2, first_note, first_body),
        (&second, 3, second_note, second_body),
    ] {
        let entry = &rows.iter().find(|row| row.entry.id == *id).unwrap().entry;
        assert_eq!(entry.kind, "manual");
        assert_eq!(entry.revision, revision);
        assert_eq!(entry.name, name);
        assert_eq!(entry.note, note);
        assert_eq!(project.history_preview(doc, chapter, id).unwrap(), body);
    }
    check_database(&db, &before_replay);
}

#[test]
fn root_snapshot_restores_only_its_promoted_chapter_and_the_previous_draft_stays_recoverable() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("双章稿", &command()).unwrap();
    let doc = &work.document_id;
    let chapter = &work.chapters[0].id;
    let original = "　分节前。\r\n第一段🎬\t ";
    save_draft(&mut project, doc, chapter, 1, original);
    let old = project
        .name_version(doc, chapter, 2, "未分节稿", "", &command())
        .unwrap();
    let root = project.current_work(doc).unwrap();
    assert!(root.chapters[0].section_id.is_none());

    let second = project
        .edit_chapters(
            doc,
            2,
            chapter,
            &ChapterAction::Create {
                title: "尾声".into(),
            },
            &command(),
        )
        .unwrap()
        .selected_id;
    save_draft(&mut project, doc, &second, 3, "尾声\n🌙 ");
    let renamed = project
        .edit_chapters(
            doc,
            4,
            chapter,
            &ChapterAction::Rename {
                title: "开场".into(),
            },
            &command(),
        )
        .unwrap();
    assert_eq!(renamed.selected_id, *chapter);
    let moved = project
        .edit_chapters(
            doc,
            5,
            &second,
            &ChapterAction::Move { index: 0 },
            &command(),
        )
        .unwrap();
    assert_eq!(moved.work.chapters[0].id, second);
    let newest = "分节后的未命名稿。\n保留 e\u{301}\r\n  ";
    save_draft(&mut project, doc, chapter, 6, newest);
    let before = project.current_work(doc).unwrap();
    assert!(before.sectioned);
    assert_eq!(
        project.history_preview(doc, chapter, &old).unwrap(),
        original
    );
    let restore_command = command();
    let restored = project
        .restore_version(doc, chapter, 7, &old, original, &restore_command)
        .unwrap();
    assert_eq!(restored.id, work.id);
    assert_eq!(restored.document_id, *doc);
    assert_eq!(restored.title, work.title);
    assert_eq!(restored.revision, 8);
    assert!(restored.sectioned);
    assert_eq!(restored.chapters.len(), before.chapters.len());
    assert_eq!(restored.chapters[0], before.chapters[0]);
    assert_eq!(restored.chapters[1].id, *chapter);
    assert_eq!(restored.chapters[1].title, "开场");
    assert_eq!(
        restored.chapters[1].section_id,
        before.chapters[1].section_id
    );
    assert!(!restored.chapters[1].archived);
    assert_eq!(restored.chapters[1].text, original);

    let rows = project.history_list(doc, chapter).unwrap();
    let pre = rows
        .iter()
        .find(|row| row.entry.kind == "pre_restore")
        .unwrap();
    let post = rows
        .iter()
        .find(|row| row.entry.kind == "post_restore")
        .unwrap();
    assert_eq!(pre.entry.revision, 7);
    assert_eq!(post.entry.revision, 8);
    let pre_id = &pre.entry.id;
    let post_id = &post.entry.id;
    assert_ne!(pre_id, post_id);
    assert_eq!(
        project.history_preview(doc, chapter, pre_id).unwrap(),
        newest
    );
    assert_eq!(
        project.history_preview(doc, chapter, post_id).unwrap(),
        original
    );
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_ONLY);
    let after_restore = database_state(&db);
    assert_eq!(
        project
            .restore_version(doc, chapter, 7, &old, original, &restore_command)
            .unwrap()
            .revision,
        8
    );
    assert_eq!(
        project
            .restore_version(doc, chapter, 7, pre_id, newest, &restore_command)
            .unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    check_database(&db, &after_restore);

    let continued = format!("{original}\n续写🌊\r\n ");
    save_draft(&mut project, doc, chapter, 8, &continued);
    drop(project);

    let mut project = f.open().unwrap();
    let after_continue = database_state(&db);
    let replayed = project
        .restore_version(doc, chapter, 7, &old, original, &restore_command)
        .unwrap();
    assert_eq!(replayed.revision, 9);
    assert_eq!(replayed.chapters[1].text, continued);
    check_database(&db, &after_continue);
    let reopened = project.current_work(doc).unwrap();
    assert_eq!(reopened.revision, 9);
    assert_eq!(reopened.chapters[0], restored.chapters[0]);
    assert_eq!(reopened.chapters[1].text, continued);
    assert_eq!(
        project.history_preview(doc, chapter, pre_id).unwrap(),
        newest
    );
    assert_eq!(
        project.history_preview(doc, chapter, post_id).unwrap(),
        original
    );

    let recovered = project
        .restore_version(doc, chapter, 9, pre_id, newest, &command())
        .unwrap();
    assert_eq!(recovered.revision, 10);
    assert_eq!(recovered.chapters[0], restored.chapters[0]);
    assert_eq!(recovered.chapters[1].text, newest);
    drop(project);
    let reopened = f.open().unwrap().current_work(doc).unwrap();
    assert_eq!(reopened.revision, 10);
    assert_eq!(reopened.chapters, recovered.chapters);
}

#[test]
fn wrong_preview_stale_revision_and_foreign_chapters_cannot_write_history() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let left = project.create_work("北岸", &command()).unwrap();
    let right = project.create_work("南岸", &command()).unwrap();
    let doc = &left.document_id;
    let chapter = &left.chapters[0].id;
    let foreign_doc = &right.document_id;
    let foreign_chapter = &right.chapters[0].id;
    let extra = project
        .edit_chapters(
            doc,
            1,
            chapter,
            &ChapterAction::Create {
                title: "第一章".into(),
            },
            &command(),
        )
        .unwrap()
        .selected_id;
    let body = "北岸\r\n潮声🌊 ";
    save_draft(&mut project, doc, chapter, 2, body);
    let old = project
        .name_version(doc, chapter, 3, "同名稿", "", &command())
        .unwrap();
    save_draft(&mut project, doc, chapter, 3, "北岸最新稿");
    for (revision, text) in [(1, "南岸甲"), (2, "南岸乙"), (3, "南岸丙")] {
        save_draft(&mut project, foreign_doc, foreign_chapter, revision, text);
    }
    let foreign = project
        .name_version(foreign_doc, foreign_chapter, 4, "同名稿", "", &command())
        .unwrap();
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_ONLY);
    let before = database_state(&db);

    assert_eq!(
        project
            .restore_version(doc, chapter, 3, &old, body, &command())
            .unwrap_err(),
        "REVISION_CONFLICT"
    );
    assert_eq!(
        project
            .name_version(doc, chapter, 3, "过期", "", &command())
            .unwrap_err(),
        "REVISION_CONFLICT"
    );
    // A visually equivalent preview with normalized newlines is a different request.
    let restore_command = command();
    assert!(
        project
            .restore_version(doc, chapter, 4, &old, "北岸\n潮声🌊 ", &restore_command)
            .is_err()
    );

    for (target_doc, target, snapshot, original) in [
        (doc, &extra, &old, body),
        (foreign_doc, foreign_chapter, &old, body),
        (doc, chapter, &foreign, "南岸丙"),
    ] {
        assert!(
            project
                .history_list(target_doc, target)
                .unwrap()
                .iter()
                .all(|row| row.entry.id != *snapshot)
        );
        assert!(
            project
                .history_preview(target_doc, target, snapshot)
                .is_err()
        );
        assert!(
            project
                .restore_version(target_doc, target, 4, snapshot, original, &command())
                .is_err()
        );
    }
    assert!(project.history_list(doc, foreign_chapter).is_err());
    assert!(project.history_preview(doc, foreign_chapter, &old).is_err());
    assert!(
        project
            .name_version(doc, foreign_chapter, 4, "跨作品", "", &command())
            .is_err()
    );
    assert!(
        project
            .restore_version(doc, foreign_chapter, 4, &old, body, &command())
            .is_err()
    );
    check_database(&db, &before);
    let restored = project
        .restore_version(doc, chapter, 4, &old, body, &restore_command)
        .unwrap();
    assert_eq!(restored.revision, 5);
    assert_eq!(restored.chapters[0].text, body);
}

#[test]
fn locks_and_late_sql_abort_leave_all_history_writes_retryable() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("历史回滚", &command()).unwrap();
    let doc = &work.document_id;
    let chapter = &work.chapters[0].id;
    let original = "已保存的原稿\r\n🎬 ";
    save_draft(&mut project, doc, chapter, 1, original);
    let old = project
        .name_version(doc, chapter, 2, "原稿", "", &command())
        .unwrap();
    save_draft(&mut project, doc, chapter, 2, "当前改稿");
    let name_command = command();
    let restore_command = command();
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
    let before = database_state(&db);
    db.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert_eq!(
        project
            .name_version(doc, chapter, 3, "改稿", "", &name_command)
            .unwrap_err(),
        "PROJECT_BUSY"
    );
    assert_eq!(
        project
            .restore_version(doc, chapter, 3, &old, original, &restore_command)
            .unwrap_err(),
        "PROJECT_BUSY"
    );
    db.execute_batch("ROLLBACK").unwrap();
    check_database(&db, &before);

    // Fail when the command closes its edit session, after its effects and
    // receipt have been written, before any of them can commit.
    db.execute_batch(
        "CREATE TRIGGER test_abort_history AFTER UPDATE OF status ON edit_sessions
         WHEN OLD.status='open' AND NEW.status='closed'
         BEGIN SELECT RAISE(ABORT, 'synthetic history failure'); END;",
    )
    .unwrap();
    let with_trigger = database_state(&db);
    assert_eq!(
        project
            .name_version(doc, chapter, 3, "改稿", "", &name_command)
            .unwrap_err(),
        "MIGRATION_SQL_FAILED"
    );
    check_database(&db, &with_trigger);
    assert_eq!(
        project
            .restore_version(doc, chapter, 3, &old, original, &restore_command)
            .unwrap_err(),
        "MIGRATION_SQL_FAILED"
    );
    check_database(&db, &with_trigger);
    db.execute_batch("DROP TRIGGER test_abort_history").unwrap();
    check_database(&db, &before);

    drop(project);
    let mut project = f.open().unwrap();
    let current = project
        .name_version(doc, chapter, 3, "改稿", "", &name_command)
        .unwrap();
    assert_eq!(
        project.history_preview(doc, chapter, &current).unwrap(),
        "当前改稿"
    );
    let restored = project
        .restore_version(doc, chapter, 3, &old, original, &restore_command)
        .unwrap();
    assert_eq!(restored.revision, 4);
    assert_eq!(restored.chapters[0].text, original);
}

#[test]
fn a_snapshot_with_a_damaged_digest_cannot_be_previewed_or_restored() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("损坏历史", &command()).unwrap();
    let doc = &work.document_id;
    let chapter = &work.chapters[0].id;
    let original = "可读但摘要已经损坏的历史稿";
    save_draft(&mut project, doc, chapter, 1, original);
    let old = project
        .name_version(doc, chapter, 2, "原稿", "", &command())
        .unwrap();
    assert_eq!(
        project.history_preview(doc, chapter, &old).unwrap(),
        original
    );
    save_draft(&mut project, doc, chapter, 2, "保留当前稿");

    let mut db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
    inject_damage(
        &mut db,
        "trg_revision_immutable_update",
        "UPDATE revisions SET snapshot_hash=printf('%064d', 0) WHERE id=?1",
        &old,
    );
    let before = database_state(&db);
    assert!(project.history_preview(doc, chapter, &old).is_err());
    assert!(
        project
            .restore_version(doc, chapter, 3, &old, original, &command())
            .is_err()
    );
    check_database(&db, &before);
}

#[test]
fn a_name_operation_with_a_missing_receipt_cannot_be_reapplied_at_its_original_revision() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("缺少命名收据", &command()).unwrap();
    let doc = &work.document_id;
    let chapter = &work.chapters[0].id;
    let name_command = command();
    save_draft(&mut project, doc, chapter, 1, "原稿");
    project
        .name_version(doc, chapter, 2, "原稿", "已命名", &name_command)
        .unwrap();

    let mut db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
    inject_damage(
        &mut db,
        "trg_command_receipt_immutable_delete",
        "DELETE FROM command_receipts WHERE command_id=?1",
        &name_command,
    );
    let before = database_state(&db);
    // Naming does not advance the live revision. The original request is
    // still current, so the missing receipt must not allow a second snapshot.
    assert!(
        project
            .name_version(doc, chapter, 2, "原稿", "已命名", &name_command)
            .is_err()
    );
    check_database(&db, &before);
}

#[test]
fn a_restore_operation_with_a_missing_receipt_cannot_be_reapplied() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("缺少恢复收据", &command()).unwrap();
    let doc = &work.document_id;
    let chapter = &work.chapters[0].id;
    let original = "历史原稿";
    let newest = "恢复前改稿";
    save_draft(&mut project, doc, chapter, 1, original);
    let old = project
        .name_version(doc, chapter, 2, "原稿", "", &command())
        .unwrap();
    save_draft(&mut project, doc, chapter, 2, newest);
    let current = project
        .name_version(doc, chapter, 3, "改稿", "", &command())
        .unwrap();
    let restore_command = command();
    let restored = project
        .restore_version(doc, chapter, 3, &old, original, &restore_command)
        .unwrap();
    assert_eq!(restored.revision, 4);

    let mut db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
    inject_damage(
        &mut db,
        "trg_command_receipt_immutable_delete",
        "DELETE FROM command_receipts WHERE command_id=?1",
        &restore_command,
    );
    let before = database_state(&db);
    assert!(
        project
            .restore_version(doc, chapter, 3, &old, original, &restore_command)
            .is_err()
    );
    // The second request has a current revision and a different valid target.
    assert!(
        project
            .restore_version(doc, chapter, 4, &current, newest, &restore_command)
            .is_err()
    );
    check_database(&db, &before);
}
