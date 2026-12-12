//! Synthetic, on-disk acceptance checks for the single structural undo/redo slot.
//! The parent module owns the Windows fixture; no real creative project is used.
use super::*;
use crate::{chapters::ChapterAction, manuscripts::Chapter, structure_undo::Candidate};
use rusqlite::{params, types::Value};

fn create(title: &str) -> ChapterAction {
    ChapterAction::Create {
        title: title.into(),
    }
}

fn rename(title: &str) -> ChapterAction {
    ChapterAction::Rename {
        title: title.into(),
    }
}

fn edit(project: &mut Project, doc: &str, id: &str, action: ChapterAction) -> Work {
    let before = project.current_work(doc).unwrap();
    let result = project
        .edit_chapters(doc, before.revision, id, &action, &command())
        .unwrap();
    assert_eq!(result.work.revision, before.revision + 1);
    assert_eq!(result.work.document_id, doc);
    assert!(
        result
            .work
            .chapters
            .iter()
            .any(|c| c.id == result.selected_id && !c.archived)
    );
    result.work
}

fn candidate(project: &Project, doc: &str, redo: bool, name: &str) -> Candidate {
    let candidate = project
        .undo_candidate(doc)
        .unwrap()
        .expect("a reversible structural command");
    assert!(ids::valid_id(&candidate.operation_id));
    assert!(ids::valid_id(&candidate.chapter_id));
    assert_eq!(candidate.redo, redo);
    assert_eq!(candidate.name, name);
    candidate
}

fn toggle(project: &mut Project, doc: &str, redo: bool, name: &str) -> Work {
    let before = project.current_work(doc).unwrap();
    let target = candidate(project, doc, redo, name);
    let key = command();
    let result = project
        .undo_structure(doc, before.revision, &target.operation_id, &key)
        .unwrap();
    assert_eq!(result.work.revision, before.revision + 1);
    assert!(
        result
            .work
            .chapters
            .iter()
            .any(|c| c.id == result.selected_id && !c.archived)
    );
    let replay = project
        .undo_structure(doc, before.revision, &target.operation_id, &key)
        .unwrap();
    assert_eq!(replay.selected_id, result.selected_id);
    assert_eq!(replay.work.revision, result.work.revision);
    assert_eq!(replay.work.chapters, result.work.chapters);
    let next = candidate(project, doc, !redo, name);
    assert_ne!(
        next.operation_id, target.operation_id,
        "each compensation is a new event"
    );
    result.work
}

fn chapter<'a>(work: &'a Work, id: &str) -> &'a Chapter {
    work.chapters
        .iter()
        .find(|c| c.id == id)
        .expect("stable chapter identity")
}

fn same_chapters(actual: &Work, expected: &Work, same_blocks: bool) {
    assert_eq!(actual.id, expected.id);
    assert_eq!(actual.document_id, expected.document_id);
    assert_eq!(actual.title, expected.title);
    assert_eq!(actual.chapters.len(), expected.chapters.len());
    for (actual, expected) in actual.chapters.iter().zip(&expected.chapters) {
        assert_eq!(actual.id, expected.id);
        assert_eq!(actual.section_id, expected.section_id);
        assert_eq!(actual.title, expected.title);
        assert_eq!(actual.archived, expected.archived);
        assert_eq!(actual.text.as_bytes(), expected.text.as_bytes());
        if same_blocks {
            assert_eq!(actual.block_id, expected.block_id);
            assert_eq!(actual.block_revision, expected.block_revision);
        }
    }
}

type Rows = Vec<Vec<Value>>;

fn rows(db: &Connection, table: &str) -> Rows {
    // Table names below are constants. Include every column, especially timestamps,
    // revisions, history payloads and deleted_at, when checking transaction rollback.
    let mut statement = db.prepare(&format!("SELECT * FROM {table}")).unwrap();
    let columns = statement.column_count();
    let mut result = statement
        .query_map([], |row| {
            (0..columns).map(|i| row.get::<_, Value>(i)).collect()
        })
        .unwrap()
        .collect::<rusqlite::Result<Rows>>()
        .unwrap();
    result.sort_by_key(|row| format!("{row:?}"));
    result
}

fn database_state(f: &Fixture) -> Vec<(&'static str, Rows)> {
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_ONLY);
    [
        "works",
        "documents",
        "document_sections",
        "document_items",
        "content_blocks",
        "content_block_relations",
        "revisions",
        "save_checkpoints",
        "edit_sessions",
        "edit_operations",
        "command_receipts",
    ]
    .into_iter()
    .map(|table| (table, rows(&db, table)))
    .collect()
}

fn retained_blocks(f: &Fixture) -> Rows {
    rows(
        &f.database(OpenFlags::SQLITE_OPEN_READ_ONLY),
        "content_blocks",
    )
}

fn assert_retained(f: &Fixture, earlier: &Rows) {
    let current = retained_blocks(f);
    for row in earlier {
        assert!(
            current.contains(row),
            "a retained source block was mutated or removed: {row:?}"
        );
    }
}

fn history_count(f: &Fixture, expected: i64) {
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_ONLY);
    let valid: bool = db
        .query_row(
            "SELECT (SELECT count(*) FROM edit_sessions)=?1
             AND (SELECT count(*) FROM edit_operations)=?1
             AND (SELECT count(*) FROM command_receipts)=?1
             AND (SELECT count(*) FROM command_receipts r
                  JOIN edit_operations o ON o.id=r.operation_id AND o.command_id=r.command_id
                    AND o.operation_group_id=r.operation_group_id
                    AND o.transaction_id=r.transaction_id
                  JOIN edit_sessions s ON s.id=r.session_id AND s.id=o.session_id
                  WHERE s.status='closed' AND s.document_id=o.target_id
                    AND r.environment_id='development')=?1-1",
            [expected],
            |row| row.get(0),
        )
        .unwrap();
    assert!(
        valid,
        "every structural command must have one closed, linked history entry"
    );
}

fn relation_count(f: &Fixture) -> i64 {
    f.database(OpenFlags::SQLITE_OPEN_READ_ONLY)
        .query_row("SELECT count(*) FROM content_block_relations", [], |row| {
            row.get(0)
        })
        .unwrap()
}

fn relation(f: &Fixture, source: &str, target: &str, kind: &str) {
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_ONLY);
    let count: i64 = db
        .query_row(
            "SELECT count(*) FROM content_block_relations r
         JOIN content_blocks a ON a.id=r.source_block_id
         JOIN content_blocks b ON b.id=r.target_block_id
         JOIN edit_operations o ON o.operation_group_id=r.operation_group_id
         WHERE r.source_block_id=?1 AND r.target_block_id=?2 AND r.relation_type=?3
           AND a.owner_document_id=b.owner_document_id
           AND a.origin_document_id=b.origin_document_id AND o.target_id=b.owner_document_id",
            params![source, target, kind],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        count, 1,
        "exactly one same-document {kind} edge {source} -> {target}"
    );
}

#[test]
fn create_round_trips_archive_the_same_new_item_without_dematerializing_the_first_section() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("新建往返", &command()).unwrap();
    let doc = &work.document_id;
    let a = &work.chapters[0].id;
    let text = "　原稿\r\n🎬\r尾\t ";
    project.save_chapter(doc, a, 1, text, &command()).unwrap();
    assert!(project.undo_candidate(doc).unwrap().is_none());
    let original = project.current_work(doc).unwrap();
    assert!(!original.sectioned);
    let created = edit(&mut project, doc, a, create("同名"));
    let b = created.chapters[1].id.clone();
    assert_eq!(candidate(&project, doc, false, "新建章节").chapter_id, *a);
    let blocks = retained_blocks(&f);

    for _ in 0..2 {
        let undone = toggle(&mut project, doc, false, "新建章节");
        assert!(undone.sectioned);
        assert_eq!(undone.chapters.len(), 2);
        assert!(chapter(&undone, &b).archived);
        assert_eq!(chapter(&undone, a).text.as_bytes(), text.as_bytes());
        assert_eq!(chapter(&undone, a).block_id, original.chapters[0].block_id);
        assert_eq!(
            chapter(&undone, a).section_id,
            created.chapters[0].section_id
        );
        let redone = toggle(&mut project, doc, true, "新建章节");
        same_chapters(&redone, &created, true);
        assert_retained(&f, &blocks);
    }
    assert_eq!(relation_count(&f), 0);
    let expected = project.current_work(doc).unwrap();
    assert_eq!(expected.revision, 7);
    history_count(&f, 7);
    drop(project);
    let reopened = f.open().unwrap();
    same_chapters(&reopened.current_work(doc).unwrap(), &expected, true);
    candidate(&reopened, doc, false, "新建章节");
}

#[test]
fn first_rename_undo_keeps_the_original_item_body_and_new_section_identity() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("首次改名", &command()).unwrap();
    let doc = &work.document_id;
    let a = &work.chapters[0].id;
    project
        .save_chapter(doc, a, 1, "保留\r\ne\u{301}🌙　", &command())
        .unwrap();
    let original = project.current_work(doc).unwrap();
    let renamed = edit(&mut project, doc, a, rename("序章"));
    let section = renamed.chapters[0].section_id.clone();
    assert!(section.is_some());
    let undone = toggle(&mut project, doc, false, "重命名章节");
    assert!(undone.sectioned);
    assert_eq!(undone.chapters[0].id, *a);
    assert_eq!(undone.chapters[0].section_id, section);
    assert_eq!(undone.chapters[0].title, "第一章");
    assert_eq!(undone.chapters[0].block_id, original.chapters[0].block_id);
    assert_eq!(
        undone.chapters[0].block_revision,
        original.chapters[0].block_revision
    );
    assert_eq!(undone.chapters[0].text, original.chapters[0].text);
    let redone = toggle(&mut project, doc, true, "重命名章节");
    same_chapters(&redone, &renamed, true);
    history_count(&f, 5);
}

#[test]
fn rename_move_archive_and_restore_each_round_trip_with_an_archived_slot_and_duplicate_titles() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("位置往返", &command()).unwrap();
    let doc = &work.document_id;
    let a = work.chapters[0].id.clone();
    let created = edit(&mut project, doc, &a, create("同名"));
    let b = created.chapters[1].id.clone();
    let created = edit(&mut project, doc, &b, create("同名"));
    let c = created.chapters[2].id.clone();
    edit(&mut project, doc, &b, ChapterAction::Archive);
    let blocks = retained_blocks(&f);

    for (id, action, name) in [
        (&a, rename("同名"), "重命名章节"),
        (&c, ChapterAction::Move { index: 0 }, "移动章节"),
        (&a, ChapterAction::Archive, "归档章节"),
        (&a, ChapterAction::Restore, "恢复章节"),
    ] {
        let before = project.current_work(doc).unwrap();
        let after = edit(&mut project, doc, id, action);
        assert_eq!(candidate(&project, doc, false, name).chapter_id, *id);
        for _ in 0..2 {
            same_chapters(&toggle(&mut project, doc, false, name), &before, true);
            same_chapters(&toggle(&mut project, doc, true, name), &after, true);
        }
        let current = project.current_work(doc).unwrap();
        assert!(chapter(&current, &b).archived);
        assert_eq!(
            current.chapters[1].id, b,
            "moving active chapters leaves the archived slot fixed"
        );
        assert_retained(&f, &blocks);
    }
    assert_eq!(relation_count(&f), 0);
    history_count(&f, 24);
    let expected = project.current_work(doc).unwrap();
    drop(project);
    same_chapters(
        &f.open().unwrap().current_work(doc).unwrap(),
        &expected,
        true,
    );
}

#[test]
fn split_undo_redo_preserve_bytes_item_identity_and_every_original_and_compensation_block() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("拆分谱系", &command()).unwrap();
    let doc = &work.document_id;
    let a = &work.chapters[0].id;
    let left = "甲\r\n🎬";
    let right = "\r乙\ne\u{301}\0尾\t ";
    let text = format!("{left}{right}");
    project.save_chapter(doc, a, 1, &text, &command()).unwrap();
    let original = project.current_work(doc).unwrap();
    let source = &original.chapters[0].block_id;
    let initial_blocks = retained_blocks(&f);
    let split = edit(
        &mut project,
        doc,
        a,
        ChapterAction::Split {
            title: "右章".into(),
            offset: 4,
        },
    );
    let b = split.chapters[1].id.clone();
    assert_eq!(chapter(&split, a).text.as_bytes(), left.as_bytes());
    assert_eq!(chapter(&split, &b).text.as_bytes(), right.as_bytes());
    assert_ne!(chapter(&split, a).block_id, *source);
    relation(&f, source, &chapter(&split, a).block_id, "split_from");
    relation(&f, source, &chapter(&split, &b).block_id, "split_from");
    assert_eq!(relation_count(&f), 2);
    assert_retained(&f, &initial_blocks);

    let mut current = split.clone();
    for cycle in 0..2 {
        let retained = retained_blocks(&f);
        let undone = toggle(&mut project, doc, false, "拆分章节");
        assert_eq!(chapter(&undone, a).text.as_bytes(), text.as_bytes());
        assert!(chapter(&undone, &b).archived);
        assert_eq!(chapter(&undone, &b).text.as_bytes(), right.as_bytes());
        assert_eq!(
            chapter(&undone, a).section_id,
            chapter(&split, a).section_id
        );
        assert_eq!(
            chapter(&undone, &b).section_id,
            chapter(&split, &b).section_id
        );
        assert_ne!(
            chapter(&undone, a).block_id,
            *source,
            "undo makes a compensation block"
        );
        relation(
            &f,
            &chapter(&current, a).block_id,
            &chapter(&undone, a).block_id,
            "merged_from",
        );
        relation(
            &f,
            &chapter(&current, &b).block_id,
            &chapter(&undone, a).block_id,
            "merged_from",
        );
        assert_retained(&f, &retained);
        let retained = retained_blocks(&f);
        let redone = toggle(&mut project, doc, true, "拆分章节");
        same_chapters(&redone, &split, false);
        assert_ne!(chapter(&redone, a).block_id, chapter(&current, a).block_id);
        assert_ne!(
            chapter(&redone, &b).block_id,
            chapter(&current, &b).block_id
        );
        relation(
            &f,
            &chapter(&undone, a).block_id,
            &chapter(&redone, a).block_id,
            "split_from",
        );
        relation(
            &f,
            &chapter(&undone, a).block_id,
            &chapter(&redone, &b).block_id,
            "split_from",
        );
        assert_eq!(relation_count(&f), 6 + 4 * cycle);
        assert_retained(&f, &retained);
        current = redone;
    }
    assert_eq!(retained_blocks(&f).len(), 9);
    history_count(&f, 7);
    drop(project);
    let reopened = f.open().unwrap();
    same_chapters(&reopened.current_work(doc).unwrap(), &current, true);
    candidate(&reopened, doc, false, "拆分章节");
}

#[test]
fn merge_round_trips_restore_the_same_source_item_and_derive_new_blocks_without_added_newlines() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("合并谱系", &command()).unwrap();
    let doc = &work.document_id;
    let a = &work.chapters[0].id;
    let left = "左章\r\n🎬 ";
    let right = "右章\r尾\t\ne\u{301}";
    project.save_chapter(doc, a, 1, left, &command()).unwrap();
    let created = edit(&mut project, doc, a, create("右章"));
    let b = created.chapters[1].id.clone();
    project.save_chapter(doc, &b, 3, right, &command()).unwrap();
    let before = project.current_work(doc).unwrap();
    let retained = retained_blocks(&f);
    let merged = edit(&mut project, doc, &b, ChapterAction::Merge);
    assert_eq!(
        chapter(&merged, a).text.as_bytes(),
        format!("{left}{right}").as_bytes()
    );
    assert!(chapter(&merged, &b).archived);
    for id in [a.as_str(), b.as_str()] {
        relation(
            &f,
            &chapter(&before, id).block_id,
            &chapter(&merged, a).block_id,
            "merged_from",
        );
    }
    assert_retained(&f, &retained);
    let mut current = merged;
    for cycle in 0..2 {
        let retained = retained_blocks(&f);
        let undone = toggle(&mut project, doc, false, "合并章节");
        same_chapters(&undone, &before, false);
        for id in [a.as_str(), b.as_str()] {
            assert_ne!(chapter(&undone, id).block_id, chapter(&before, id).block_id);
            relation(
                &f,
                &chapter(&current, a).block_id,
                &chapter(&undone, id).block_id,
                "split_from",
            );
        }
        assert_retained(&f, &retained);
        let retained = retained_blocks(&f);
        let redone = toggle(&mut project, doc, true, "合并章节");
        assert_eq!(
            chapter(&redone, a).text.as_bytes(),
            format!("{left}{right}").as_bytes()
        );
        assert!(chapter(&redone, &b).archived);
        for id in [a.as_str(), b.as_str()] {
            assert_eq!(
                chapter(&redone, id).section_id,
                chapter(&before, id).section_id
            );
            relation(
                &f,
                &chapter(&undone, id).block_id,
                &chapter(&redone, a).block_id,
                "merged_from",
            );
        }
        assert_ne!(chapter(&redone, a).block_id, chapter(&current, a).block_id);
        assert_eq!(relation_count(&f), 6 + 4 * cycle);
        assert_retained(&f, &retained);
        current = redone;
    }
    history_count(&f, 9);
    drop(project);
    same_chapters(
        &f.open().unwrap().current_work(doc).unwrap(),
        &current,
        true,
    );
}

#[test]
fn stale_foreign_and_invalid_targets_cannot_mutate_either_work_or_consume_a_command_key() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let a = project.create_work("甲作", &command()).unwrap();
    let b = project.create_work("乙作", &command()).unwrap();
    for work in [&a, &b] {
        edit(
            &mut project,
            &work.document_id,
            &work.chapters[0].id,
            rename("同名"),
        );
    }
    let ca = candidate(&project, &a.document_id, false, "重命名章节");
    let cb = candidate(&project, &b.document_id, false, "重命名章节");
    let snapshot = database_state(&f);
    let retry = command();
    for (doc, revision, operation, error) in [
        (
            a.document_id.as_str(),
            1,
            ca.operation_id.as_str(),
            "REVISION_CONFLICT",
        ),
        (
            a.document_id.as_str(),
            2,
            cb.operation_id.as_str(),
            "REVISION_CONFLICT",
        ),
        (
            b.document_id.as_str(),
            2,
            ca.operation_id.as_str(),
            "REVISION_CONFLICT",
        ),
        (
            a.document_id.as_str(),
            0,
            ca.operation_id.as_str(),
            "COMMAND_INVALID",
        ),
        (
            a.document_id.as_str(),
            2,
            "not-an-operation-id",
            "COMMAND_INVALID",
        ),
    ] {
        assert_eq!(
            project
                .undo_structure(doc, revision, operation, &retry)
                .err()
                .as_deref(),
            Some(error)
        );
        assert_eq!(database_state(&f), snapshot);
    }
    assert_eq!(
        project
            .undo_structure(&a.document_id, 2, &ca.operation_id, "invalid-command")
            .err()
            .as_deref(),
        Some("COMMAND_INVALID")
    );
    assert_eq!(database_state(&f), snapshot);
    let accepted = project
        .undo_structure(&a.document_id, 2, &ca.operation_id, &retry)
        .unwrap();
    assert_eq!(accepted.work.revision, 3);
    assert_eq!(project.current_work(&b.document_id).unwrap().revision, 2);
    assert_eq!(
        candidate(&project, &b.document_id, false, "重命名章节").operation_id,
        cb.operation_id
    );

    let after = database_state(&f);
    assert_eq!(
        project
            .undo_structure(&a.document_id, 3, &ca.operation_id, &command())
            .err()
            .as_deref(),
        Some("REVISION_CONFLICT")
    );
    assert_eq!(database_state(&f), after);
}

#[test]
fn exact_replays_are_read_only_but_changed_inputs_and_delayed_replays_are_rejected() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let a = project.create_work("收据甲", &command()).unwrap();
    let b = project.create_work("收据乙", &command()).unwrap();
    edit(
        &mut project,
        &a.document_id,
        &a.chapters[0].id,
        rename("章名"),
    );
    edit(
        &mut project,
        &b.document_id,
        &b.chapters[0].id,
        rename("章名"),
    );
    let doc = &a.document_id;
    let target = candidate(&project, doc, false, "重命名章节");
    let key = command();
    let undone = project
        .undo_structure(doc, 2, &target.operation_id, &key)
        .unwrap();
    let snapshot = database_state(&f);
    let replay = project
        .undo_structure(doc, 2, &target.operation_id, &key)
        .unwrap();
    assert_eq!(replay.work.chapters, undone.work.chapters);
    assert_eq!(replay.selected_id, undone.selected_id);
    assert_eq!(database_state(&f), snapshot);
    let other = command();
    for (document, revision, operation) in [
        (doc.as_str(), 3, target.operation_id.as_str()),
        (doc.as_str(), 2, other.as_str()),
        (b.document_id.as_str(), 2, target.operation_id.as_str()),
    ] {
        assert_eq!(
            project
                .undo_structure(document, revision, operation, &key)
                .err()
                .as_deref(),
            Some("IDEMPOTENCY_KEY_REUSED")
        );
        assert_eq!(database_state(&f), snapshot);
    }
    drop(project);
    let mut reopened = f.open().unwrap();
    let replay = reopened
        .undo_structure(doc, 2, &target.operation_id, &key)
        .unwrap();
    assert_eq!(replay.work.revision, 3);
    assert_eq!(database_state(&f), snapshot);
    toggle(&mut reopened, doc, true, "重命名章节");
    let newer = database_state(&f);
    assert_eq!(
        reopened
            .undo_structure(doc, 2, &target.operation_id, &key)
            .err()
            .as_deref(),
        Some("REVISION_CONFLICT")
    );
    assert_eq!(database_state(&f), newer);
    // Returning to identical chapter text/title still cannot make an older event current.
    toggle(&mut reopened, doc, false, "重命名章节");
    let newer = database_state(&f);
    assert_eq!(
        reopened
            .undo_structure(doc, 2, &target.operation_id, &key)
            .err()
            .as_deref(),
        Some("REVISION_CONFLICT")
    );
    assert_eq!(database_state(&f), newer);
}

#[test]
fn a_body_save_invalidates_both_undo_and_redo_and_a_new_structure_does_not_expose_older_edits() {
    for (redo, text) in [
        (false, "正文新稿\r\n不得被结构撤销覆盖🎬　"),
        (true, "正文新稿\r\n不得被结构撤销覆盖🎬　"),
        (false, ""),
        (true, ""),
    ] {
        let f = Fixture::new();
        let mut project = f.create().unwrap();
        let work = project.create_work("正文介入", &command()).unwrap();
        let doc = &work.document_id;
        let a = &work.chapters[0].id;
        edit(&mut project, doc, a, rename("前次章名"));
        let older = candidate(&project, doc, false, "重命名章节");
        if redo {
            toggle(&mut project, doc, false, "重命名章节");
        }
        let blocked = candidate(&project, doc, redo, "重命名章节");
        let revision = project.current_work(doc).unwrap().revision;
        // Even a same-text save is a new edit event and closes the undo slot.
        project
            .save_chapter(doc, a, revision, text, &command())
            .unwrap();
        assert!(project.undo_candidate(doc).unwrap().is_none());
        let snapshot = database_state(&f);
        assert_eq!(
            project
                .undo_structure(doc, revision + 1, &blocked.operation_id, &command())
                .err()
                .as_deref(),
            Some("REVISION_CONFLICT")
        );
        assert_eq!(database_state(&f), snapshot);
        let new_structure = edit(&mut project, doc, a, rename("最新章名"));
        let newest = candidate(&project, doc, false, "重命名章节");
        assert_ne!(newest.operation_id, older.operation_id);
        let snapshot = database_state(&f);
        assert_eq!(
            project
                .undo_structure(doc, new_structure.revision, &older.operation_id, &command())
                .err()
                .as_deref(),
            Some("REVISION_CONFLICT")
        );
        assert_eq!(database_state(&f), snapshot);
        let undone = toggle(&mut project, doc, false, "重命名章节");
        assert_eq!(chapter(&undone, a).text.as_bytes(), text.as_bytes());
        assert_eq!(
            candidate(&project, doc, true, "重命名章节").name,
            "重命名章节"
        );
        drop(project);
        assert_eq!(
            chapter(&f.open().unwrap().current_work(doc).unwrap(), a)
                .text
                .as_bytes(),
            text.as_bytes()
        );
    }
}

#[test]
fn equal_timestamps_still_select_the_latest_document_revision_and_never_expose_an_older_undo() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("同刻命令", &command()).unwrap();
    let doc = &work.document_id;
    let a = &work.chapters[0].id;
    assert!(project.undo_candidate(doc).unwrap().is_none());
    // Structural writes use max(now, document.updated_at). Pin that floor in the
    // future to produce a deterministic tie rather than hoping two calls run fast.
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
    let tied_time = ids::now_ms() + 86_400_000;
    assert_eq!(
        db.execute(
            "UPDATE documents SET updated_at=?1 WHERE id=?2",
            params![tied_time, doc]
        )
        .unwrap(),
        1
    );
    let first_key = command();
    let second_key = command();
    project
        .edit_chapters(doc, 1, a, &rename("前一章名"), &first_key)
        .unwrap();
    project
        .edit_chapters(doc, 2, a, &rename("最新章名"), &second_key)
        .unwrap();
    let (first_id, second_id, same_time): (String, String, bool) = db
        .query_row(
            "SELECT a.operation_id,b.operation_id,a.completed_at=b.completed_at
         FROM command_receipts a JOIN command_receipts b
         WHERE a.command_id=?1 AND b.command_id=?2",
            params![first_key, second_key],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert!(same_time);
    assert_eq!(
        candidate(&project, doc, false, "重命名章节").operation_id,
        second_id
    );
    let snapshot = database_state(&f);
    assert_eq!(
        project
            .undo_structure(doc, 3, &first_id, &command())
            .err()
            .as_deref(),
        Some("REVISION_CONFLICT")
    );
    assert_eq!(database_state(&f), snapshot);
    let undone = toggle(&mut project, doc, false, "重命名章节");
    assert_eq!(chapter(&undone, a).title, "前一章名");
    let snapshot = database_state(&f);
    assert_eq!(
        project
            .undo_structure(doc, 4, &first_id, &command())
            .err()
            .as_deref(),
        Some("REVISION_CONFLICT")
    );
    assert_eq!(database_state(&f), snapshot);
    assert_eq!(
        toggle(&mut project, doc, true, "重命名章节").chapters[0].title,
        "最新章名"
    );
}

#[test]
fn failures_at_each_compensation_stage_roll_back_all_rows_and_retry_after_reopen() {
    let stages = [
        "AFTER INSERT ON content_blocks",
        "AFTER INSERT ON content_block_relations",
        "AFTER UPDATE ON document_items",
        "AFTER UPDATE ON document_sections",
        "AFTER UPDATE ON documents",
        "AFTER UPDATE ON works",
        "AFTER INSERT ON edit_sessions",
        "AFTER INSERT ON command_receipts",
        "AFTER INSERT ON edit_operations",
        "AFTER UPDATE ON edit_sessions WHEN NEW.status='closed'",
    ];
    for redo in [false, true] {
        for stage in stages {
            let f = Fixture::new();
            let mut project = f.create().unwrap();
            let work = project.create_work("故障回滚", &command()).unwrap();
            let doc = &work.document_id;
            let a = &work.chapters[0].id;
            project
                .save_chapter(doc, a, 1, "甲\r\n🎬乙\r尾", &command())
                .unwrap();
            edit(
                &mut project,
                doc,
                a,
                ChapterAction::Split {
                    title: "右章".into(),
                    offset: 2,
                },
            );
            if redo {
                toggle(&mut project, doc, false, "拆分章节");
            }
            let before = project.current_work(doc).unwrap();
            let target = candidate(&project, doc, redo, "拆分章节");
            let key = command();
            let db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
            db.execute_batch(&format!(
                "CREATE TRIGGER test_abort_compensation {stage}
                 BEGIN SELECT RAISE(ABORT, 'synthetic compensation failure'); END;"
            ))
            .unwrap();
            let snapshot = database_state(&f);
            assert_eq!(
                project
                    .undo_structure(doc, before.revision, &target.operation_id, &key)
                    .err()
                    .as_deref(),
                Some("MIGRATION_SQL_FAILED"),
                "redo={redo}; {stage}"
            );
            assert_eq!(database_state(&f), snapshot, "redo={redo}; {stage}");
            same_chapters(&project.current_work(doc).unwrap(), &before, true);
            assert_eq!(
                candidate(&project, doc, redo, "拆分章节").operation_id,
                target.operation_id
            );
            drop(project);
            // The real open path rejects an unexpected trigger. Remove only
            // our fault injector, then reopen against the original schema.
            assert!(
                f.open()
                    .err()
                    .is_some_and(|e| e.contains("MIGRATION_SCHEMA_MISMATCH"))
            );
            assert_eq!(database_state(&f), snapshot);
            db.execute_batch("DROP TRIGGER test_abort_compensation")
                .unwrap();
            let mut reopened = f.open().unwrap();
            same_chapters(&reopened.current_work(doc).unwrap(), &before, true);
            assert_eq!(database_state(&f), snapshot);
            assert_eq!(
                candidate(&reopened, doc, redo, "拆分章节").operation_id,
                target.operation_id
            );
            let retried = reopened
                .undo_structure(doc, before.revision, &target.operation_id, &key)
                .unwrap();
            assert_eq!(retried.work.revision, before.revision + 1);
            candidate(&reopened, doc, !redo, "拆分章节");
            drop(reopened);
            same_chapters(
                &f.open().unwrap().current_work(doc).unwrap(),
                &retried.work,
                true,
            );
        }
    }
}
