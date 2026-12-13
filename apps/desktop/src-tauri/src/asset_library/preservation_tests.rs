use super::{ImportRequest, Selected};
use crate::{folder::FolderGuard, ids, project::Project};
use rusqlite::{Connection, OpenFlags, params};
use serde_json::{from_value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path, sync::atomic::AtomicBool};

fn id() -> String {
    ids::new_id().unwrap()
}

fn import(
    project: &mut Project,
    doc: &str,
    source: &Path,
    bytes: &[u8],
    previous: Option<&str>,
) -> (String, String) {
    fs::write(source, bytes).unwrap();
    let request = ImportRequest {
        project_id: project.id().to_owned(),
        document_id: doc.to_owned(),
        expected_revision: project.read_asset_library().unwrap().revision,
        command_id: id(),
        token: id(),
        asset_id: previous.map(str::to_owned),
    };
    let graph = project
        .import_asset(&request, &Selected::open(source.into()).unwrap())
        .unwrap();
    (
        graph.selected_asset_id.unwrap(),
        graph.selected_version_id.unwrap(),
    )
}

#[test]
fn production_image_versions_survive_registered_reopen_and_verified_restore() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("project");
    let profile = tmp.path().join("profile");
    let backups = tmp.path().join("backups");
    let restores = tmp.path().join("restores");
    for path in [&root, &profile, &backups, &restores] {
        fs::create_dir(path).unwrap();
    }
    let mut project =
        Project::create(&profile, FolderGuard::open(&root).unwrap(), "海岸资料").unwrap();
    let project_id = project.id().to_owned();
    let work = project.create_work("合成项目", &id()).unwrap();
    let source = tmp.path().join("shoreline.png");
    let first_bytes = include_bytes!("../../../tests/fixtures/shoreline-1.png");
    let second_bytes = include_bytes!("../../../tests/fixtures/shoreline-2.png");
    let (asset, v1) = import(&mut project, &work.document_id, &source, first_bytes, None);

    let map_command = id();
    let atlas_command = id();
    let board_command = id();
    let shot_command = id();
    let snapshot = json!(project.image_map_directory().unwrap())["snapshot"].clone();
    let map = project.image_map_commit(&work.document_id,from_value(json!({
        "projectId":project_id,"workId":work.id,"commandId":map_command, "snapshot":snapshot,
        "edit":{"kind":"createMap","fields":{"name":"海岸地图","description":"","worldId":null,"loreEntityId":null},
                "image":{"assetId":asset,"assetVersionId":v1}}
    })).unwrap()).unwrap();
    let map_id = json!(map)["receipt"]["recordId"]
        .as_str()
        .unwrap()
        .to_owned();
    let snapshot = json!(project.atlas_directory().unwrap())["snapshot"].clone();
    let atlas = project.atlas_commit(&work.document_id, from_value(json!({
        "projectId":project_id,"workId":work.id,"commandId":atlas_command,"snapshot":snapshot,
        "edit":{"kind":"createAtlas","name":"海岸图集","mapId":map_id}
    })).unwrap()).unwrap();
    let atlas_id = json!(atlas)["receipt"]["recordId"]
        .as_str()
        .unwrap()
        .to_owned();
    let board = id();
    let card = id();
    project
        .save_visual_board(
            &from_value(json!({
                "projectId":project_id,"workId":work.id,"documentId":work.document_id,
                "expectedRevision":0,"commandId":board_command,
                "board":{"id":board,"title":"海岸故事板","workId":work.id,"boardType":"storyboard",
                         "view":{"x":0,"y":0,"zoom":100},"connections":[],
                         "cards":[{"id":card,"x":0,"y":0,"width":200,"height":146,"nodeId":null,
                                   "assetId":asset,"versionId":v1,
                                   "display":{"kind":"shot","title":"海岸参考","description":""}}]}
            }))
            .unwrap(),
        )
        .unwrap();
    let shot = id();
    project.edit_shot_list(&from_value(json!({
        "projectId":project_id,"workId":work.id,"documentId":work.document_id,
        "expectedRevision":0,"commandId":shot_command,
        "action":{"kind":"putShot","shot":{"id":shot,"title":"海岸远景","sourceType":"board",
                  "nodeId":null,"sourceBoardId":board,"sourceItemId":card,"durationMs":1500,
                  "productionStatus":"planned","brief":{"shotSize":"远景","cameraAngle":"","movement":"",
                  "lens":"","visual":"潮线","dialogue":"","sound":"","notes":""},
                  "pins":[{"assetId":asset,"versionId":v1,"usageRole":"画面参考"}]}}
    })).unwrap()).unwrap();

    let (same_asset, v2) = import(
        &mut project,
        &work.document_id,
        &source,
        second_bytes,
        Some(&asset),
    );
    assert_eq!(same_asset, asset);
    assert_ne!(v1, v2);
    drop(project);
    let project = Project::open(
        &profile,
        FolderGuard::open(&root).unwrap(),
        Some(&project_id),
    )
    .unwrap();
    let cancel = AtomicBool::new(false);
    let saved = project
        .create_backup(&profile, &FolderGuard::open(&backups).unwrap(), &cancel)
        .unwrap();
    let backup = FolderGuard::open(&saved.path).unwrap();
    let verified = project.verify_backup(&profile, &backup).unwrap();
    let restored = project
        .restore_backup(
            &profile,
            &backup,
            &FolderGuard::open(&restores).unwrap(),
            &verified.manifest_sha256,
            &cancel,
        )
        .unwrap();
    let db = Connection::open_with_flags(
        restored.path.join("data/project.sqlite3"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
    let pins = db
        .prepare(
            "SELECT 1 FROM image_maps m
         JOIN map_atlases a ON a.project_id=m.project_id AND a.map_id=m.id
             AND a.asset_id=m.asset_id AND a.asset_version_id=m.asset_version_id
         JOIN board_items c ON c.project_id=m.project_id AND c.asset_id=m.asset_id
             AND c.asset_version_id=m.asset_version_id
         JOIN production_shots s ON s.project_id=c.project_id AND s.source_item_id=c.id
             AND s.source_board_id=c.board_id AND s.work_id=c.work_id
         JOIN shot_asset_pins p ON p.project_id=s.project_id AND p.shot_id=s.id
             AND p.asset_id=m.asset_id AND p.version_id=m.asset_version_id
         WHERE m.id=?1 AND a.id=?2 AND c.id=?3 AND c.board_id=?4 AND s.id=?5
             AND s.work_id=?6 AND m.project_id=?7 AND m.asset_id=?8 AND m.asset_version_id=?9",
        )
        .unwrap()
        .exists(params![
            map_id, atlas_id, card, board, shot, work.id, project_id, asset, v1
        ])
        .unwrap();
    assert!(pins);
    let receipts:i64 = db.query_row("SELECT count(*) FROM command_receipts r JOIN edit_sessions e
          ON e.id=r.session_id AND e.project_id=r.project_id JOIN edit_operations o ON o.id=r.operation_id
          AND o.transaction_id=r.transaction_id AND o.session_id=e.id
          WHERE e.document_id=? AND e.project_id=? AND e.status='closed' AND r.command_id IN (?,?,?,?)",
          params![work.document_id,project_id,map_command,atlas_command,board_command,shot_command],|r|r.get(0)).unwrap();
    assert_eq!(receipts, 4);
    for (version, ordinal, expected) in [
        (&v1, 1, first_bytes.as_slice()),
        (&v2, 2, second_bytes.as_slice()),
    ] {
        let (path, hash): (String, String) = db
            .query_row(
                "SELECT f.relative_path,f.hash FROM asset_library_versions v
            JOIN assets f ON f.id=v.file_asset_id AND f.project_id=v.project_id
            WHERE v.project_id=? AND v.asset_id=? AND v.id=? AND v.version_no=?",
                params![project_id, asset, version, ordinal],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(hash, format!("{:x}", Sha256::digest(expected)));
        assert_eq!(fs::read(restored.path.join(path)).unwrap(), expected);
    }
}
