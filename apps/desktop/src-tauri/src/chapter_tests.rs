//! Exercise chapter commands through the same on-disk project as the writing tests.
use super::*;
use crate::chapters::ChapterAction;
use ChapterAction::{Archive, Move, Restore};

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

fn edit(
    project: &mut Project,
    doc: &str,
    revision: i64,
    id: &str,
    action: ChapterAction,
) -> String {
    let result = project
        .edit_chapters(doc, revision, id, &action, &command())
        .unwrap();
    assert_eq!(result.work.document_id, doc);
    assert_eq!(result.work.revision, revision + 1);
    assert!(
        result
            .work
            .chapters
            .iter()
            .any(|chapter| chapter.id == result.selected_id && !chapter.archived)
    );
    result.selected_id
}

fn check_chapters(
    project: &Project,
    original: &Work,
    revision: i64,
    expected: &[(&str, &str, bool, &str)],
) {
    let view = project.view().unwrap();
    let work = view.works.iter().find(|w| w.id == original.id).unwrap();
    assert_eq!(work.document_id, original.document_id);
    assert_eq!(work.title, original.title);
    assert_eq!(work.revision, revision);
    assert_eq!(work.chapters.len(), expected.len());
    for (chapter, &(id, title, archived, text)) in work.chapters.iter().zip(expected) {
        assert_eq!(chapter.id, id);
        assert_eq!(chapter.title, title);
        assert_eq!(chapter.archived, archived);
        assert_eq!(chapter.text.as_bytes(), text.as_bytes(), "chapter {id}");
    }
}

fn check_receipts(f: &Fixture, expected: i64) {
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_ONLY);
    let valid: bool = db
        .query_row(
            "SELECT (SELECT count(*) FROM command_receipts)=?1
            AND (SELECT count(*) FROM edit_sessions)=?1
            AND (SELECT count(*) FROM command_receipts r
                 JOIN edit_operations o ON o.id=r.operation_id AND o.command_id=r.command_id
                     AND o.operation_group_id=r.operation_group_id
                 JOIN edit_sessions s ON s.id=r.session_id AND s.id=o.session_id
                 WHERE s.status='closed' AND r.environment_id='development')=?1",
            [expected],
            |row| row.get(0),
        )
        .unwrap();
    assert!(valid, "expected {expected} committed commands");
}

#[test]
fn archived_slot_survives_active_reordering_and_reopen_with_exact_bodies() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("潮声", &command()).unwrap();
    let doc = &work.document_id;
    let a = &work.chapters[0].id;
    let first = "　起风了。\r\n\r\n🛶\t ";
    let middle = " \t潮声 e\u{301}\n\n🌊\r\n";
    let last = "尾声。\n月升🌕\r\n  ";
    check_chapters(&project, &work, 1, &[(a, "第一章", false, "")]);
    assert_eq!(
        project.save_chapter(doc, a, 1, first, &command()).unwrap(),
        2
    );
    assert!(
        project.current_work(doc).unwrap().chapters[0]
            .section_id
            .is_none()
    );

    let c = edit(&mut project, doc, 2, a, create("尾声"));
    assert_eq!(
        project.save_chapter(doc, &c, 3, last, &command()).unwrap(),
        4
    );
    // Insert in the middle, then give the two new chapters the same display name.
    let b = edit(&mut project, doc, 4, a, create("潮起"));
    assert_ne!(b, c);
    assert_eq!(
        project
            .save_chapter(doc, &b, 5, middle, &command())
            .unwrap(),
        6
    );
    assert_eq!(edit(&mut project, doc, 6, &b, rename("　尾声 ")), b);
    check_chapters(
        &project,
        &work,
        7,
        &[
            (a, "第一章", false, first),
            (&b, "尾声", false, middle),
            (&c, "尾声", false, last),
        ],
    );
    let before = project.current_work(doc).unwrap();
    assert_eq!(before.chapters[0].block_id, work.chapters[0].block_id);
    assert!(before.chapters.iter().all(|ch| ch.section_id.is_some()));

    assert_eq!(edit(&mut project, doc, 7, &b, Archive), c);
    assert!(
        project
            .save_chapter(doc, &b, 8, "误写", &command())
            .is_err()
    );
    // Only two active chapters remain, so index 2 is outside the active list.
    assert!(
        project
            .edit_chapters(doc, 8, a, &Move { index: 2 }, &command())
            .is_err()
    );
    assert_eq!(edit(&mut project, doc, 8, &c, Move { index: 0 }), c);
    drop(project);

    let mut reopened = f.open().unwrap();
    check_chapters(
        &reopened,
        &work,
        9,
        &[
            (&c, "尾声", false, last),
            (&b, "尾声", true, middle),
            (a, "第一章", false, first),
        ],
    );
    assert_eq!(edit(&mut reopened, doc, 9, &b, Restore), b);
    assert_eq!(edit(&mut reopened, doc, 10, a, Archive), b);
    assert_eq!(edit(&mut reopened, doc, 11, &c, Archive), b);
    assert!(
        reopened
            .edit_chapters(doc, 12, &b, &Archive, &command())
            .is_err()
    );
    assert_eq!(edit(&mut reopened, doc, 12, a, Restore), *a);
    assert_eq!(edit(&mut reopened, doc, 13, &c, Restore), c);
    drop(reopened);

    let again = f.open().unwrap();
    check_chapters(
        &again,
        &work,
        14,
        &[
            (&c, "尾声", false, last),
            (&b, "尾声", false, middle),
            (a, "第一章", false, first),
        ],
    );
    let after = again.current_work(doc).unwrap();
    for original in &before.chapters {
        let actual = after
            .chapters
            .iter()
            .find(|ch| ch.id == original.id)
            .unwrap();
        assert_eq!(actual.section_id, original.section_id);
        assert_eq!(actual.block_id, original.block_id);
        assert_eq!(actual.block_revision, original.block_revision);
    }
    check_receipts(&f, 14);
}

#[test]
fn chapter_receipts_replay_after_reopen_and_bind_action_target_revision_and_text() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("回声", &command()).unwrap();
    let doc = &work.document_id;
    let a = &work.chapters[0].id;
    let action = create("第二章");
    let key = command();
    let created = project.edit_chapters(doc, 1, a, &action, &key).unwrap();
    let b = &created.selected_id;
    assert_ne!(a, b);
    assert_eq!(created.work.chapters[1].id, *b);
    drop(project);

    let mut reopened = f.open().unwrap();
    let replay = reopened.edit_chapters(doc, 1, a, &action, &key).unwrap();
    assert_eq!(replay.selected_id, *b);
    assert_eq!(replay.work.revision, 2);
    assert_eq!(replay.work.chapters.len(), 2);
    for (revision, target, changed) in [
        (1, a, create("另一章")),
        (1, a, rename("第二章")),
        (1, b, create("第二章")),
        (2, a, create("第二章")),
    ] {
        assert_eq!(
            reopened
                .edit_chapters(doc, revision, target, &changed, &key)
                .err()
                .as_deref(),
            Some("IDEMPOTENCY_KEY_REUSED")
        );
    }

    let body = "原稿\r\n逐字🌙\t ";
    let save_key = command();
    assert_eq!(
        reopened.save_chapter(doc, b, 2, body, &save_key).unwrap(),
        3
    );
    for (target, revision, text) in [(a, 2, body), (b, 3, body), (b, 2, "原稿\n逐字🌙\t ")] {
        assert_eq!(
            reopened
                .save_chapter(doc, target, revision, text, &save_key)
                .unwrap_err(),
            "IDEMPOTENCY_KEY_REUSED"
        );
    }
    let continued = format!("{body}\n续写。");
    assert_eq!(
        reopened
            .save_chapter(doc, b, 3, &continued, &command())
            .unwrap(),
        4
    );
    drop(reopened);

    // A delayed retry must return its original revision without overwriting a later save.
    let mut again = f.open().unwrap();
    assert_eq!(again.save_chapter(doc, b, 2, body, &save_key).unwrap(), 3);
    check_chapters(
        &again,
        &work,
        4,
        &[(a, "第一章", false, ""), (b, "第二章", false, &continued)],
    );
    check_receipts(&f, 4);
}

#[test]
fn foreign_chapter_ids_and_stale_revisions_leave_both_works_unchanged() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let left = project.create_work("北岸", &command()).unwrap();
    let right = project.create_work("南岸", &command()).unwrap();
    // Keep titles and revisions identical, so neither can mask a missing scope check.
    let add = |p: &mut Project, work: &Work, text: &str| {
        let doc = &work.document_id;
        let id = edit(p, doc, 1, &work.chapters[0].id, create("同名"));
        assert_eq!(p.save_chapter(doc, &id, 2, text, &command()).unwrap(), 3);
        id
    };
    let north = "北岸\r\n🎬 ";
    let south = "南岸\n\t🌊";
    let a = add(&mut project, &left, north);
    let b = add(&mut project, &right, south);
    assert_ne!(a, b);

    for (work, own, foreign) in [(&left, &a, &b), (&right, &b, &a)] {
        let doc = &work.document_id;
        assert!(
            project
                .save_chapter(doc, foreign, 3, "串稿", &command())
                .is_err()
        );
        for action in [Archive, rename("误改"), create("误建")] {
            assert!(
                project
                    .edit_chapters(doc, 3, foreign, &action, &command())
                    .is_err()
            );
        }
        assert_eq!(
            project
                .save_chapter(doc, own, 2, "旧稿", &command())
                .unwrap_err(),
            "REVISION_CONFLICT"
        );
        assert_eq!(
            project
                .edit_chapters(doc, 2, own, &Move { index: 0 }, &command())
                .err()
                .as_deref(),
            Some("REVISION_CONFLICT")
        );
    }
    drop(project);

    let reopened = f.open().unwrap();
    assert_eq!(reopened.view().unwrap().works.len(), 2);
    for (work, id, text) in [(&left, &a, north), (&right, &b, south)] {
        check_chapters(
            &reopened,
            work,
            3,
            &[
                (&work.chapters[0].id, "第一章", false, ""),
                (id, "同名", false, text),
            ],
        );
    }
    check_receipts(&f, 6);
}

#[test]
fn rejected_first_edits_keep_the_original_root_item_until_a_valid_rename() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("章名", &command()).unwrap();
    let doc = &work.document_id;
    let original = &work.chapters[0];
    let id = &original.id;
    let limit = "🎬".repeat(100);
    for title in ["　 ".to_owned(), "甲\t乙".to_owned(), format!("{limit}甲")] {
        for action in [create(&title), rename(&title)] {
            assert!(
                project
                    .edit_chapters(doc, 1, id, &action, &command())
                    .is_err()
            );
        }
    }
    for action in [Restore, Archive, Move { index: 1 }] {
        assert!(
            project
                .edit_chapters(doc, 1, id, &action, &command())
                .is_err()
        );
    }
    drop(project);

    let mut reopened = f.open().unwrap();
    check_chapters(&reopened, &work, 1, &[(id, "第一章", false, "")]);
    let unchanged = reopened.current_work(doc).unwrap();
    assert!(unchanged.chapters[0].section_id.is_none());
    assert_eq!(unchanged.chapters[0].block_id, original.block_id);
    check_receipts(&f, 1);
    let action = rename(&format!("　{limit} "));
    assert_eq!(edit(&mut reopened, doc, 1, id, action), *id);
    check_chapters(&reopened, &work, 2, &[(id, &limit, false, "")]);
    check_receipts(&f, 2);
}
