use super::*;
use crate::{asset_library, project_workspaces, prompt_tasks, recovery_read, work_relations};
use rusqlite::params;
use serde_json::{Value, from_value, json};

#[path = "schema028_upgrade_tests.rs"]
mod upgrade;

fn id() -> String {
    ids::new_id().unwrap()
}

fn domains(db: &Connection, project: &str, document: &str) -> Value {
    json!({
        "relations": work_relations::load(db, project, document).unwrap(),
        "prompts": prompt_tasks::load(db, project, document).unwrap(),
        "workspaces": project_workspaces::load(db, project, document).unwrap(),
        "assets": asset_library::read(db, project).unwrap(),
    })
}

fn receipts(db: &Connection, project: &str, document: &str, commands: &[&str]) -> Vec<String> {
    let mut statement = db
        .prepare(
            "SELECT json_object('command',r.command_type,'requestHash',r.request_hash,'operation',o.id,
              'transaction',o.transaction_id,'session',s.id,'target',o.target_id,'targetType',o.target_type,
              'result',json(r.result_json))
             FROM command_receipts r
             JOIN edit_operations o ON o.id=r.operation_id AND o.project_id=r.project_id
               AND o.environment_id=r.environment_id AND o.transaction_id=r.transaction_id
               AND o.session_id=r.session_id AND o.command_id=r.command_id AND o.operation_group_id=r.operation_group_id
             JOIN edit_sessions s ON s.id=r.session_id AND s.project_id=r.project_id AND s.environment_id=r.environment_id
             WHERE r.project_id=?1 AND r.command_id=?2 AND s.document_id=?3
               AND r.environment_id='development' AND s.status='closed'",
        )
        .unwrap();
    commands
        .iter()
        .map(|command| {
            statement
                .query_row(params![project, command, document], |row| row.get(0))
                .unwrap()
        })
        .collect()
}

#[test]
fn restores_schema027_cross_domain_snapshot_without_adopting_the_copy() {
    let fixture = tests::Fixture::new();
    let mut original = fixture.project();
    let project = original.id().to_owned();
    let first = original.create_work("合成原著", &id()).unwrap();
    let next = original.create_work("合成续篇", &id()).unwrap();
    let doc = &first.document_id;
    let chapter = &first.chapters[0].id;
    let manuscript = "甲🌊\r\n归航";
    let revision = original
        .save_text(doc, first.revision, manuscript, &id())
        .unwrap();

    let link_command = id();
    let link = json!(
        original
            .edit_work_relation(
                &from_value(json!({
                    "projectId":project, "documentId":doc, "commandId":link_command,
                    "expectedSnapshot":json!(original.work_relations(doc).unwrap())["snapshot"],
                    "edit":{"kind":"create","source":next.id,"target":first.id,
                            "fields":{"relationType":"续作","description":"同一海湾的下一个故事"}}
                }))
                .unwrap()
            )
            .unwrap()
    );
    let relation = link["id"].as_str().unwrap();

    let prompt_command = id();
    let prompt: prompt_tasks::Request = from_value(json!({
        "projectId":project,"workId":first.id,"documentId":doc,"chapterId":chapter,
        "commandId":prompt_command,"expectedRevision":revision,"start":1,"end":6,
        "selectedText":"🌊\n归航","taskType":"措辞复核","promptText":"核对归航段落。"
    }))
    .unwrap();
    let prompt_id = json!(original.create_prompt_task(&prompt).unwrap())["id"].clone();

    let make_workspace = |project: &Project, command: &str, edit: Value| {
        from_value(json!({
            "projectId":project.id(),"documentId":doc,"commandId":command,
            "expectedSnapshot":json!(project.project_workspaces(doc).unwrap())["snapshot"],
            "edit":edit
        }))
        .unwrap()
    };
    let workspace_command = id();
    let workspace = json!(
        original
            .edit_project_workspace(&make_workspace(
                &original,
                &workspace_command,
                json!({"kind":"create","name":"海湾校稿","description":"对照两个作品",
                      "preset":{"name":"双窗","profile":"adaptive","geometry":{
                         "tree":{"id":"split","axis":"x","ratio":0.42,"first":{"id":"ref","kind":"preview"},
                                 "second":{"id":"script","kind":"script"}},
                         "slots":[{"role":"navigator","target":{"workId":next.id,
                                   "documentId":next.document_id,"chapterId":next.chapters[0].id}}]
                      }}})
            ))
            .unwrap()
    );
    let workspace_id = workspace["id"].as_str().unwrap();
    let original_layout = workspace["layoutId"].as_str().unwrap();
    let add_layout_command = id();
    let alternative = json!(
        original
            .edit_project_workspace(&make_workspace(
                &original,
                &add_layout_command,
                json!({"kind":"add","id":workspace_id,"preset":{"name":"单窗","profile":"single",
                       "geometry":{"tree":{"id":"script","kind":"script"}}}})
            ))
            .unwrap()
    );
    let other_layout = alternative["layoutId"].as_str().unwrap();

    let png = include_bytes!("../../../../tests/fixtures/shoreline-1.png");
    let image = fixture.destination.join("合成校样.png");
    fs::write(&image, png).unwrap();
    let import_command = id();
    let asset_revision = json!(original.read_asset_library().unwrap())["revision"].clone();
    let imported = json!(
        original
            .import_asset(
                &from_value(json!({
                    "projectId":project,"documentId":doc,"expectedRevision":asset_revision,
                    "commandId":import_command,"token":id(),"assetId":null
                }))
                .unwrap(),
                &asset_library::Selected::open(image).unwrap()
            )
            .unwrap()
    );
    let asset = imported["selectedAssetId"].as_str().unwrap();
    let version = imported["selectedVersionId"].as_str().unwrap();
    let reference_command = id();
    let reference = id();
    original
        .mutate_asset_library(
            &from_value(json!({
                "projectId":project,"documentId":doc,"expectedRevision":imported["revision"],
                "commandId":reference_command,"action":{"kind":"addReference","reference":{
                   "id":reference,"assetId":asset,"targetType":"work","targetId":next.id,"usageRole":"校样"
                }}
            }))
            .unwrap(),
        )
        .unwrap();
    let commands = [
        link_command.as_str(),
        &prompt_command,
        &workspace_command,
        &add_layout_command,
        &import_command,
        &reference_command,
    ];
    let expected = domains(&original.db, &project, doc);
    let saved_receipts = receipts(&original.db, &project, doc, &commands);
    let flag = AtomicBool::new(false);
    let backup = original
        .create_backup(&fixture.profile, &fixture.destination(), &flag)
        .unwrap();
    assert!(backup.schema >= 27);
    let index_before = fs::read(backup.path.join(INDEX)).unwrap();

    let later_edit = "源项目之后修改的正文";
    original
        .save_text(doc, revision, later_edit, &id())
        .unwrap();
    let select = id();
    original
        .edit_project_workspace(&make_workspace(
            &original,
            &select,
            json!({"kind":"select","id":workspace_id,"layout":other_layout}),
        ))
        .unwrap();
    drop(original);
    let reopened = Project::open(
        &fixture.profile,
        FolderGuard::open(&fixture.root).unwrap(),
        Some(&project),
    )
    .unwrap();
    assert_eq!(
        reopened.current_work(doc).unwrap().chapters[0].text,
        later_edit
    );
    let current = domains(&reopened.db, &project, doc);
    assert_eq!(current["prompts"]["tasks"][0]["sourceState"], "changed");
    assert_eq!(
        current["workspaces"]["spaces"][0]["layouts"][0]["id"],
        other_layout
    );
    let binding_path = fixture.profile.join(format!("{project}.dev-project.json"));
    let binding_before = fs::read(&binding_path).unwrap();
    let source_before = fs::read(fixture.root.join(DATABASE)).unwrap();
    let restore_destination = fixture.destination.join("独立恢复");
    fs::create_dir(&restore_destination).unwrap();
    let restored = reopened
        .restore_backup(
            &fixture.profile,
            &FolderGuard::open(&backup.path).unwrap(),
            &FolderGuard::open(&restore_destination).unwrap(),
            &backup.manifest_sha256,
            &flag,
        )
        .unwrap();
    drop(reopened);
    assert_ne!(restored.path, fixture.root);
    assert_ne!(restored.path, backup.path.join(PAYLOAD));
    assert_eq!(
        fs::read(fixture.root.join(DATABASE)).unwrap(),
        source_before
    );
    assert_eq!(fs::read(&binding_path).unwrap(), binding_before);
    assert_eq!(fs::read(backup.path.join(INDEX)).unwrap(), index_before);
    assert_eq!(
        fs::read(restored.path.join(DATABASE)).unwrap(),
        fs::read(backup.path.join(PAYLOAD).join(DATABASE)).unwrap()
    );

    let restored_root = FolderGuard::open(restored.path.parent().unwrap()).unwrap();
    let copy = verify_preservation(
        &restored_root,
        &project,
        Some(&backup.manifest_sha256),
        &flag,
    )
    .unwrap();
    assert!(copy.db.is_readonly(rusqlite::MAIN_DB).unwrap());
    let actual = domains(&copy.db, &project, doc);
    assert_eq!(actual, expected);
    assert_eq!(actual["relations"]["links"][0]["id"], relation);
    assert_eq!(actual["relations"]["links"][0]["source"], next.id);
    assert_eq!(actual["prompts"]["tasks"][0]["id"], prompt_id);
    assert_eq!(actual["prompts"]["tasks"][0]["selectedText"], "🌊\n归航");
    assert_eq!(actual["prompts"]["tasks"][0]["sourceState"], "unchanged");
    let layout = &actual["workspaces"]["spaces"][0]["layouts"][0];
    assert_eq!(layout["id"], original_layout);
    assert_eq!(layout["active"], true);
    assert_eq!(
        layout["geometry"]["slots"][0]["target"]["documentId"],
        next.document_id
    );
    assert_eq!(actual["assets"]["references"][0]["id"], reference);
    assert_eq!(actual["assets"]["references"][0]["targetId"], next.id);
    assert_eq!(receipts(&copy.db, &project, doc, &commands), saved_receipts);
    assert!(
        !copy
            .db
            .prepare("SELECT 1 FROM command_receipts WHERE project_id=?1 AND command_id=?2")
            .unwrap()
            .exists(params![project, select])
            .unwrap()
    );
    let pinned_path: String = copy.db.query_row(
        "SELECT a.relative_path FROM asset_library_versions v JOIN assets a
         ON a.id=v.file_asset_id AND a.project_id=v.project_id WHERE v.project_id=?1 AND v.asset_id=?2 AND v.id=?3",
        params![project, asset, version], |r| r.get(0),
    ).unwrap();
    assert_eq!(fs::read(restored.path.join(pinned_path)).unwrap(), png);
    let reader = recovery_read::Reader::new(&copy.db, &project).unwrap();
    let selection = recovery_read::Selection {
        state: recovery_read::State {
            target: recovery_read::Target::Novel {
                work_id: first.id,
                document_id: doc.clone(),
            },
            history_id: None,
        },
        unit_id: chapter.clone(),
    };
    assert_eq!(reader.text(&selection).unwrap().text, manuscript);
    copy.revalidate(&restored_root, &flag).unwrap();
    drop(copy);
    let denied = Project::open(
        &fixture.profile,
        FolderGuard::open(&restored.path).unwrap(),
        Some(&project),
    )
    .err()
    .unwrap();
    assert!(denied.contains("项目路径、文件夹或数据库已变更"));
    assert_eq!(
        Binding::read(&fixture.profile, &project).unwrap().path,
        fixture.root
    );
}
