//! Independently replay chapter event timelines after later text/structure edits.
use super::*;
use crate::{chapters::ChapterAction, history::HistoryEntry};
use rusqlite::types::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug)]
struct AtRevision {
    text: String,
    title: String,
}

#[derive(Default)]
struct Timeline {
    states: BTreeMap<(String, i64), AtRevision>,
    // An event may belong to both the retained chapter and a new/source chapter.
    events: Vec<(String, String, i64, bool)>,
}

impl Timeline {
    fn remember(&mut self, work: &Work) {
        for chapter in &work.chapters {
            self.states.insert(
                (chapter.id.clone(), work.revision),
                AtRevision {
                    text: chapter.text.clone(),
                    title: chapter.title.clone(),
                },
            );
        }
    }

    fn event(&mut self, f: &Fixture, work: &Work, key: &str, chapters: &[&str], structure: bool) {
        self.remember(work);
        let id = operation(f, key);
        for chapter in chapters {
            self.events
                .push(((*chapter).into(), id.clone(), work.revision, structure));
        }
    }

    fn verify(&self, project: &Project, doc: &str) {
        let work = project.current_work(doc).unwrap();
        for chapter in &work.chapters {
            let rows = project.history_list(doc, &chapter.id).unwrap();
            let mut found = BTreeSet::new();
            for row in &rows {
                let mut previous = &row.entry;
                for entry in std::iter::once(&row.entry).chain(&row.edits) {
                    assert!(
                        found.insert(entry.id.clone()),
                        "duplicate history entry {}",
                        entry.id
                    );
                    let expected = self
                        .states
                        .get(&(chapter.id.clone(), entry.revision))
                        .unwrap_or_else(|| {
                            panic!("unrecorded revision {} for {}", entry.revision, chapter.id)
                        });
                    check_entry(project, doc, &chapter.id, entry, expected);
                    if entry.id != row.entry.id {
                        assert_eq!(row.entry.kind, "automatic");
                        assert_eq!(row.entry.name, "正文编辑");
                        assert!(entry.id.starts_with("op:"));
                        assert_eq!(entry.name, "正文编辑");
                        assert_eq!(previous.revision, entry.revision + 1);
                        assert!(previous.created_at.saturating_sub(entry.created_at) <= 90_000);
                        assert!(row.entry.created_at.saturating_sub(entry.created_at) <= 300_000);
                    }
                    previous = entry;
                }
            }
            for (target, id, revision, structure) in &self.events {
                if target != &chapter.id {
                    continue;
                }
                let expected = &self.states[&(target.clone(), *revision)];
                assert_eq!(
                    project.history_preview(doc, target, id).unwrap().as_bytes(),
                    expected.text.as_bytes(),
                    "{target}: {id} at {revision}"
                );
                if *structure {
                    assert!(
                        found.contains(id),
                        "structural event {id} disappeared from chapter {target}"
                    );
                } else if !found.contains(id) {
                    // Automatic immutable checkpoints intentionally replace the
                    // visible delta at the exact same chapter/document revision.
                    assert!(rows.iter().any(|row| row.entry.kind == "automatic"
                        && row.entry.revision == *revision
                        && !row.entry.id.starts_with("op:")));
                }
            }
        }
    }
}

fn check_entry(
    project: &Project,
    doc: &str,
    chapter: &str,
    entry: &HistoryEntry,
    expected: &AtRevision,
) {
    let body = project.history_preview(doc, chapter, &entry.id).unwrap();
    assert_eq!(
        body.as_bytes(),
        expected.text.as_bytes(),
        "{} at revision {}",
        entry.id,
        entry.revision
    );
    assert_eq!(entry.chars, expected.text.chars().count());
    assert_eq!(entry.chapter_title, expected.title);
}

fn operation(f: &Fixture, key: &str) -> String {
    let id: String = f
        .database(OpenFlags::SQLITE_OPEN_READ_ONLY)
        .query_row(
            "SELECT operation_id FROM command_receipts WHERE command_id=?1",
            [key],
            |row| row.get(0),
        )
        .unwrap();
    format!("op:{id}")
}

fn save(
    project: &mut Project,
    f: &Fixture,
    timeline: &mut Timeline,
    doc: &str,
    chapter: &str,
    text: &str,
) -> String {
    let revision = project.current_work(doc).unwrap().revision;
    let key = command();
    assert_eq!(
        project
            .save_chapter(doc, chapter, revision, text, &key)
            .unwrap(),
        revision + 1
    );
    timeline.event(
        f,
        &project.current_work(doc).unwrap(),
        &key,
        &[chapter],
        false,
    );
    operation(f, &key)
}

fn edit(project: &mut Project, doc: &str, chapter: &str, action: ChapterAction) -> (Work, String) {
    let revision = project.current_work(doc).unwrap().revision;
    let key = command();
    let work = project
        .edit_chapters(doc, revision, chapter, &action, &key)
        .unwrap()
        .work;
    assert_eq!(work.revision, revision + 1);
    (work, key)
}

fn toggle(project: &mut Project, doc: &str) -> (Work, String) {
    let revision = project.current_work(doc).unwrap().revision;
    let candidate = project.undo_candidate(doc).unwrap().unwrap();
    let key = command();
    let work = project
        .undo_structure(doc, revision, &candidate.operation_id, &key)
        .unwrap()
        .work;
    (work, key)
}

fn database_state(f: &Fixture) -> BTreeMap<String, Vec<Vec<Value>>> {
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_ONLY);
    let tables = db
        .prepare("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    tables
        .into_iter()
        .map(|table| {
            let mut statement = db
                .prepare(&format!("SELECT * FROM \"{}\"", table.replace('"', "\"\"")))
                .unwrap();
            let columns = statement.column_count();
            let mut rows = statement
                .query_map([], |row| {
                    (0..columns).map(|i| row.get::<_, Value>(i)).collect()
                })
                .unwrap()
                .collect::<rusqlite::Result<Vec<Vec<Value>>>>()
                .unwrap();
            rows.sort_by_key(|row| format!("{row:?}"));
            (table, rows)
        })
        .collect()
}

#[test]
fn every_original_and_new_chapter_event_replays_after_cut_compensation_trash_restore_and_reopen() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("完整增量时间线", &command()).unwrap();
    let doc = &work.document_id;
    let a = &work.chapters[0].id;
    let mut timeline = Timeline::default();
    timeline.remember(&work);
    let first = "甲\r\n🎬e\u{301}\r尾\t ";
    let second = format!("{first}\n二稿🌙");
    let third = format!("{second}\r\n第三行");
    save(&mut project, &f, &mut timeline, doc, a, first);
    let old_delta = save(&mut project, &f, &mut timeline, doc, a, &second);
    save(&mut project, &f, &mut timeline, doc, a, &third);
    let mark = project
        .name_version(
            doc,
            a,
            4,
            "分节前稿",
            "原始 CRLF、组合字符和 Emoji",
            &command(),
        )
        .unwrap();
    let (work, key) = edit(
        &mut project,
        doc,
        a,
        ChapterAction::Rename {
            title: "原章".into(),
        },
    );
    timeline.event(&f, &work, &key, &[a], true);
    let (work, key) = edit(
        &mut project,
        doc,
        a,
        ChapterAction::Create {
            title: "同名章".into(),
        },
    );
    let b = work.chapters[1].id.clone();
    timeline.event(&f, &work, &key, &[a, &b], true);
    save(
        &mut project,
        &f,
        &mut timeline,
        doc,
        &b,
        "乙章\r\n独立正文🌊e\u{301}",
    );
    let before_split = format!("{third}\n分节后补写🎞️");
    save(&mut project, &f, &mut timeline, doc, a, &before_split);
    let (work, key) = edit(&mut project, doc, &b, ChapterAction::Move { index: 0 });
    timeline.event(&f, &work, &key, &[&b], true);
    let (work, key) = edit(
        &mut project,
        doc,
        &b,
        ChapterAction::Rename {
            title: "原章".into(),
        },
    );
    timeline.event(&f, &work, &key, &[&b], true);
    timeline.verify(&project, doc);

    let (work, key) = edit(
        &mut project,
        doc,
        a,
        ChapterAction::Split {
            title: "拆出右章".into(),
            offset: 4,
        },
    );
    let c = work
        .chapters
        .iter()
        .find(|c| c.id != *a && c.id != b)
        .unwrap()
        .id
        .clone();
    assert_eq!(
        work.chapters.iter().find(|c| c.id == *a).unwrap().text,
        "甲\r\n🎬"
    );
    assert_eq!(
        work.chapters
            .iter()
            .find(|chapter| chapter.id == c)
            .unwrap()
            .text,
        &before_split["甲\r\n🎬".len()..]
    );
    timeline.event(&f, &work, &key, &[a, &c], true);
    timeline.verify(&project, doc);
    for _ in 0..2 {
        let (work, key) = toggle(&mut project, doc);
        timeline.event(&f, &work, &key, &[a, &c], true);
        timeline.verify(&project, doc);
    }
    save(
        &mut project,
        &f,
        &mut timeline,
        doc,
        &c,
        "新右章\r\n🌕e\u{301}\r\n ",
    );
    let (work, key) = edit(&mut project, doc, &b, ChapterAction::Archive);
    timeline.event(&f, &work, &key, &[&b], true);
    timeline.verify(&project, doc);
    let (work, key) = edit(&mut project, doc, &b, ChapterAction::Restore);
    timeline.event(&f, &work, &key, &[&b], true);
    let (work, key) = edit(&mut project, doc, &c, ChapterAction::Merge);
    timeline.event(&f, &work, &key, &[a, &c], true);
    timeline.verify(&project, doc);
    for _ in 0..2 {
        let (work, key) = toggle(&mut project, doc);
        timeline.event(&f, &work, &key, &[a, &c], true);
        timeline.verify(&project, doc);
    }
    let (work, key) = edit(&mut project, doc, &c, ChapterAction::Restore);
    timeline.event(&f, &work, &key, &[&c], true);
    timeline.verify(&project, doc);

    let revision = project.current_work(doc).unwrap().revision;
    let restored = project
        .restore_version(doc, a, revision, &mark, &third, &command())
        .unwrap();
    assert_eq!(
        restored
            .chapters
            .iter()
            .find(|c| c.id == *a)
            .unwrap()
            .text
            .as_bytes(),
        third.as_bytes()
    );
    timeline.remember(&restored);
    timeline.verify(&project, doc);
    let continued = format!("{third}\n历史恢复后续写🎬");
    let after_restore = save(&mut project, &f, &mut timeline, doc, a, &continued);
    timeline.verify(&project, doc);
    assert_eq!(
        project
            .history_preview(doc, a, &after_restore)
            .unwrap()
            .as_bytes(),
        continued.as_bytes()
    );
    // Restore a compact operation as well as the named checkpoint, then prove
    // the next save can still cross both restoration boundaries in reverse.
    let revision = project.current_work(doc).unwrap().revision;
    let restored = project
        .restore_version(doc, a, revision, &old_delta, &second, &command())
        .unwrap();
    timeline.remember(&restored);
    let continued = format!("{second}\r\n从增量恢复后再写🌕");
    let new_delta = save(&mut project, &f, &mut timeline, doc, a, &continued);
    assert_eq!(
        project
            .history_preview(doc, a, &new_delta)
            .unwrap()
            .as_bytes(),
        continued.as_bytes()
    );
    let before = database_state(&f);
    timeline.verify(&project, doc);
    assert_eq!(
        database_state(&f),
        before,
        "listing and every preview must be read-only"
    );
    drop(project);
    timeline.verify(&f.open().unwrap(), doc);
}

#[test]
fn adjacent_small_saves_keep_individual_details_and_structure_manual_and_major_edits_break_groups()
{
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("增量分组", &command()).unwrap();
    let doc = &work.document_id;
    let chapter = &work.chapters[0].id;
    let mut timeline = Timeline::default();
    timeline.remember(&work);
    let mut body = "起稿🌙\r\ne\u{301}".to_owned();
    save(&mut project, &f, &mut timeline, doc, chapter, &body);
    let mut early = Vec::new();
    for suffix in ["甲", "乙", "丙"] {
        body.push_str(suffix);
        early.push(save(&mut project, &f, &mut timeline, doc, chapter, &body));
    }
    let manual = project
        .name_version(doc, chapter, 5, "人工边界", "", &command())
        .unwrap();
    let (work, key) = edit(
        &mut project,
        doc,
        chapter,
        ChapterAction::Rename {
            title: "结构边界".into(),
        },
    );
    timeline.event(&f, &work, &key, &[chapter], true);
    let mut later = Vec::new();
    for suffix in ["丁", "戊"] {
        body.push_str(suffix);
        later.push(save(&mut project, &f, &mut timeline, doc, chapter, &body));
    }
    body.push_str(&"🌊".repeat(200));
    let major = save(&mut project, &f, &mut timeline, doc, chapter, &body);
    body.push('己');
    let last = save(&mut project, &f, &mut timeline, doc, chapter, &body);
    timeline.verify(&project, doc);
    let rows = project.history_list(doc, chapter).unwrap();
    let early_row = rows.iter().find(|row| row.entry.id == early[2]).unwrap();
    assert_eq!(
        early_row
            .edits
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>(),
        vec![early[1].as_str(), early[0].as_str()]
    );
    let later_row = rows.iter().find(|row| row.entry.id == later[1]).unwrap();
    assert_eq!(later_row.edits.len(), 1);
    assert_eq!(later_row.edits[0].id, later[0]);
    for id in [&manual, &major, &last] {
        assert!(
            rows.iter()
                .find(|row| row.entry.id == *id)
                .unwrap()
                .edits
                .is_empty()
        );
    }
    assert_eq!(
        rows.iter()
            .find(|row| row.entry.id == major)
            .unwrap()
            .entry
            .name,
        "大段新增"
    );
}

#[test]
fn operation_previews_are_scoped_to_the_exact_chapter_document_and_project() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("归属甲", &command()).unwrap();
    let foreign = project.create_work("归属乙", &command()).unwrap();
    let doc = &work.document_id;
    let a = &work.chapters[0].id;
    let mut timeline = Timeline::default();
    timeline.remember(&work);
    let own = save(&mut project, &f, &mut timeline, doc, a, "甲作正文\r\n🎬");
    let (created, _) = edit(
        &mut project,
        doc,
        a,
        ChapterAction::Create {
            title: "同名".into(),
        },
    );
    let b = &created.chapters[1].id;
    let other_chapter = save(
        &mut project,
        &f,
        &mut timeline,
        doc,
        b,
        "甲作二章\ne\u{301}",
    );
    let foreign_key = command();
    project
        .save_chapter(
            &foreign.document_id,
            &foreign.chapters[0].id,
            1,
            "乙作正文\r\n🌊",
            &foreign_key,
        )
        .unwrap();
    let foreign_id = operation(&f, &foreign_key);
    let alien_fixture = Fixture::new();
    let mut alien = alien_fixture.create().unwrap();
    let alien_work = alien.create_work("另一项目", &command()).unwrap();
    let alien_key = command();
    alien
        .save_chapter(
            &alien_work.document_id,
            &alien_work.chapters[0].id,
            1,
            "另一项目正文",
            &alien_key,
        )
        .unwrap();
    let alien_id = operation(&alien_fixture, &alien_key);
    let before = database_state(&f);
    let revision = project.current_work(doc).unwrap().revision;
    for (document, chapter, id) in [
        (doc.as_str(), a.as_str(), other_chapter.as_str()),
        (doc.as_str(), b.as_str(), own.as_str()),
        (doc.as_str(), a.as_str(), foreign_id.as_str()),
        (
            foreign.document_id.as_str(),
            foreign.chapters[0].id.as_str(),
            own.as_str(),
        ),
        (doc.as_str(), a.as_str(), alien_id.as_str()),
        (doc.as_str(), a.as_str(), "op:invalid"),
    ] {
        assert!(project.history_preview(document, chapter, id).is_err());
        assert!(
            project
                .restore_version(document, chapter, revision, id, "串稿", &command())
                .is_err()
        );
        assert_eq!(database_state(&f), before);
    }
    assert_eq!(
        project.history_preview(doc, a, &own).unwrap(),
        "甲作正文\r\n🎬"
    );
    assert_eq!(
        project.history_preview(doc, b, &other_chapter).unwrap(),
        "甲作二章\ne\u{301}"
    );
}

#[test]
fn original_unsectioned_and_chapter_delta_formats_remain_replayable_after_later_cuts() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("前两批兼容", &command()).unwrap();
    let doc = &work.document_id;
    let a = &work.chapters[0].id;
    let mut timeline = Timeline::default();
    timeline.remember(&work);
    for body in ["甲\r\n🎬e\u{301}", "甲\r\n🎬e\u{301}\r尾"] {
        let revision = project.current_work(doc).unwrap().revision;
        let key = command();
        project.save_text(doc, revision, body, &key).unwrap();
        timeline.event(&f, &project.current_work(doc).unwrap(), &key, &[a], false);
        // Batch one stored only the reversible byte splice, with no placement keys.
        strip_delta_fields(&f, &key, true);
    }
    let (work, key) = edit(
        &mut project,
        doc,
        a,
        ChapterAction::Rename {
            title: "章节版".into(),
        },
    );
    timeline.event(&f, &work, &key, &[a], true);
    for body in ["甲\r\n🎬e\u{301}\r尾二", "甲\r\n🎬e\u{301}\r尾二\n三"] {
        let key = command();
        let revision = project.current_work(doc).unwrap().revision;
        project.save_chapter(doc, a, revision, body, &key).unwrap();
        timeline.event(&f, &project.current_work(doc).unwrap(), &key, &[a], false);
        // Batch two bound chapter/block identity but had no hash/count/revision.
        strip_delta_fields(&f, &key, false);
    }
    let (work, key) = edit(
        &mut project,
        doc,
        a,
        ChapterAction::Split {
            title: "拆章".into(),
            offset: 2,
        },
    );
    let b = work.chapters[1].id.clone();
    timeline.event(&f, &work, &key, &[a, &b], true);
    let (work, key) = edit(&mut project, doc, &b, ChapterAction::Merge);
    timeline.event(&f, &work, &key, &[a, &b], true);
    timeline.verify(&project, doc);
    drop(project);
    timeline.verify(&f.open().unwrap(), doc);
}

#[test]
fn a_corrupted_retained_block_cannot_substitute_text_in_a_pre_split_structure_event() {
    let f = Fixture::new();
    let mut p = f.create().unwrap();
    let work = p.create_work("保留块复核", &command()).unwrap();
    let doc = &work.document_id;
    let item = &work.chapters[0];
    p.save_chapter(doc, &item.id, 1, "潮来潮往", &command())
        .unwrap();
    let (_, key) = edit(
        &mut p,
        doc,
        &item.id,
        ChapterAction::Rename {
            title: "潮汐".into(),
        },
    );
    let historical = operation(&f, &key);
    let (split, _) = edit(
        &mut p,
        doc,
        &item.id,
        ChapterAction::Split {
            title: "尾声".into(),
            offset: 2,
        },
    );
    assert_eq!(
        p.history_preview(doc, &item.id, &historical).unwrap(),
        "潮来潮往"
    );
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
    assert_eq!(
        db.execute(
            "UPDATE content_blocks SET content_json=json_object('text','雾去雾回') WHERE id=?1",
            [&item.block_id]
        )
        .unwrap(),
        1
    );
    let before = database_state(&f);
    assert!(p.history_preview(doc, &item.id, &historical).is_err());
    assert!(
        p.restore_version(
            doc,
            &item.id,
            split.revision,
            &historical,
            "雾去雾回",
            &command()
        )
        .is_err()
    );
    assert!(p.undo_candidate(doc).is_err());
    assert_eq!(database_state(&f), before);
    assert_eq!(p.current_work(doc).unwrap().chapters, split.chapters);
}

#[test]
fn an_inverse_title_with_the_right_shape_cannot_forge_an_undo_target() {
    let f = Fixture::new();
    let mut p = f.create().unwrap();
    let work = p.create_work("章名校验", &command()).unwrap();
    let doc = &work.document_id;
    let id = &work.chapters[0].id;
    edit(
        &mut p,
        doc,
        id,
        ChapterAction::Rename {
            title: "旧章".into(),
        },
    );
    let (changed, key) = edit(
        &mut p,
        doc,
        id,
        ChapterAction::Rename {
            title: "新章".into(),
        },
    );
    let candidate = p.undo_candidate(doc).unwrap().unwrap();
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
    assert_eq!(
        db.execute(
            "UPDATE edit_operations SET inverse_data_json=json_set(inverse_data_json,
                 '$.chapters[0].title','假章') WHERE command_id=?1",
            [&key]
        )
        .unwrap(),
        1
    );
    let before = database_state(&f);
    assert!(p.undo_candidate(doc).is_err());
    assert!(
        p.undo_structure(doc, changed.revision, &candidate.operation_id, &command())
            .is_err()
    );
    assert!(p.history_preview(doc, id, &operation(&f, &key)).is_err());
    assert_eq!(database_state(&f), before);
    assert_eq!(p.current_work(doc).unwrap().chapters[0].title, "新章");
}

fn strip_delta_fields(f: &Fixture, key: &str, unsectioned: bool) {
    let paths = if unsectioned {
        "'$.chapter_id','$.block_id','$.block_revision','$.sha256','$.chars'"
    } else {
        "'$.block_revision','$.sha256','$.chars'"
    };
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
    assert_eq!(
        db.execute(
            &format!(
        "UPDATE edit_operations SET operation_data_json=json_remove(operation_data_json,{paths}),
         inverse_data_json=json_remove(inverse_data_json,{paths}) WHERE command_id=?1"
    ),
            [key]
        )
        .unwrap(),
        1
    );
}

#[test]
fn damaged_delta_offsets_identity_integrity_and_inverse_bytes_fail_without_mutating_the_project() {
    let damage = [
        "operation_data_json=json_set(operation_data_json,'$.offset_bytes',1)",
        "operation_data_json=json_set(operation_data_json,'$.delete_bytes',999999999999)",
        "operation_data_json=json_set(operation_data_json,'$.insert','错误字节')",
        "operation_data_json=json_set(operation_data_json,'$.sha256',printf('%064d',0))",
        "inverse_data_json=json_set(inverse_data_json,'$.sha256',printf('%064d',0))",
        "operation_data_json=json_set(operation_data_json,'$.block_revision',999)",
        "operation_data_json=json_set(operation_data_json,'$.chars',999)",
        "operation_data_json=json_remove(operation_data_json,'$.chars')",
        "operation_data_json=json_set(operation_data_json,'$.chapter_id','wrong-chapter')",
        "inverse_data_json=json_set(inverse_data_json,'$.insert','错误原文')",
        "inverse_data_json=json_set(inverse_data_json,'$.insert','🌕')",
    ];
    for assignment in damage {
        let f = Fixture::new();
        let mut project = f.create().unwrap();
        let work = project.create_work("损坏增量", &command()).unwrap();
        let doc = &work.document_id;
        let a = &work.chapters[0].id;
        let first = "甲🎬e\u{301}\r\n尾";
        let second = "甲🌊e\u{301}\r\n尾";
        let first_key = command();
        let second_key = command();
        project.save_chapter(doc, a, 1, first, &first_key).unwrap();
        project
            .save_chapter(doc, a, 2, second, &second_key)
            .unwrap();
        let target = operation(&f, &first_key);
        let db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
        assert_eq!(
            db.execute(
                &format!("UPDATE edit_operations SET {assignment} WHERE command_id=?1"),
                [&second_key]
            )
            .unwrap(),
            1
        );
        let before = database_state(&f);
        assert!(
            project.history_preview(doc, a, &target).is_err(),
            "{assignment}"
        );
        assert!(
            project
                .restore_version(doc, a, 3, &target, first, &command())
                .is_err(),
            "{assignment}"
        );
        assert_eq!(
            project.current_work(doc).unwrap().chapters[0]
                .text
                .as_bytes(),
            second.as_bytes()
        );
        assert_eq!(database_state(&f), before, "{assignment}");
        drop(project);
        let reopened = f.open().unwrap();
        assert!(
            reopened.history_preview(doc, a, &target).is_err(),
            "{assignment}"
        );
        assert_eq!(database_state(&f), before);
    }
}
