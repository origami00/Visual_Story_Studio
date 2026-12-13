use super::*;
use crate::{folder::FolderGuard, save::Edit};
use std::{fs, path::PathBuf};

struct Fixture {
    _temp: tempfile::TempDir,
    profile: PathBuf,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("bindings");
        let root = temp.path().join("作品管理");
        fs::create_dir(&profile).unwrap();
        fs::create_dir(&root).unwrap();
        Self {
            _temp: temp,
            profile,
            root,
        }
    }

    fn create(&self) -> Project {
        Project::create(
            &self.profile,
            FolderGuard::open(&self.root).unwrap(),
            "测试项目",
        )
        .unwrap()
    }

    fn reopen(&self) -> Project {
        Project::open(&self.profile, FolderGuard::open(&self.root).unwrap(), None).unwrap()
    }
}

fn command() -> String {
    ids::new_id().unwrap()
}

#[test]
fn archive_and_restore_keep_manuscript_and_named_history_across_reopen() {
    let fixture = Fixture::new();
    let mut project = fixture.create();
    let work = project.create_work("旧名称", &command()).unwrap();
    let doc = &work.document_id;
    let chapter = &work.chapters[0].id;
    assert_eq!(
        project
            .save_chapter(doc, chapter, 1, "原稿😀\r\n", &command())
            .unwrap(),
        2
    );
    let named = project
        .name_version(doc, chapter, 2, "第一版", "", &command())
        .unwrap();
    assert_eq!(
        project
            .save_chapter(doc, chapter, 2, "新稿", &command())
            .unwrap(),
        3
    );
    let baseline_history =
        serde_json::to_value(project.history_list(doc, chapter).unwrap()).unwrap();
    let original = project.list_works("").unwrap().pop().unwrap();
    assert_eq!(original.chapter_count, Some(1));
    assert_eq!(original.character_count, Some(2));
    let renamed = project
        .update_work(
            &work.id,
            original.updated_at,
            " 新名称 ",
            " 介绍\r\n ",
            &command(),
        )
        .unwrap();
    assert_eq!(renamed.title, "新名称");
    assert_eq!(renamed.description, " 介绍\r\n ");
    assert_eq!(
        project.list_works("介绍").unwrap(),
        std::slice::from_ref(&renamed)
    );
    assert!(project.list_works("旧名称").unwrap().is_empty());
    let archived = project
        .set_work_archived(&work.id, renamed.updated_at, true, &command())
        .unwrap();
    assert!(archived.archived);
    assert_eq!(archived.archived_at, Some(archived.updated_at));
    assert!(project.view().unwrap().works.is_empty());
    assert!(
        project
            .save_chapter(doc, chapter, 3, "归档时写入", &command())
            .is_err()
    );
    let lifecycle = |project: &Project| {
        project
            .db
            .query_row(
                "SELECT lifecycle_state FROM revision_subjects
             WHERE subject_type='work' AND subject_id=?1",
                [&work.id],
                |row| row.get::<_, String>(0),
            )
            .unwrap()
    };
    assert_eq!(lifecycle(&project), "archived");
    drop(project);

    let mut project = fixture.reopen();
    assert_eq!(lifecycle(&project), "archived");
    assert!(project.view().unwrap().works.is_empty());
    assert_eq!(
        project.list_works("新名称").unwrap(),
        std::slice::from_ref(&archived)
    );
    let restored = project
        .set_work_archived(&work.id, archived.updated_at, false, &command())
        .unwrap();
    assert_eq!(restored.archived_at, None);
    assert_eq!(lifecycle(&project), "active");
    assert_eq!(restored.document_id.as_deref(), Some(doc.as_str()));
    let reopened = project.current_work(doc).unwrap();
    assert_eq!(reopened.id, work.id);
    assert_eq!(reopened.chapters[0].id, *chapter);
    assert_eq!(reopened.chapters[0].text, "新稿");
    assert_eq!(reopened.revision, 3);
    assert_eq!(
        project.history_preview(doc, chapter, &named).unwrap(),
        "原稿😀\r\n"
    );
    assert_eq!(
        serde_json::to_value(project.history_list(doc, chapter).unwrap()).unwrap(),
        baseline_history
    );
}

#[test]
fn archive_requires_draft_resolution_and_failed_command_creates_no_receipt() {
    let fixture = Fixture::new();
    let mut project = fixture.create();
    let work = project.create_work("待恢复", &command()).unwrap();
    project
        .stage_checkpoint(Edit {
            document: &work.document_id,
            chapter: Some(&work.chapters[0].id),
            expected: 1,
            text: "未写入稿件",
            command: &command(),
        })
        .unwrap();
    let current = project.list_works("").unwrap().pop().unwrap();
    let archive = command();
    assert!(
        project
            .set_work_archived(&work.id, current.updated_at, true, &archive)
            .is_err()
    );
    assert_eq!(project.list_works("").unwrap(), [current]);
    assert_eq!(project.view().unwrap().drafts.len(), 1);
    assert_eq!(
        project
            .db
            .query_row(
                "SELECT count(*) FROM command_receipts WHERE command_id=?1",
                [&archive],
                |row| row.get::<_, i64>(0),
            )
            .unwrap(),
        0
    );
}

#[test]
fn archive_replay_returns_current_state_and_never_restores_legacy_deletions() {
    let fixture = Fixture::new();
    let mut project = fixture.create();
    let work = project.create_work("重复标题", &command()).unwrap();
    let baseline = project.list_works("").unwrap().pop().unwrap();
    let key = command();
    let archived = project
        .set_work_archived(&work.id, baseline.updated_at, true, &key)
        .unwrap();
    assert_eq!(
        project
            .update_work(&work.id, baseline.updated_at, "过期", "", &command())
            .unwrap_err(),
        CONFLICT,
    );
    assert_eq!(
        project
            .set_work_archived(&work.id, archived.updated_at, false, &key)
            .unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED",
    );
    let new = project.create_work("重复标题", &command()).unwrap();
    assert!(
        project
            .set_work_archived(&work.id, archived.updated_at, false, &command())
            .is_err()
    );
    let renamed = project
        .update_work(&work.id, archived.updated_at, "归档版", "", &command())
        .unwrap();
    let restored = project
        .set_work_archived(&work.id, renamed.updated_at, false, &command())
        .unwrap();
    assert_eq!(
        project
            .set_work_archived(&work.id, baseline.updated_at, true, &key)
            .unwrap(),
        restored
    );

    project
        .db
        .execute(
            "UPDATE works SET deleted_at=updated_at WHERE id=?1",
            [&new.id],
        )
        .unwrap();
    assert_eq!(project.list_works("").unwrap(), [restored]);
    assert!(
        project
            .set_work_archived(&new.id, new.updated_at, false, &command())
            .is_err()
    );
}
