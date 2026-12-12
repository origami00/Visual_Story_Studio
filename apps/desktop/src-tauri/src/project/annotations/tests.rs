use super::*;
use crate::{folder::FolderGuard, ids, manuscripts::Work, project::Project};
use serde_json::{Value, json};
use std::fs;

fn key() -> String {
    ids::new_id().unwrap()
}

struct Fixture {
    temp: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        for name in ["bindings", "试写"] {
            fs::create_dir(temp.path().join(name)).unwrap();
        }
        Self { temp }
    }

    fn project(&self, create: bool) -> Project {
        let root = self.temp.path();
        let profile = root.join("bindings");
        let dir = FolderGuard::open(&root.join("试写")).unwrap();
        if create {
            Project::create(&profile, dir, "批注合成项目").unwrap()
        } else {
            Project::open(&profile, dir, None).unwrap()
        }
    }
}

fn request(work: &Work, action: Value) -> Change {
    serde_json::from_value(json!({
        "commandId":key(), "workId":work.id, "documentId":work.document_id,
        "expectedRevision":work.revision, "action":action
    }))
    .unwrap()
}

fn note(work: &Work) -> Change {
    request(
        work,
        json!({
            "op":"create", "kind":"author_note", "body":"留意潮汐",
            "target":{"chapterId":work.chapters[0].id,"start":4,"quote":"回声"}
        }),
    )
}

#[test]
fn persists_the_exact_context_without_changing_prose_history_or_bypassing_schema_verification() {
    let f = Fixture::new();
    let mut p = f.project(true);
    let w = p.create_work("海", &key()).unwrap();
    let id = &w.chapters[0].id;
    p.save_chapter(&w.document_id, id, 1, "🌊甲\r\n回声\r落潮", &key())
        .unwrap();
    let w = p.current_work(&w.document_id).unwrap();
    let history_len = p.history_list(&w.document_id, id).unwrap().len();
    let registered = install(&mut p);
    let receipt = p.annotate(&note(&w)).unwrap();
    let notes = p.annotations(&w.id, &w.document_id, w.revision).unwrap();
    assert_eq!(notes.len(), 1);
    let row = &notes[0];
    assert_eq!(row.id, receipt.id);
    assert_eq!(row.body, "留意潮汐");
    assert_eq!(row.quote, "回声");
    assert_eq!(row.start, Some(4));
    assert_eq!(p.current_work(&w.document_id).unwrap().chapters, w.chapters);
    assert_eq!(
        p.history_list(&w.document_id, id).unwrap().len(),
        history_len
    );
    let project = p.id().to_owned();
    drop(p);
    if registered {
        let p = f.project(false);
        assert_eq!(json!(list(&p, &w)), json!(notes));
        assert_eq!(
            p.history_list(&w.document_id, id).unwrap().len(),
            history_len
        );
    } else {
        // A fragment is NOT a registered migration. The production verifier
        // must reject the modified 004 schema. Check durability read-only.
        let root = f.temp.path();
        let error = Project::open(
            &root.join("bindings"),
            FolderGuard::open(&root.join("试写")).unwrap(),
            None,
        )
        .err()
        .expect("the old runner must reject unregistered DDL");
        assert!(error.contains("MIGRATION_SCHEMA_MISMATCH"), "{error}");
        let db = Connection::open_with_flags(
            root.join("试写/data/project.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let stored = storage::read(&db, &project, &w.document_id, None, None).unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].id, receipt.id);
        assert_eq!(stored[0].body, "留意潮汐");
        let disk = manuscripts::get(&db, &project, &w.document_id).unwrap();
        assert_eq!(disk.chapters, w.chapters);
        assert!(stored[0].anchor.matches(&disk.chapters[0]));
    }
}

// Only a disposable test database gets the unnumbered fragment. Once registered
// by the desktop runner this fixture also works with an already-migrated project.
fn install(p: &mut Project) -> bool {
    let tx = p.db.transaction().unwrap();
    let table: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='comments')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    if !table {
        tx.execute_batch(include_str!("annotations.sql")).unwrap();
    }
    assert!(
        !tx.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
    tx.commit().unwrap();
    table
}

fn prepared(text: &str) -> (Fixture, Project, Work) {
    let f = Fixture::new();
    let mut p = f.project(true);
    let w = p.create_work("海", &key()).unwrap();
    let id = &w.chapters[0].id;
    p.save_chapter(&w.document_id, id, 1, text, &key()).unwrap();
    install(&mut p);
    let w = p.current_work(&w.document_id).unwrap();
    (f, p, w)
}

fn list(p: &Project, w: &Work) -> Vec<Annotation> {
    p.annotations(&w.id, &w.document_id, w.revision).unwrap()
}

#[test]
fn retries_return_the_first_receipt_and_older_changes_cannot_overwrite_a_newer_note() {
    let (_f, mut p, w) = prepared("🌊甲\r\n回声");
    let mut req = note(&w);
    let first = p.annotate(&req).unwrap();
    assert_eq!(p.annotate(&req).unwrap(), first);
    assert_eq!(list(&p, &w).len(), 1);
    if let Action::Create { body, .. } = &mut req.action {
        body.push('。');
    }
    assert_eq!(p.annotate(&req).unwrap_err(), "IDEMPOTENCY_KEY_REUSED");
    let edit = request(
        &w,
        json!({"op":"edit","id":first.id,"version":1,"body":"保留原文"}),
    );
    assert_eq!(p.annotate(&edit).unwrap().version, 2);
    let stale = request(
        &w,
        json!({"op":"edit","id":first.id,"version":1,"body":"旧修改"}),
    );
    assert_eq!(p.annotate(&stale).unwrap_err(), CHANGED);
    assert_eq!(list(&p, &w)[0].body, "保留原文");
    assert_eq!(p.annotate(&edit).unwrap().version, 2);
    for (version, status) in [(2, "resolved"), (3, "dismissed"), (4, "open")] {
        let change = request(
            &w,
            json!({"op":"setStatus","id":first.id,"version":version,"status":status}),
        );
        assert_eq!(p.annotate(&change).unwrap().version, version + 1);
        assert_eq!(json!(list(&p, &w)[0].status), status);
    }
}

#[test]
fn wrong_work_stale_revision_missing_placement_or_wrong_quote_cannot_create_a_mark() {
    let (_f, mut p, w) = prepared("🌊甲\n回声");
    let other = p.create_work("远海", &key()).unwrap();
    let mut req = note(&w);
    req.work_id = other.id.clone();
    assert_eq!(p.annotate(&req).unwrap_err(), DENIED);
    assert!(
        p.annotations(&other.id, &w.document_id, w.revision)
            .is_err()
    );
    let mut req = note(&w);
    req.expected_revision -= 1;
    assert_eq!(p.annotate(&req).unwrap_err(), CONFLICT);
    for (chapter, start, quote) in [
        (&other.chapters[0].id, 4, "回声"),
        (&w.chapters[0].id, 4, "回音"),
        (&w.chapters[0].id, 1, "甲"),
        (&w.chapters[0].id, 4, " "),
    ] {
        let req = request(
            &w,
            json!({"op":"create","kind":"bookmark","body":"",
            "target":{"chapterId":chapter,"start":start,"quote":quote}}),
        );
        assert!(p.annotate(&req).is_err());
    }
    assert!(list(&p, &w).is_empty());
    assert!(list(&p, &other).is_empty());
}

#[test]
fn pending_recovery_blocks_writes_but_still_permits_reading_saved_notes() {
    let (_f, mut p, w) = prepared("🌊甲\r\n回声");
    let receipt = p.annotate(&note(&w)).unwrap();
    p.stage_checkpoint(save::Edit {
        document: &w.document_id,
        chapter: Some(&w.chapters[0].id),
        expected: w.revision,
        text: "尚未恢复",
        command: &key(),
    })
    .unwrap();
    assert_eq!(p.annotate(&note(&w)).unwrap_err(), DRAFT);
    assert_eq!(list(&p, &w)[0].id, receipt.id);
    assert_eq!(p.view().unwrap().drafts[0].text, "尚未恢复");
}

#[test]
fn note_anchor_and_receipt_rollback_as_one_transaction_and_retry_is_safe() {
    let (_f, mut p, w) = prepared("🌊甲\r\n回声");
    let req = note(&w);
    p.db.execute_batch(
        "CREATE TEMP TRIGGER simulated_failure BEFORE INSERT ON edit_operations
        WHEN NEW.operation_type='annotation.change' BEGIN SELECT RAISE(ABORT,'failure'); END;",
    )
    .unwrap();
    assert_eq!(p.annotate(&req).unwrap_err(), "MIGRATION_SQL_FAILED");
    assert!(list(&p, &w).is_empty());
    p.db.execute_batch("DROP TRIGGER simulated_failure")
        .unwrap();
    let id = p.annotate(&req).unwrap().id;
    assert_eq!(list(&p, &w)[0].id, id);
    assert!(
        !p.db
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
    assert_eq!(
        p.db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
}

#[test]
fn unique_context_follows_edits_but_repeated_or_missing_context_requires_explicit_reattachment() {
    let (_f, mut p, w) = prepared("🌊甲\r\n回声\r退潮");
    let id = &w.chapters[0].id;
    let first = p.annotate(&note(&w)).unwrap();
    p.save_chapter(
        &w.document_id,
        id,
        w.revision,
        "序\n🌊甲\r\n回声\r退潮",
        &key(),
    )
    .unwrap();
    let moved = p.current_work(&w.document_id).unwrap();
    let row = &list(&p, &moved)[0];
    assert_eq!(row.start, Some(6));
    let repeated = "序\n🌊甲\n回声\n退潮\n序\n🌊甲\n回声\n退潮";
    p.save_chapter(&w.document_id, id, moved.revision, repeated, &key())
        .unwrap();
    let w = p.current_work(&w.document_id).unwrap();
    let row = &list(&p, &w)[0];
    assert_eq!(row.start, None);
    assert_eq!(row.body, "留意潮汐");
    assert_eq!(row.quote, "回声");
    let relink = request(
        &w,
        json!({"op":"reattach","id":first.id,"version":row.version,
        "target":{"chapterId":id,"start":9,"quote":"退潮"}}),
    );
    p.annotate(&relink).unwrap();
    assert_eq!(list(&p, &w)[0].start, Some(9));
    p.save_chapter(
        &w.document_id,
        id,
        w.revision,
        "序\n🌊甲\n回声\n涨潮",
        &key(),
    )
    .unwrap();
    let next = p.current_work(&w.document_id).unwrap();
    let row = &list(&p, &next)[0];
    assert_eq!(row.start, None);
    assert_eq!(row.quote, "退潮");
}

#[test]
fn split_merge_and_archive_follow_verified_lineage_not_chapter_titles() {
    use crate::chapters::ChapterAction::{Archive, Merge, Restore, Split};
    let (_f, mut p, w) = prepared("🌊甲\n回声\n尾");
    p.annotate(&note(&w)).unwrap();
    let left = &w.chapters[0].id;
    let cut = p
        .edit_chapters(
            &w.document_id,
            w.revision,
            left,
            &Split {
                title: "第一章".into(),
                offset: 4,
            },
            &key(),
        )
        .unwrap();
    let right = &cut.selected_id;
    let row = &list(&p, &cut.work)[0];
    assert_eq!(&row.chapter_id, right);
    assert_eq!(row.start, Some(0));
    let archived = p
        .edit_chapters(&w.document_id, cut.work.revision, right, &Archive, &key())
        .unwrap();
    let row = &list(&p, &archived.work)[0];
    assert!(row.archived && row.start.is_none());
    let restored = p
        .edit_chapters(
            &w.document_id,
            archived.work.revision,
            right,
            &Restore,
            &key(),
        )
        .unwrap();
    assert_eq!(list(&p, &restored.work)[0].start, Some(0));
    let merged = p
        .edit_chapters(
            &w.document_id,
            restored.work.revision,
            right,
            &Merge,
            &key(),
        )
        .unwrap();
    let row = &list(&p, &merged.work)[0];
    assert_eq!(&row.chapter_id, left);
    assert_eq!(row.start, Some(4));
    assert_eq!(merged.work.chapters[0].text, "🌊甲\n回声\n尾");
}

#[test]
fn migrating_an_existing_project_is_atomic_and_cannot_cross_link_two_documents() {
    let f = Fixture::new();
    let mut p = f.project(true);
    let left = p.create_work("白昼", &key()).unwrap();
    let right = p.create_work("深夜", &key()).unwrap();
    let id = &left.chapters[0].id;
    p.save_chapter(&left.document_id, id, 1, "🌊甲\n回声", &key())
        .unwrap();
    let w = p.current_work(&left.document_id).unwrap();
    let old: bool =
        p.db.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='comments')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    if old {
        assert!(p.annotate(&note(&w)).is_err());
        let tx = p.db.transaction().unwrap();
        tx.execute_batch(include_str!("annotations.sql")).unwrap();
        assert!(tx.execute_batch("CREATE TABLE comments(id)").is_err());
        tx.rollback().unwrap();
        drop(p);
        p = f.project(false);
        let count: i64 =
            p.db.query_row(
                "SELECT count(*) FROM sqlite_schema WHERE name IN ('comments','content_anchors')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
        assert_eq!(p.current_work(&w.document_id).unwrap().chapters, w.chapters);
    }
    install(&mut p);
    let receipt = p.annotate(&note(&w)).unwrap();
    for (query, key) in [
        ("UPDATE comments SET work_id=?1 WHERE id=?2", &right.id),
        (
            "UPDATE comments SET target_entity_id=?1 WHERE id=?2",
            &right.document_id,
        ),
        (
            "UPDATE content_anchors SET document_item_id=?1 WHERE comment_id=?2",
            &right.chapters[0].id,
        ),
        (
            "UPDATE content_anchors SET content_block_id=?1 WHERE comment_id=?2",
            &right.chapters[0].block_id,
        ),
    ] {
        let err = p.db.execute(query, [key, &receipt.id]).unwrap_err();
        assert_eq!(
            err.sqlite_error_code(),
            Some(rusqlite::ErrorCode::ConstraintViolation)
        );
    }
    assert_eq!(list(&p, &w)[0].id, receipt.id);
    assert!(list(&p, &right).is_empty());
    assert_eq!(p.current_work(&w.document_id).unwrap().chapters, w.chapters);
}

#[test]
fn author_protection_and_wire_format_prevent_mutations_under_someone_elses_identity() {
    let (_f, mut p, w) = prepared("🌊甲\n回声");
    let receipt = p.annotate(&note(&w)).unwrap();
    let mut untrusted = json!(note(&w));
    untrusted["authorId"] = json!(key());
    assert!(serde_json::from_value::<Change>(untrusted).is_err());
    p.binding.actor = key();
    let row = &list(&p, &w)[0];
    assert!(row.read_only);
    let edit = request(
        &w,
        json!({"op":"edit","id":receipt.id,"version":1,"body":"他人改动"}),
    );
    assert_eq!(p.annotate(&edit).unwrap_err(), DENIED);
    assert_eq!(list(&p, &w)[0].body, "留意潮汐");
}

#[test]
fn ranges_crossing_a_cut_keep_the_original_quote_instead_of_following_a_half() {
    let (_f, mut p, w) = prepared("🌊甲\r\n回声\n结尾");
    let left = &w.chapters[0].id;
    p.annotate(&note(&w)).unwrap();
    let result = p
        .edit_chapters(
            &w.document_id,
            w.revision,
            left,
            &crate::chapters::ChapterAction::Split {
                title: "尾声".into(),
                offset: 5,
            },
            &key(),
        )
        .unwrap();
    let record = &list(&p, &result.work)[0];
    assert_eq!(record.start, None);
    assert_eq!(record.quote, "回声");
    assert_eq!(record.body, "留意潮汐");
    assert_eq!(record.version, 2);
    let restored = p.current_work(&w.document_id).unwrap();
    assert_eq!(restored.chapters[0].text, "🌊甲\r\n回");
    assert_eq!(restored.chapters[1].text, "声\n结尾");
}

#[test]
fn nearby_typing_follows_only_a_verified_unchanged_unique_range() {
    let (_f, mut p, w) = prepared("🌊甲\r\n回声\r落潮");
    p.annotate(&note(&w)).unwrap();
    let id = &w.chapters[0].id;
    // Add characters directly before the quote, then immediately after it.
    let rev = p
        .save_chapter(
            &w.document_id,
            id,
            w.revision,
            "🌊甲\r\n听到回声\r落潮",
            &key(),
        )
        .unwrap();
    let first = p.annotations(&w.id, &w.document_id, rev).unwrap();
    assert_eq!(first[0].start, Some(6));
    let rev = p
        .save_chapter(&w.document_id, id, rev, "🌊甲\r\n听到回声了\r落潮", &key())
        .unwrap();
    assert_eq!(
        p.annotations(&w.id, &w.document_id, rev).unwrap()[0].start,
        Some(6)
    );
    let rev = p
        .save_chapter(&w.document_id, id, rev, "🌊甲\r\n听到了\r落潮", &key())
        .unwrap();
    assert_eq!(
        p.annotations(&w.id, &w.document_id, rev).unwrap()[0].start,
        None
    );
}

#[test]
fn bookmark_roundtrips_through_split_then_undo_and_redo_without_hiding_the_structure_candidate() {
    let (_f, mut p, w) = prepared("🌊甲\r\n回声\r落潮");
    let mut req = note(&w);
    if let Action::Create { kind, body, .. } = &mut req.action {
        *kind = Kind::Bookmark;
        body.clear();
    }
    let mark = p.annotate(&req).unwrap();
    let left = &w.chapters[0].id;
    let cut = p
        .edit_chapters(
            &w.document_id,
            w.revision,
            left,
            &crate::chapters::ChapterAction::Split {
                title: "海".into(),
                offset: 4,
            },
            &key(),
        )
        .unwrap();
    let moved = &list(&p, &cut.work)[0];
    assert_eq!(moved.kind, Kind::Bookmark);
    assert_eq!(moved.chapter_id, cut.selected_id);
    assert_eq!(moved.start, Some(0));
    let edit = request(
        &cut.work,
        json!({"op":"edit","id":mark.id,"version":moved.version,"body":"潮位"}),
    );
    p.annotate(&edit).unwrap();
    let undo = p.undo_candidate(&w.document_id).unwrap().unwrap();
    let merged = p
        .undo_structure(
            &w.document_id,
            cut.work.revision,
            &undo.operation_id,
            &key(),
        )
        .unwrap();
    let original = &list(&p, &merged.work)[0];
    assert_eq!(original.chapter_id, *left);
    assert_eq!(original.start, Some(4));
    assert_eq!(original.body, "潮位");
    let redo = p.undo_candidate(&w.document_id).unwrap().unwrap();
    let split = p
        .undo_structure(
            &w.document_id,
            merged.work.revision,
            &redo.operation_id,
            &key(),
        )
        .unwrap();
    let row = &list(&p, &split.work)[0];
    assert_eq!(row.chapter_id, cut.selected_id);
    assert_eq!(row.start, Some(0));
    assert_eq!(row.id, mark.id);
}
