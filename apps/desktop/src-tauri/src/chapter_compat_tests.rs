//! Compatibility with schema 004 manuscripts written before the chapter editor.
use super::*;
use crate::chapters::ChapterAction;
use rusqlite::params;

const ORIGINAL: &str = "甲\r\n🌊乙\n\t尾　";

fn legacy(f: &Fixture) -> (Project, Work) {
    let mut project = f.create().unwrap();
    let work = project.create_work("旧稿", &command()).unwrap();
    let doc = &work.document_id;
    assert_eq!(project.save_text(doc, 1, ORIGINAL, &command()).unwrap(), 2);
    let saved = project.current_work(doc).unwrap();
    (project, saved)
}

fn database_bytes(f: &Fixture) -> Vec<u8> {
    fs::read(f.root.join("data/project.sqlite3")).unwrap()
}

fn split() -> ChapterAction {
    ChapterAction::Split {
        title: "下篇".into(),
        // The textarea shows "甲\n🌊" before the cursor, four UTF-16 units.
        offset: 4,
    }
}

#[test]
fn opening_a_root_item_exposes_its_existing_identity_without_writing() {
    let f = Fixture::new();
    let (project, old) = legacy(&f);
    drop(project);
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_ONLY);
    check_disk(&db, &old, 2, ORIGINAL);
    let (item, block): (String, String) = db
        .query_row(
            "SELECT id, standalone_content_block_id FROM document_items
             WHERE section_id IS NULL AND NOT EXISTS(SELECT 1 FROM document_sections)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    drop(db);

    let before = database_bytes(&f);
    let opened = f.open().unwrap();
    let view = opened.view().unwrap();
    assert_eq!(view.works.len(), 1);
    let work = &view.works[0];
    assert_eq!(work.document_id, old.document_id);
    assert_eq!(work.revision, 2);
    assert_eq!(work.chapters.len(), 1);
    let first = &work.chapters[0];
    assert_eq!(first.id, item);
    assert_eq!(first.block_id, block);
    assert!(first.section_id.is_none());
    assert_eq!(first.title, "第一章");
    assert_eq!(first.text, ORIGINAL);
    assert!(!first.archived);
    drop(opened);
    assert!(
        database_bytes(&f) == before,
        "opening changed the legacy database"
    );
}

#[test]
fn failed_first_split_rolls_back_materialization_and_can_retry_after_reopen() {
    let f = Fixture::new();
    let (mut project, old) = legacy(&f);
    let doc = &old.document_id;
    let first = &old.chapters[0];
    let request = command();
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
    db.execute_batch(
        "CREATE TRIGGER fail_first_split AFTER INSERT ON edit_operations
         WHEN (SELECT count(*) FROM document_sections)=2
          AND (SELECT count(*) FROM content_block_relations)=2
         BEGIN SELECT RAISE(ABORT, 'synthetic failure after split'); END;",
    )
    .unwrap();
    let before = database_bytes(&f);
    let result = project.edit_chapters(doc, 2, &first.id, &split(), &request);
    assert!(result.is_err());
    check_disk(&db, &old, 2, ORIGINAL);
    assert!(database_bytes(&f) == before, "partial split on disk");
    db.execute_batch("DROP TRIGGER fail_first_split").unwrap();
    drop(db);
    drop(project);

    let mut reopened = f.open().unwrap();
    let retry = reopened
        .edit_chapters(doc, 2, &first.id, &split(), &request)
        .unwrap();
    assert_eq!(retry.work.revision, 3);
    assert_eq!(retry.work.chapters.len(), 2);
    assert_eq!(retry.work.chapters[0].id, first.id);
    assert_eq!(retry.selected_id, retry.work.chapters[1].id);
}

#[test]
fn a_single_materialized_chapter_already_rejects_whole_document_saves() {
    let f = Fixture::new();
    let (mut project, old) = legacy(&f);
    let doc = &old.document_id;
    let first = &old.chapters[0];
    let rename = ChapterAction::Rename {
        title: "序".into()
    };
    let work = project
        .edit_chapters(doc, 2, &first.id, &rename, &command())
        .unwrap()
        .work;
    assert_eq!(work.chapters.len(), 1);
    let chapter = &work.chapters[0];
    assert!(chapter.section_id.is_some());
    assert_eq!(chapter.id, first.id);
    assert_eq!(chapter.block_id, first.block_id);
    assert_eq!(chapter.title, "序");
    assert_eq!(chapter.text, ORIGINAL);
    let before = database_bytes(&f);
    assert!(
        project
            .save_text(doc, work.revision, "覆盖", &command())
            .is_err()
    );
    drop(project);
    assert!(
        database_bytes(&f) == before,
        "document.save wrote to a section"
    );
}

#[test]
fn bad_second_chapter_prevents_reading_or_editing_even_the_healthy_first_chapter() {
    // All three damaged shapes still satisfy the SQLite schema and foreign keys.
    for damage in [
        "UPDATE document_items SET section_id=NULL WHERE id=?1",
        "UPDATE document_items SET standalone_content_block_id=(
            SELECT standalone_content_block_id FROM document_items WHERE id<>?1
         ) WHERE id=?1",
        r#"UPDATE content_blocks SET content_json='{"text":null}' WHERE id=(
            SELECT standalone_content_block_id FROM document_items WHERE id=?1
         )"#,
    ] {
        let f = Fixture::new();
        let (mut project, old) = legacy(&f);
        let doc = &old.document_id;
        let first = &old.chapters[0].id;
        let cut = project
            .edit_chapters(doc, 2, first, &split(), &command())
            .unwrap();
        let db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
        let second = &cut.work.chapters[1];
        assert_eq!(db.execute(damage, [&second.id]).unwrap(), 1);
        drop(db);
        let before = database_bytes(&f);
        assert!(project.view().is_err(), "{damage}");
        let revision = cut.work.revision;
        assert!(
            project
                .save_chapter(doc, first, revision, "覆盖", &command())
                .is_err(),
            "{damage}"
        );
        let rename = ChapterAction::Rename {
            title: "改名".into(),
        };
        assert!(
            project
                .edit_chapters(doc, revision, first, &rename, &command())
                .is_err(),
            "{damage}"
        );
        drop(project);
        assert!(
            database_bytes(&f) == before,
            "damaged input was changed: {damage}"
        );
    }
}

#[test]
fn split_and_merge_preserve_ids_original_blocks_and_command_lineage() {
    let f = Fixture::new();
    let (mut project, old) = legacy(&f);
    let doc = &old.document_id;
    let root = &old.chapters[0];
    let split_id = command();
    let cut = project
        .edit_chapters(doc, 2, &root.id, &split(), &split_id)
        .unwrap();
    let [left, right] = cut.work.chapters.as_slice() else {
        panic!("expected two chapters")
    };
    assert_eq!(left.id, root.id);
    assert_eq!(left.title, root.title);
    assert_eq!(left.text, "甲\r\n🌊");
    assert_eq!(right.text, "乙\n\t尾　");
    assert_eq!(right.title, "下篇");
    assert_ne!(right.id, left.id);
    assert!(left.section_id.is_some() && right.section_id.is_some());
    assert_ne!(left.section_id, right.section_id);
    drop(project);

    let mut reopened = f.open().unwrap();
    let merge_id = command();
    let merge = reopened
        .edit_chapters(doc, 3, &right.id, &ChapterAction::Merge, &merge_id)
        .unwrap();
    assert_eq!(merge.selected_id, root.id);
    drop(reopened);

    let persisted = f.open().unwrap().current_work(doc).unwrap();
    assert_eq!(persisted.revision, 4);
    let [joined, archived] = persisted.chapters.as_slice() else {
        panic!("merge must retain both items")
    };
    assert!(!joined.archived && archived.archived);
    assert_eq!(joined.id, left.id);
    assert_eq!(joined.section_id, left.section_id);
    assert_eq!(joined.title, left.title);
    assert_eq!(joined.text, ORIGINAL);
    assert_eq!(archived.id, right.id);
    assert_eq!(archived.section_id, right.section_id);
    assert_eq!(archived.title, right.title);
    assert_eq!(archived.block_id, right.block_id);
    assert_eq!(archived.text, right.text);

    let db = f.database(OpenFlags::SQLITE_OPEN_READ_ONLY);
    let counts: (i64, i64, i64, i64) = db
        .query_row(
            "SELECT (SELECT count(*) FROM content_blocks),
                    (SELECT count(*) FROM content_block_relations),
                    (SELECT count(*) FROM command_receipts),
                    (SELECT count(*) FROM edit_operations)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(counts, (4, 4, 4, 4));
    for (chapter, revision) in [(root, 2), (left, 1), (right, 1), (joined, 1)] {
        let text: String = db
            .query_row(
                "SELECT json_extract(content_json,'$.text') FROM content_blocks
                 WHERE id=?1 AND revision=?2 AND owner_document_id=?3 AND deleted_at IS NULL",
                params![chapter.block_id, revision, doc],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(text, chapter.text);
    }
    for (source, target, kind, request) in [
        (root, left, "split_from", &split_id),
        (root, right, "split_from", &split_id),
        (left, joined, "merged_from", &merge_id),
        (right, joined, "merged_from", &merge_id),
    ] {
        let count: i64 = db
            .query_row(
                "SELECT count(*) FROM content_block_relations r
                 JOIN edit_operations o ON o.operation_group_id=r.operation_group_id
                 JOIN command_receipts c ON c.operation_id=o.id AND c.command_id=o.command_id
                 JOIN edit_sessions s ON s.id=c.session_id AND s.id=o.session_id
                 WHERE r.source_block_id=?1 AND r.target_block_id=?2 AND r.relation_type=?3
                   AND c.command_id=?4 AND s.document_id=?5 AND s.status='closed'",
                params![source.block_id, target.block_id, kind, request, doc],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1, "{kind} must belong to the recorded command");
    }
}
