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
fn importing_survives_failed_post_commit_confirmation_and_reopen() {
    let f = Fixture::new();
    let mut project = f.create();
    // Make only the confirmation read disagree with the bound schema after
    // the import. This connection-local view leaves the actual file intact.
    project
        .db
        .execute_batch(&format!(
            "CREATE TEMP VIEW pragma_user_version AS SELECT CASE WHEN EXISTS(
            SELECT 1 FROM edit_operations WHERE operation_type='work.import'
         ) THEN -1 ELSE {} END AS user_version",
            vss_migration_runner::DESKTOP_MAXIMUM_SCHEMA,
        ))
        .unwrap();
    project.verify().unwrap();
    let request = save::ImportManuscript {
        name: "合成导入".into(),
        chapters: vec![save::ImportChapter {
            title: "序".into(),
            text: "甲\r\n乙\r丙\n".into(),
        }],
        command_id: command(),
    };
    assert_eq!(
        project.import_manuscript(&request).unwrap_err(),
        "MIGRATION_COMMIT_UNKNOWN"
    );
    drop(project);
    let mut reopened = f.reopen();
    let works = reopened.view().unwrap().works;
    assert_eq!(works.len(), 1);
    assert!(works[0].chapters[0].text == request.chapters[0].text);
    let before = reopened.db.total_changes();
    assert_eq!(
        reopened.import_manuscript(&request).unwrap().id,
        works[0].id
    );
    assert_eq!(reopened.db.total_changes(), before);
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

#[test]
fn script_sibling_cannot_redirect_an_export_or_hide_a_draft_in_the_archive() {
    use crate::creative_recovery::{Body, Stage};
    let fixture = Fixture::new();
    let mut project = fixture.create();
    let novel = project.create_work("同名文稿", &command()).unwrap();
    let script = project
        .create_script(&novel.id, "同名文稿", &command())
        .unwrap();
    let [row] = &project.list_works("").unwrap()[..] else {
        panic!("Expected one work")
    };
    assert_eq!(row.document_id.as_deref(), Some(novel.document_id.as_str()));
    let ids = [novel.chapters[0].id.clone()];
    let result = project
        .export_work(&novel.id, &novel.document_id, novel.revision, &ids)
        .unwrap();
    assert_eq!(result.document_id, novel.document_id);
    assert!(
        project
            .export_work(&novel.id, &script.document_id, script.revision, &ids)
            .is_err()
    );
    let mut lines = script.lines.clone();
    lines[0].text = "留存草稿".into();
    project
        .stage_creative(&Stage {
            project_id: project.id().into(),
            command_id: command(),
            body: Body::Screenplay {
                work_id: novel.id.clone(),
                document_id: script.document_id,
                expected_revision: script.revision,
                lines,
            },
        })
        .unwrap();
    let updated = project.list_works("").unwrap().remove(0);
    let attempt = command();
    assert!(
        project
            .set_work_archived(&novel.id, updated.updated_at, true, &attempt)
            .is_err()
    );
    let count: i64 = project
        .db
        .query_row(
            "SELECT count(*) FROM command_receipts WHERE command_id=?1",
            [&attempt],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
    drop(project);
    let view = fixture.reopen().view().unwrap();
    assert_eq!(view.works.len(), 1);
    assert_eq!(view.scripts.len(), 1);
    assert_eq!(view.creative_drafts.len(), 1);
}
