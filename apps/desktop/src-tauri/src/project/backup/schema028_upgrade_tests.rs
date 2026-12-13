//! The real pre-upgrade SQLite backup and offline restore, with registered
//! project and physical path checks on Windows.
use crate::{
    annotations::{self, Action, ChangeRequest, Scope, Selection},
    asset_library::{
        self,
        fixture::{Picker, image, pin_image, pin_version},
    },
    boards, bootstrap, ids,
    manuscripts::Work,
    project::structure::test_dispatch,
    project_workspaces, save, shots, studio_tests,
};
use rusqlite::{Connection, OpenFlags, params};
use serde_json::{Value, from_value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use vss_migration_runner::{ErrorCode, MigrationError, desktop_development};

const OLD: i64 = 27;
const BODY: &str = "甲🌊\r\n归航。\t ";

fn id() -> String {
    ids::new_id().unwrap()
}

fn new_database(root: &Path) -> PathBuf {
    fs::create_dir(root).unwrap();
    fs::create_dir(root.join("data")).unwrap();
    root.join("data/project.sqlite3")
}

fn write_new(path: &Path, bytes: &[u8]) {
    let mut output = fs::File::create_new(path).unwrap();
    output.write_all(bytes).unwrap();
    output.sync_all().unwrap();
}

fn readonly(path: &Path) -> Connection {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn digest(path: &Path) -> String {
    format!("{:x}", Sha256::digest(fs::read(path).unwrap()))
}

fn indexes(db: &Connection) -> i64 {
    db.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE type='index' AND tbl_name='board_items'
         AND name IN ('idx_board_items_asset_version','idx_board_items_story_node')",
        [],
        |row| row.get(0),
    )
    .unwrap()
}

#[cfg(windows)]
struct NativeRegistration {
    profile: PathBuf,
    marker: PathBuf,
    record: PathBuf,
    fingerprints: [String; 2],
}

#[cfg(windows)]
impl NativeRegistration {
    fn create(root: &Path, database: &Path, project: &str) -> (Self, String) {
        use crate::{
            binding::Binding,
            folder::FolderGuard,
            project::{FORMAT, MARKER, Manifest, Project},
        };
        let profile = root.parent().unwrap().join("profile");
        fs::create_dir(&profile).unwrap();
        let marker = root.join(MARKER);
        let bytes = serde_json::to_vec(&Manifest {
            format: FORMAT.into(),
            version: 1,
            project_id: project.into(),
        })
        .unwrap();
        write_new(&marker, &bytes);
        let binding = Binding::register(&profile, root, database, project, "合成升级项目").unwrap();
        let record = profile.join(format!("{project}.dev-project.json"));
        let fingerprints = [digest(&marker), digest(&record)];
        let denied = Project::open(&profile, FolderGuard::open(root).unwrap(), Some(project))
            .err()
            .unwrap();
        assert_eq!(denied, format!("VSS_UPGRADE_REQUIRED:{project}:{OLD}"));
        (
            Self {
                profile,
                marker,
                record,
                fingerprints,
            },
            binding.actor,
        )
    }

    fn keep_original(&self, root: &Path, database: &Path, project: &str) {
        assert_eq!(
            [digest(&self.marker), digest(&self.record)],
            self.fingerprints
        );
        assert_eq!(fs::read_dir(&self.profile).unwrap().count(), 1);
        crate::binding::Binding::read(&self.profile, project)
            .unwrap()
            .verify(root, database)
            .unwrap();
    }
}

fn story_node(db: &Connection, project: &str, actor: &str, work: &Work) -> String {
    let view = test_dispatch(
        db,
        project,
        actor,
        "structure_read",
        &json!({
            "workId":work.id,"documentId":work.document_id
        }),
    )
    .unwrap();
    let edit = |revision: &Value, action| {
        test_dispatch(
            db,
            project,
            actor,
            "structure_edit",
            &json!({"request":{
                "workId":work.id,"documentId":work.document_id,"expectedRevision":revision,
                "commandId":id(),"action":action
            }}),
        )
        .unwrap()
    };
    let template = edit(
        &view["revision"],
        json!({"kind":"createTemplate","name":"合成结构",
        "description":"","levels":["幕","镜头"]}),
    );
    let level = &template["templates"][0]["levels"][0]["id"];
    edit(
        &template["revision"],
        json!({"kind":"create","levelId":level,"parentId":null,
        "data":{"title":"海灯","summary":"","notes":"","attributes":{}}}),
    )["selectedId"]
        .as_str()
        .unwrap()
        .into()
}

struct Scenario {
    work: Work,
    annotations: Scope,
    layout: String,
    note: String,
    node: String,
    board: String,
    card: String,
    shot: String,
    asset: String,
    first_version: String,
    second_version: String,
}

impl Scenario {
    fn create(db: &mut Connection, root: &Path, project: &str, actor: &str) -> Self {
        let work = save::create_work(db, project, actor, "合成海岸", &id()).unwrap();
        let other = save::create_work(db, project, actor, "合成对照稿", &id()).unwrap();
        let doc = &work.document_id;
        let chapter = &work.chapters[0].id;
        let revision = save::save(
            db,
            project,
            actor,
            save::Edit {
                document: doc,
                chapter: Some(chapter),
                expected: work.revision,
                text: BODY,
                command: &id(),
            },
        )
        .unwrap();
        let annotations = Scope {
            work_id: work.id.clone(),
            document_id: doc.clone(),
            expected_revision: revision,
        };
        let note = annotations::change(
            db,
            project,
            actor,
            ChangeRequest {
                work_id: work.id.clone(),
                document_id: doc.clone(),
                expected_revision: revision,
                command_id: id(),
                action: Action::Create {
                    kind: "author_note".into(),
                    body: "核对浪花。".into(),
                    target: Selection {
                        chapter_id: chapter.clone(),
                        start: 1,
                        quote: "🌊".into(),
                    },
                },
            },
        )
        .unwrap()
        .id;
        let prior = json!(project_workspaces::load(db, project, doc).unwrap())["snapshot"].clone();
        let workspace = json!(project_workspaces::commit(db, project, actor, &from_value(json!({
            "projectId":project,"documentId":doc,"expectedSnapshot":prior,"commandId":id(),
            "edit":{"kind":"create","name":"校对与镜头","description":"固定对照稿",
                "preset":{"name":"双窗","profile":"adaptive","geometry":{
                    "tree":{"id":"script","kind":"script"},
                    "slots":[{"role":"navigator","target":{"workId":other.id,"documentId":other.document_id,
                      "chapterId":other.chapters[0].id}}]}}}
        })).unwrap()).unwrap());
        let layout = workspace["layoutId"].as_str().unwrap().to_owned();
        let node = story_node(db, project, actor, &work);

        let mut picker = Picker::default();
        let mut import = |db: &mut Connection, asset: Option<&str>, expected: &Value| {
            let token = picker.choose().unwrap();
            json!(picker.import(db, root, actor, &from_value(json!({
              "projectId":project,"documentId":doc,"token":token["token"],"expectedRevision":expected,
              "commandId":id(),"assetId":asset
            })).unwrap()).unwrap())
        };
        let initial = import(db, None, &json!(0));
        let asset = initial["selectedAssetId"].as_str().unwrap().to_owned();
        let first_version = initial["selectedVersionId"].as_str().unwrap().to_owned();
        let board = id();
        let card = id();
        boards::save(db, project, actor, &from_value(json!({
            "projectId":project,"workId":work.id,"documentId":doc,"expectedRevision":0,"commandId":id(),
            "board":{"id":board,"workId":work.id,"title":"合成分镜板","boardType":"storyboard",
                "view":{"x":0,"y":0,"zoom":100},"connections":[],
                "cards":[{"id":card,"x":0,"y":0,"width":200,"height":146,"nodeId":node,
                    "assetId":asset,"versionId":first_version,
                    "display":{"kind":"shot","title":"合成场景","description":"潮水入画。"}}]}
        })).unwrap(), |db,a,v| pin_image(db, root, project, a, v)).unwrap();
        let shot = id();
        shots::mutate(db, project, actor, &from_value(json!({
            "projectId":project,"workId":work.id,"documentId":doc,"expectedRevision":0,"commandId":id(),
            "action":{"kind":"putShot","shot":{"id":shot,"title":"潮汐远景","sourceType":"board",
                "nodeId":node,"sourceBoardId":board,"sourceItemId":card,"durationMs":1500,
                "productionStatus":"planned","brief":{"shotSize":"远景","cameraAngle":"","movement":"",
                    "lens":"","visual":"潮水入画。","dialogue":"","sound":"","notes":""},
                "pins":[{"assetId":asset,"versionId":first_version,"usageRole":"构图参考"}]}}
        })).unwrap(), |db,a,v| pin_version(db, root, project, a, v)).unwrap();
        let revised = import(db, Some(&asset), &initial["revision"]);
        assert_eq!(revised["selectedAssetId"], asset);
        let second_version = revised["selectedVersionId"].as_str().unwrap().to_owned();
        assert_ne!(first_version, second_version);
        Self {
            work,
            annotations,
            layout,
            note,
            node,
            board,
            card,
            shot,
            asset,
            first_version,
            second_version,
        }
    }

    fn evidence(&self, db: &Connection, project: &str, actor: &str) -> Value {
        let layout = json!(project_workspaces::load(db, project, &self.work.document_id).unwrap());
        assert_eq!(layout["spaces"][0]["layouts"][0]["id"], self.layout);
        assert_eq!(layout["spaces"][0]["layouts"][0]["available"], true);
        let annotation = json!(annotations::list(db, project, actor, &self.annotations).unwrap());
        assert_eq!(annotation[0]["id"], self.note);
        assert_eq!(annotation[0]["start"], 1);
        assert_eq!(annotation[0]["quote"], "🌊");
        let source: String = db.query_row(
            "SELECT f.relative_path FROM production_shots s
             JOIN visual_boards b ON b.project_id=s.project_id AND b.work_id=s.work_id AND b.id=s.source_board_id
             JOIN board_items c ON c.project_id=b.project_id AND c.work_id=b.work_id
                AND c.board_id=b.id AND c.id=s.source_item_id
             JOIN story_nodes n ON n.id=c.node_id AND n.work_id=c.work_id AND n.id=s.node_id
             JOIN shot_asset_pins p ON p.project_id=s.project_id AND p.shot_id=s.id
                AND p.asset_id=c.asset_id AND p.version_id=c.asset_version_id
             JOIN asset_library_versions v ON v.id=p.version_id AND v.project_id=p.project_id AND v.asset_id=p.asset_id
             JOIN assets f ON f.id=v.file_asset_id AND f.project_id=v.project_id
             WHERE s.project_id=?1 AND s.work_id=?2 AND s.id=?3 AND b.id=?4 AND c.id=?5
                AND n.id=?6 AND v.asset_id=?7 AND v.id=?8 AND v.version_no=1 AND c.deleted_at IS NULL
                AND s.deleted_at IS NULL AND n.deleted_at IS NULL AND f.deleted_at IS NULL",
            params![project,self.work.id,self.shot,self.board,self.card,self.node,self.asset,self.first_version],
            |r| r.get(0),
        ).unwrap();
        let receipts: String = db.query_row(
            "SELECT json_group_array(json_object('command',r.command_id,'hash',r.request_hash,'result',json(r.result_json),
                'type',o.target_type,'record',o.target_id,'session',s.id,'transaction',o.transaction_id)
                ORDER BY r.command_id) FROM command_receipts r JOIN edit_operations o
             ON o.id=r.operation_id AND o.project_id=r.project_id AND o.environment_id=r.environment_id
                AND o.command_id=r.command_id AND o.session_id=r.session_id AND o.transaction_id=r.transaction_id
                AND o.operation_group_id=r.operation_group_id
             JOIN edit_sessions s ON s.id=r.session_id AND s.project_id=r.project_id AND s.environment_id=r.environment_id
             WHERE r.project_id=?1 AND s.document_id=?2 AND s.status='closed' AND r.environment_id='development'",
            params![project,self.work.document_id],|r|r.get(0),
        ).unwrap();
        let receipts: Value = serde_json::from_str(&receipts).unwrap();
        for (kind, record) in [
            ("visual_board", &self.board),
            ("production_shot", &self.shot),
        ] {
            assert!(
                receipts
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|receipt| receipt["type"] == kind && receipt["record"] == *record)
            );
        }
        let book = crate::manuscripts::get(db, project, &self.work.document_id).unwrap();
        assert_eq!(book.chapters[0].text.as_bytes(), BODY.as_bytes());
        json!({"layout":layout,"annotations":annotation,"pinnedSource":source,"receipts":receipts,
           "body":book,
           "board":boards::read(db,project,&self.work.id,Some(&self.board)).unwrap(),
           "shots":shots::read(db,project,&self.work.id).unwrap(),"assets":asset_library::read(db,project).unwrap()})
    }
}

#[test]
fn populated_schema027_protects_layout_notes_and_shot_sources_across_upgrade_and_offline_restore() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("origin");
    let path = new_database(&root);
    let project = id();
    bootstrap::initialize(&root, &path, &project, "合成升级项目").unwrap();
    let ctx = bootstrap::context(&root, &path, &project).unwrap();
    let probe = readonly(&path);
    // Use the production Runner for each prior step, stopping only at the
    // committed 027 boundary. Do not synthesize user_version or edit lineage.
    assert!(
        desktop_development::migrate(&ctx, || {
            let user_version: i64 = probe
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
            if user_version == OLD {
                Err(MigrationError {
                    code: ErrorCode::ProjectBusy,
                    detail: "test stops at 027".into(),
                    scope_violations: vec![],
                    backup: None,
                    backup_version: None,
                    last_confirmed_version: None,
                })
            } else {
                Ok(())
            }
        })
        .is_err()
    );
    drop(probe);
    assert_eq!(
        desktop_development::verify(&ctx, || Ok(()))
            .unwrap()
            .version,
        OLD
    );
    #[cfg(windows)]
    let (native, actor) = NativeRegistration::create(&root, &path, &project);
    #[cfg(not(windows))]
    let actor = id();
    let mut db = studio_tests::connect(&path);
    assert_eq!(indexes(&db), 0);
    let scene = Scenario::create(&mut db, &root, &project, &actor);
    let expected = scene.evidence(&db, &project, &actor);
    let source_asset = root.join(expected["pinnedSource"].as_str().unwrap());
    assert_eq!(
        fs::read(&source_asset).unwrap(),
        include_bytes!("../../../../tests/fixtures/shoreline-1.png")
    );
    pin_image(&db, &root, &project, &scene.asset, &scene.second_version).unwrap();
    db.close().unwrap();

    let source_digest = digest(&path);
    #[cfg(windows)]
    let outcome = bootstrap::development::migrate_confirmed(
        &native.profile,
        &crate::folder::FolderGuard::open(&root).unwrap(),
        &project,
        OLD,
        &source_digest,
    )
    .unwrap();
    #[cfg(not(windows))]
    let outcome =
        desktop_development::migrate_confirmed(&ctx, OLD, &source_digest, || Ok(())).unwrap();
    assert_eq!(
        (outcome.from_version, outcome.to_version),
        (OLD, desktop_development::MAXIMUM_SCHEMA)
    );
    let backup = outcome
        .backup
        .expect("027 must have a verified pre-migration copy");
    assert_ne!(digest(&path), source_digest);
    let migrated_digest = digest(&path);
    let preserved = [digest(&backup.backup_path), digest(&backup.manifest_path)];
    let manifest: Value =
        serde_json::from_slice(&fs::read(&backup.manifest_path).unwrap()).unwrap();
    assert_eq!(manifest["schema_version"], OLD);
    assert_eq!(manifest["project_id"], project);
    assert_eq!(manifest["backup_sha256"], preserved[0]);
    let migrated = readonly(&path);
    desktop_development::verify_snapshot(&migrated, &ctx, outcome.to_version).unwrap();
    assert_eq!(indexes(&migrated), 2);
    assert_eq!(scene.evidence(&migrated, &project, &actor), expected);
    pin_image(
        &migrated,
        &root,
        &project,
        &scene.asset,
        &scene.first_version,
    )
    .unwrap();
    pin_image(
        &migrated,
        &root,
        &project,
        &scene.asset,
        &scene.second_version,
    )
    .unwrap();
    drop(migrated);
    #[cfg(windows)]
    {
        let project_store = crate::project::Project::open(
            &native.profile,
            crate::folder::FolderGuard::open(&root).unwrap(),
            Some(&project),
        )
        .unwrap();
        assert_eq!(
            scene.evidence(&project_store.db, &project, &actor),
            expected
        );
        drop(project_store);
        native.keep_original(&root, &path, &project);
    }

    let offline = tmp.path().join("offline-027");
    let offline_path = new_database(&offline);
    let verify_binding = || {
        #[cfg(windows)]
        native.keep_original(&root, &path, &project);
        Ok(())
    };
    desktop_development::restore_backup(&ctx, &backup, &offline_path, verify_binding).unwrap();
    let restored = readonly(&offline_path);
    let offline_ctx = bootstrap::context(&offline, &offline_path, &project).unwrap();
    desktop_development::verify_snapshot(&restored, &offline_ctx, OLD).unwrap();
    assert!(restored.is_readonly(rusqlite::MAIN_DB).unwrap());
    assert_eq!(indexes(&restored), 0);
    assert_eq!(scene.evidence(&restored, &project, &actor), expected);
    assert_eq!(digest(&offline_path), preserved[0]);
    assert!(!offline.join("assets").exists()); // The migration pair preserves the database only.
    let pinned_image_error = || {
        image(
            &restored,
            &offline,
            &project,
            &scene.asset,
            Some(&scene.first_version),
        )
        .err()
        .unwrap()
    };
    assert_eq!(pinned_image_error(), "ASSET_FILE_MISSING");
    let alternative_file: String = restored.query_row(
        "SELECT f.relative_path FROM asset_library_versions v JOIN assets f ON f.project_id=v.project_id
         AND f.id=v.file_asset_id WHERE v.project_id=?1 AND v.asset_id=?2 AND v.id=?3",
        params![project, scene.asset, scene.second_version], |row| row.get(0),
    ).unwrap();
    assert_ne!(alternative_file, expected["pinnedSource"].as_str().unwrap());
    let alternative = include_bytes!("../../../../tests/fixtures/shoreline-2.png");
    fs::create_dir(offline.join("assets")).unwrap();
    write_new(&offline.join("assets/合成海岸.png"), alternative);
    write_new(&offline.join(alternative_file), alternative);
    assert!(
        image(
            &restored,
            &offline,
            &project,
            &scene.asset,
            Some(&scene.second_version)
        )
        .is_ok()
    );
    assert_eq!(pinned_image_error(), "ASSET_FILE_MISSING");
    // Even the expected hash-based basename cannot stand for the pinned file
    // when its contents come from the newer, same-display-name version.
    write_new(
        &offline.join(expected["pinnedSource"].as_str().unwrap()),
        alternative,
    );
    assert_eq!(pinned_image_error(), "ASSET_FILE_CHANGED");
    drop(restored);
    assert!(
        desktop_development::restore_backup(&ctx, &backup, &offline_path, verify_binding).is_err()
    );
    assert_eq!(digest(&offline_path), preserved[0]);
    assert_eq!(digest(&path), migrated_digest);
    assert_eq!(
        [digest(&backup.backup_path), digest(&backup.manifest_path)],
        preserved
    );
    #[cfg(windows)]
    {
        write_new(
            &offline.join(crate::project::MARKER),
            &fs::read(&native.marker).unwrap(),
        );
        let denied = crate::project::Project::open(
            &native.profile,
            crate::folder::FolderGuard::open(&offline).unwrap(),
            Some(&project),
        )
        .err()
        .unwrap();
        assert!(denied.contains("项目路径、文件夹或数据库已变更"));
        native.keep_original(&root, &path, &project);
    }
    assert_eq!(
        fs::read(source_asset).unwrap(),
        include_bytes!("../../../../tests/fixtures/shoreline-1.png")
    );
}
