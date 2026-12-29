use super::*;
use crate::{
    bootstrap,
    chapters::{self, ChapterAction},
    history,
    project::replace,
};
use std::fs;
use tempfile::TempDir;
struct Fixture {
    db: Connection,
    temp: TempDir,
    project: String,
    actor: String,
    work: Work,
}
impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        fs::create_dir(temp.path().join("data")).unwrap();
        let project = ids::new_id().unwrap();
        let actor = ids::new_id().unwrap();
        let path = temp.path().join("data/project.sqlite3");
        bootstrap::initialize(temp.path(), &path, &project, "合成批注").unwrap();
        let mut db = crate::studio_tests::migrate_and_connect(temp.path(), &path, &project);
        let work =
            save::create_work(&mut db, &project, &actor, "试写", &ids::new_id().unwrap()).unwrap();
        Self {
            temp,
            db,
            project,
            actor,
            work,
        }
    }
    fn scope(&self) -> Scope {
        Scope {
            work_id: self.work.id.clone(),
            document_id: self.work.document_id.clone(),
            expected_revision: self.work.revision,
        }
    }
    fn request(&self, action: Action) -> ChangeRequest {
        ChangeRequest {
            work_id: self.work.id.clone(),
            document_id: self.work.document_id.clone(),
            expected_revision: self.work.revision,
            action,
            command_id: ids::new_id().unwrap(),
        }
    }
    fn save(&mut self, index: usize, text: &str) {
        save::save(
            &mut self.db,
            &self.project,
            &self.actor,
            save::Edit {
                document: &self.work.document_id,
                chapter: Some(&self.work.chapters[index].id),
                expected: self.work.revision,
                text,
                command: &ids::new_id().unwrap(),
            },
        )
        .unwrap();
        self.work = manuscripts::get(&self.db, &self.project, &self.work.document_id).unwrap();
    }
    fn create(&mut self, index: usize, start: usize, quote: &str, kind: &str) -> Version {
        let request = self.request(Action::Create {
            kind: kind.into(),
            body: if kind == "bookmark" {
                String::new()
            } else {
                "回头核对".into()
            },
            target: Selection {
                chapter_id: self.work.chapters[index].id.clone(),
                start,
                quote: quote.into(),
            },
        });
        change(&mut self.db, &self.project, &self.actor, request).unwrap()
    }
    fn rows(&self) -> Vec<Annotation> {
        list(&self.db, &self.project, &self.actor, &self.scope()).unwrap()
    }
}
#[test]
fn sqlite_save_reopen_idempotency_scope_version_and_typed_target() {
    let mut f = Fixture::new();
    f.save(0, "🌊甲\r\n回声\r尾");
    let request = f.request(Action::Create {
        kind: "author_note".into(),
        body: "合成批注".into(),
        target: Selection {
            chapter_id: f.work.chapters[0].id.clone(),
            start: 4,
            quote: "回声".into(),
        },
    });
    let replay = serde_json::to_value(&request.action).unwrap();
    let key = request.command_id.clone();
    let revision = request.expected_revision;
    let version = change(&mut f.db, &f.project, &f.actor, request).unwrap();
    assert_eq!(f.rows()[0].start, Some(4));
    let request = ChangeRequest {
        work_id: f.work.id.clone(),
        document_id: f.work.document_id.clone(),
        expected_revision: revision,
        action: serde_json::from_value(replay.clone()).unwrap(),
        command_id: key.clone(),
    };
    assert_eq!(
        change(&mut f.db, &f.project, &f.actor, request)
            .unwrap()
            .version,
        version.version
    );
    let mut altered = replay;
    altered["body"] = json!("另一个命令");
    let request = ChangeRequest {
        work_id: f.work.id.clone(),
        document_id: f.work.document_id.clone(),
        expected_revision: revision,
        action: serde_json::from_value(altered).unwrap(),
        command_id: key,
    };
    assert_eq!(
        change(&mut f.db, &f.project, &f.actor, request)
            .err()
            .unwrap(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    let request = f.request(Action::Edit {
        id: version.id.clone(),
        version: 1,
        body: "已核对".into(),
    });
    assert_eq!(
        change(&mut f.db, &f.project, &f.actor, request)
            .unwrap()
            .version,
        2
    );
    let request = f.request(Action::SetStatus {
        id: version.id.clone(),
        version: 1,
        status: "resolved".into(),
    });
    assert_eq!(
        change(&mut f.db, &f.project, &f.actor, request)
            .err()
            .unwrap(),
        CONFLICT
    );
    let request = f.request(Action::SetStatus {
        id: version.id.clone(),
        version: 2,
        status: "resolved".into(),
    });
    assert_eq!(
        change(&mut f.db, &f.project, &ids::new_id().unwrap(), request)
            .err()
            .unwrap(),
        "COMMAND_PERMISSION_DENIED"
    );
    let mut wrong = f.scope();
    wrong.work_id = ids::new_id().unwrap();
    assert!(list(&f.db, &f.project, &f.actor, &wrong).is_err());
    let target:(String,String,i64)=f.db.query_row("SELECT e.target_type,e.target_id,e.sequence_no FROM edit_operations e WHERE operation_type='comment.create'",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
    assert_eq!(target, ("comment".into(), version.id, 1));
    let path = f.temp.path().join("data/project.sqlite3");
    f.db = Connection::open(path).unwrap();
    assert_eq!(f.rows()[0].body, "已核对");
    assert_eq!(f.rows()[0].version, 2);
}
#[test]
fn saved_splices_shift_anchors_and_orphan_changed_quotes_without_guessing() {
    let mut f = Fixture::new();
    f.save(0, "🌊甲\r\n回声\r尾");
    let mark = f.create(0, 4, "回声", "bookmark");
    f.save(0, "序🌊甲\r\n回声\r尾");
    let row = f.rows().remove(0);
    assert_eq!(row.start, Some(5));
    assert_eq!(row.version, mark.version + 1);
    f.save(0, "序🌊甲\r\n新声\r尾");
    assert_eq!(f.rows()[0].start, None);
    // Restoring the same quotation does not silently reattach an orphan.
    f.save(0, "序🌊甲\r\n回声\r尾");
    assert_eq!(f.rows()[0].start, None);
    let row = f.rows().remove(0);
    let request = f.request(Action::Reattach {
        id: row.id,
        version: row.version,
        target: Selection {
            chapter_id: f.work.chapters[0].id.clone(),
            start: 5,
            quote: "回声".into(),
        },
    });
    change(&mut f.db, &f.project, &f.actor, request).unwrap();
    assert_eq!(f.rows()[0].start, Some(5));
    let bad = f.request(Action::Create {
        kind: "bookmark".into(),
        body: String::new(),
        target: Selection {
            chapter_id: f.work.chapters[0].id.clone(),
            start: 2,
            quote: "🌊".into(),
        },
    });
    assert!(change(&mut f.db, &f.project, &f.actor, bad).is_err());
}
#[test]
fn partial_replacement_replays_exact_selected_ordinals_and_preserves_other_anchors() {
    let mut f = Fixture::new();
    let before = "𠮷X\r\nX\rX\nX";
    f.save(0, before);
    let keep = f.create(0, 4, "X", "bookmark");
    let changed = f.create(0, 6, "X", "author_note");
    let last = f.create(0, 8, "X", "author_note");
    let chapter = f.work.chapters[0].id.clone();
    let base = f.work.revision;
    let req = replace::ReplaceRequest {
        work_id: f.work.id.clone(),
        document_id: f.work.document_id.clone(),
        expected_revision: base,
        command_id: ids::new_id().unwrap(),
        query: "X".into(),
        replacement: "🌊\n".into(),
        targets: vec![replace::ReplaceTarget {
            chapter_id: chapter.clone(),
            sha256: hash(before),
            count: 2,
            selection: replace::HitSelection::Exclude {
                total: 4,
                ordinals: vec![2, 4],
            },
        }],
    };
    let apply = |f: &Fixture, r: &replace::ReplaceRequest| {
        replace::transaction(&f.db, &f.project, &f.actor, r, || Ok(()))
    };
    for i in 0..4 {
        let mut bad = req.clone();
        match i {
            0 => bad.targets[0].selection = replace::HitSelection::All,
            1 => bad.targets[0].sha256 = hash("旧稿"),
            2 => bad.expected_revision -= 1,
            _ => {
                bad.targets[0].selection = replace::HitSelection::Exclude {
                    total: 4,
                    ordinals: vec![1, 1],
                }
            }
        }
        assert!(apply(&f, &bad).is_err());
    }
    // Abort after both the parent and its child have written their records.
    let first = std::cell::Cell::new(true);
    assert!(
        replace::transaction(&f.db, &f.project, &f.actor, &req, || {
            if first.replace(false) {
                Ok(())
            } else {
                Err("CANCELLED".into())
            }
        })
        .is_err()
    );
    assert_eq!(
        manuscripts::get(&f.db, &f.project, &f.work.document_id)
            .unwrap()
            .revision,
        base
    );
    assert!(f.rows().iter().all(|row| row.version == 1));
    assert!(
        !history::list(&f.db, &f.project, &f.work.document_id, &chapter)
            .unwrap()
            .iter()
            .any(|row| row.entry.name == "批量替换前")
    );

    f.work = apply(&f, &req).unwrap();
    assert_eq!(f.work.revision, base + 1);
    assert_eq!(f.work.chapters[0].text, "𠮷🌊\r\n\r\nX\r🌊\r\n\nX");
    assert_eq!(apply(&f, &req).unwrap().revision, base + 1);
    let rows = f.rows();
    assert_eq!(
        rows.iter().find(|r| r.id == keep.id).unwrap().start,
        Some(6)
    );
    assert_eq!(
        rows.iter().find(|r| r.id == changed.id).unwrap().start,
        None
    );
    assert_eq!(
        rows.iter().find(|r| r.id == last.id).unwrap().start,
        Some(12)
    );
    assert!(rows.iter().all(|row| row.version == 2));
    let mut redirected = req.clone();
    redirected.targets[0].selection = replace::HitSelection::Exclude {
        total: 4,
        ordinals: vec![1, 3],
    };
    assert_eq!(
        apply(&f, &redirected).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    let entries = history::list(&f.db, &f.project, &f.work.document_id, &chapter).unwrap();
    let mut versions = entries.iter().filter(|row| row.entry.name == "批量替换前");
    let id = &versions.next().unwrap().entry.id;
    assert!(versions.next().is_none());
    let original = history::preview(
        &f.db,
        &f.project,
        &f.actor,
        &f.work.document_id,
        &chapter,
        id,
    )
    .unwrap();
    assert_eq!(original, before);
    f.work = history::restore_version(
        &mut f.db,
        &f.project,
        &f.actor,
        history::Restore {
            document: &f.work.document_id,
            chapter: &chapter,
            expected: base + 1,
            id,
            preview: &original,
            command: &ids::new_id().unwrap(),
        },
    )
    .unwrap();
    assert_eq!(f.work.chapters[0].text, before);
    assert_eq!(apply(&f, &req).unwrap_err(), "REVISION_CONFLICT");
}

#[test]
fn actual_cross_chapter_replacement_keeps_receipts_history_statistics_and_anchor_groups() {
    let mut f = Fixture::new();
    f.save(0, "X甲\r\n保留\r乙X");
    let action = ChapterAction::Create {
        title: "第二章".into(),
    };
    f.work = chapters::edit(
        &mut f.db,
        &f.project,
        &f.actor,
        chapters::Request {
            document: &f.work.document_id,
            expected: f.work.revision,
            id: &f.work.chapters[0].id,
            action: &action,
            command: &ids::new_id().unwrap(),
        },
    )
    .unwrap()
    .work;
    f.save(1, "X 另一章");
    let a = f.create(0, 3, "保留", "author_note");
    let b = f.create(1, 2, "另一章", "bookmark");
    let start = f.work.revision;
    let request = replace::ReplaceRequest {
        work_id: f.work.id.clone(),
        document_id: f.work.document_id.clone(),
        expected_revision: start,
        command_id: ids::new_id().unwrap(),
        query: "X".into(),
        replacement: "长长".into(),
        targets: f
            .work
            .chapters
            .iter()
            .enumerate()
            .map(|(i, c)| replace::ReplaceTarget {
                chapter_id: c.id.clone(),
                sha256: hash(&c.text),
                count: if i == 0 { 2 } else { 1 },
                selection: replace::HitSelection::All,
            })
            .collect(),
    };
    f.db.execute_batch(&format!("CREATE TEMP TRIGGER fail_anchor BEFORE INSERT ON edit_operations WHEN NEW.operation_type='comment.anchor_adjust' AND NEW.target_id='{}' BEGIN SELECT RAISE(ABORT,'injected'); END;",b.id)).unwrap();
    assert!(replace::transaction(&f.db, &f.project, &f.actor, &request, || Ok(())).is_err());
    assert_eq!(
        manuscripts::get(&f.db, &f.project, &f.work.document_id)
            .unwrap()
            .revision,
        start
    );
    assert!(f.rows().iter().all(|r| r.version == 1));
    f.db.execute_batch("DROP TRIGGER fail_anchor;").unwrap();
    let after = replace::transaction(&f.db, &f.project, &f.actor, &request, || Ok(())).unwrap();
    f.work = after;
    let first = f.rows().into_iter().find(|r| r.id == a.id).unwrap();
    assert_eq!(first.start, Some(4));
    let second = f.rows().into_iter().find(|r| r.id == b.id).unwrap();
    assert_eq!(second.start, Some(3));
    assert_eq!(
        replace::transaction(&f.db, &f.project, &f.actor, &request, || Ok(()))
            .unwrap()
            .revision,
        f.work.revision
    );
    let secondary:i64=f.db.query_row("SELECT count(*) FROM edit_operations s JOIN edit_operations p ON p.session_id=s.session_id AND p.sequence_no=1 WHERE s.operation_type='comment.anchor_adjust' AND s.sequence_no=2 AND s.command_id IS NULL AND s.operation_group_id=p.operation_group_id AND s.transaction_id=p.transaction_id",[],|r|r.get(0)).unwrap();
    assert_eq!(secondary, 2);
    let activity = crate::writing_activity::ActivityQuery {
        project_id: f.project.clone(),
        work_id: f.work.id.clone(),
        document_id: f.work.document_id.clone(),
        expected_revision: f.work.revision,
        session_start_revision: Some(start),
        day_start: ids::now_ms() - 86400000,
        day_end: ids::now_ms() + 86400000,
    };
    let operations =
        history::events::activity(&f.db, &f.project, &f.actor, f.work.clone(), &activity).unwrap();
    assert_eq!(
        operations.iter().filter(|op| op.revision > start).count(),
        2
    );
    assert!(
        operations
            .iter()
            .filter(|op| op.revision > start)
            .all(|op| op.batch_id.is_some())
    );
    for chapter in &f.work.chapters {
        let history = history::list(&f.db, &f.project, &f.work.document_id, &chapter.id).unwrap();
        let protected = history
            .iter()
            .find(|r| r.entry.name == "批量替换前")
            .unwrap();
        let before = history::preview(
            &f.db,
            &f.project,
            &f.actor,
            &f.work.document_id,
            &chapter.id,
            &protected.entry.id,
        )
        .unwrap();
        assert!(before.contains('X'));
    }
    let chapter = f.work.chapters[0].id.clone();
    let entries = history::list(&f.db, &f.project, &f.work.document_id, &chapter).unwrap();
    let protected = entries
        .iter()
        .find(|r| r.entry.name == "批量替换前")
        .unwrap();
    let original = history::preview(
        &f.db,
        &f.project,
        &f.actor,
        &f.work.document_id,
        &chapter,
        &protected.entry.id,
    )
    .unwrap();
    f.work = history::restore_version(
        &mut f.db,
        &f.project,
        &f.actor,
        history::Restore {
            document: &f.work.document_id,
            chapter: &chapter,
            expected: f.work.revision,
            id: &protected.entry.id,
            preview: &original,
            command: &ids::new_id().unwrap(),
        },
    )
    .unwrap();
    // Restoring another version is not permission to guess a new anchor.
    assert!(
        f.rows()
            .iter()
            .find(|r| r.id == a.id)
            .unwrap()
            .start
            .is_none()
    );
    history::list(&f.db, &f.project, &f.work.document_id, &chapter).unwrap();
    let mut after_restore = activity;
    after_restore.expected_revision = f.work.revision;
    let operations =
        history::events::activity(&f.db, &f.project, &f.actor, f.work.clone(), &after_restore)
            .unwrap();
    assert_eq!(
        operations.iter().filter(|op| op.revision > start).count(),
        2
    );
    let count: i64 =
        f.db.query_row(
            "SELECT count(*) FROM command_receipts WHERE command_type='work.replace'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
}
#[test]
fn schema_json_and_fingerprint_conflicts_roll_back_without_new_receipts() {
    let mut f = Fixture::new();
    f.save(0, "甲正文尾");
    f.create(0, 1, "正文", "bookmark");
    assert!(
        f.db.execute(
            "UPDATE content_anchors SET anchor_data_json='{}',revision=revision+1",
            []
        )
        .is_err()
    );
    f.db.execute(
        "UPDATE content_anchors SET fingerprint_sha256=?1,revision=revision+1",
        ["0".repeat(64)],
    )
    .unwrap();
    assert!(list(&f.db, &f.project, &f.actor, &f.scope()).is_err());
    let before: i64 =
        f.db.query_row("SELECT count(*) FROM command_receipts", [], |r| r.get(0))
            .unwrap();
    let request = f.request(Action::Create {
        kind: "bookmark".into(),
        body: String::new(),
        target: Selection {
            chapter_id: f.work.chapters[0].id.clone(),
            start: 0,
            quote: "甲".into(),
        },
    });
    assert!(change(&mut f.db, &f.project, &f.actor, request).is_err());
    assert_eq!(
        before,
        f.db.query_row::<i64, _, _>("SELECT count(*) FROM command_receipts", [], |r| r.get(0))
            .unwrap()
    );
}

#[test]
fn structural_block_replacement_orphans_instead_of_moving_a_comment_to_another_chapter() {
    let mut f = Fixture::new();
    f.save(0, "第一段\n第二段");
    f.create(0, 4, "第二段", "bookmark");
    let old_block = f.work.chapters[0].block_id.clone();
    f.work = chapters::edit(
        &mut f.db,
        &f.project,
        &f.actor,
        chapters::Request {
            document: &f.work.document_id,
            expected: f.work.revision,
            id: &f.work.chapters[0].id,
            action: &ChapterAction::Split {
                title: "拆出".into(),
                offset: 4,
            },
            command: &ids::new_id().unwrap(),
        },
    )
    .unwrap()
    .work;
    assert_ne!(f.work.chapters[0].block_id, old_block);
    assert_eq!(f.rows()[0].start, None);
    assert_eq!(
        f.db.query_row::<String, _, _>("SELECT content_block_id FROM content_anchors", [], |r| r
            .get(0))
            .unwrap(),
        old_block
    );
}

mod ui_bridge;

#[test]
fn overlapping_repeated_context_is_ambiguous_and_never_guessed() {
    let mut f = Fixture::new();
    let repeated = "a".repeat(98);
    f.save(0, &repeated);
    f.create(0, 48, "a", "bookmark");
    f.save(0, &format!("Z{repeated}Y"));
    assert_eq!(f.rows()[0].start, None);
}
