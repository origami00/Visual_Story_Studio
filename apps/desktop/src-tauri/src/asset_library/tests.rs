use super::*;
use sha2::{Digest, Sha256};
use std::{cell::RefCell, collections::BTreeMap};

const PROJECT: &str = "11111111-2222-4333-8444-000000002001";
const ACTOR: &str = "11111111-2222-4333-8444-000000002002";
const WORK: &str = "11111111-2222-4333-8444-000000002003";
const DOCUMENT: &str = "11111111-2222-4333-8444-000000002004";
const FOREIGN: &str = "11111111-2222-4333-8444-000000002005";
const FOREIGN_WORK: &str = "11111111-2222-4333-8444-000000002006";

fn fixture() -> Connection {
    // Use a real current desktop schema. Older 016-only fixtures do not have
    // the project-scoped targets needed to exercise cross-domain references.
    let (db, _) = crate::studio_tests::migrated_memory();
    seed(&db);
    db
}

fn seed(db: &Connection) {
    db.execute(
        "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,'合成',1,1),(?2,'隔离',1,1)",
        params![PROJECT, FOREIGN],
    )
    .unwrap();
    db.execute("INSERT INTO works(id,project_id,name,created_at,updated_at) VALUES(?1,?2,'本作品',1,1),(?3,?4,'其他',1,1)",
        params![WORK,PROJECT,FOREIGN_WORK,FOREIGN]).unwrap();
    db.execute("INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES(?1,?2,'当前文档',1,1)",params![DOCUMENT,WORK]).unwrap();
}

fn input(bytes: &[u8]) -> Input {
    let media = media::identify(bytes);
    Input {
        recovered: false,
        name: "同名输入.bin".into(),
        size: bytes.len() as u64,
        sha256: format!("{:x}", Sha256::digest(bytes)),
        media,
        dimensions: media::dimensions(media.mime, bytes),
    }
}

fn importing(revision: i64, asset_id: Option<String>) -> ImportRequest {
    ImportRequest {
        project_id: PROJECT.into(),
        document_id: DOCUMENT.into(),
        expected_revision: revision,
        command_id: ids::new_id().unwrap(),
        token: ids::new_id().unwrap(),
        asset_id,
    }
}

fn editing(revision: i64, action: Value) -> Request {
    serde_json::from_value(
        json!({"projectId":PROJECT,"documentId":DOCUMENT,"expectedRevision":revision,
        "commandId":ids::new_id().unwrap(),"action":action}),
    )
    .unwrap()
}

fn digest(raw: &[u8]) -> String {
    format!("{:x}", Sha256::digest(raw))
}

fn files(
    already: &RefCell<BTreeMap<String, Vec<u8>>>,
    file: &Physical,
    create: bool,
    bytes: &[u8],
) -> Result<(), String> {
    let mut existing = already.borrow_mut();
    if create {
        existing
            .entry(file.relative.clone())
            .or_insert_with(|| bytes.to_vec());
    }
    let stored = existing.get(&file.relative).ok_or(MISSING)?;
    require(digest(stored) == file.sha256, CHANGED)
}

#[test]
fn restores_a_missing_version_once_and_checks_scope_before_touching_files() {
    let mut db = fixture();
    let original = b"original registered asset";
    let stored = RefCell::new(BTreeMap::new());
    let imported = import(
        &mut db,
        ACTOR,
        &importing(0, None),
        &input(original),
        |file, create| files(&stored, file, create, original),
    )
    .unwrap();
    let asset = imported.selected_asset_id.unwrap();
    let version = imported.selected_version_id.unwrap();
    stored.borrow_mut().clear();
    let verify = editing(
        1,
        json!({"kind":"verifyAsset","id":asset,"versionId":version}),
    );
    let missing = mutate(&mut db, ACTOR, &verify, |physical| {
        files(&stored, physical, false, b"")
    })
    .unwrap();
    assert_eq!(missing.versions[0]["availability"], "missing");
    let command = ids::new_id().unwrap();
    let mut payload = json!({
        "projectId":PROJECT,"documentId":DOCUMENT,"expectedRevision":2,"commandId":command,
        "assetId":asset,"versionId":version,"token":ids::new_id().unwrap()
    });
    fn restore_request(payload: &Value) -> restore::Request {
        serde_json::from_value(payload.clone()).unwrap()
    }
    let request = restore_request(&payload);
    payload["projectId"] = json!(FOREIGN);
    assert_eq!(
        restore::restore(&mut db, ACTOR, &restore_request(&payload), |_| panic!())
            .err()
            .unwrap(),
        SCOPE
    );
    payload["projectId"] = json!(PROJECT);
    payload["expectedRevision"] = json!(1);
    assert_eq!(
        restore::restore(&mut db, ACTOR, &restore_request(&payload), |_| panic!())
            .err()
            .unwrap(),
        "REVISION_CONFLICT"
    );

    db.execute_batch("CREATE TEMP TRIGGER reject_restore BEFORE INSERT ON command_receipts
        WHEN NEW.command_type='asset.restore_file' BEGIN SELECT RAISE(ABORT,'simulated write failure'); END;").unwrap();
    let restore_bytes = |file: &Physical| files(&stored, file, true, original);
    assert!(restore::restore(&mut db, ACTOR, &request, restore_bytes).is_err());
    let interrupted = read(&db, PROJECT).unwrap();
    assert_eq!(interrupted.revision, 2);
    assert_eq!(interrupted.versions, missing.versions);
    assert_eq!(stored.borrow().len(), 1);

    db.execute_batch("DROP TRIGGER reject_restore;").unwrap();
    let completed = restore::restore(&mut db, ACTOR, &request, restore_bytes).unwrap();
    assert_eq!(completed.revision, 3);
    assert_eq!(completed.versions, imported.versions);
    assert_eq!(
        restore::restore(&mut db, ACTOR, &request, |_| panic!())
            .unwrap()
            .revision,
        3
    );
    payload["commandId"] = json!(ids::new_id().unwrap());
    payload["expectedRevision"] = json!(3);
    assert_eq!(
        restore::restore(&mut db, ACTOR, &restore_request(&payload), |_| panic!())
            .err()
            .unwrap(),
        "ASSET_RESTORE_NOT_MISSING"
    );
    let operations: i64 = db.query_row(
        "SELECT count(*) FROM edit_operations WHERE target_type='asset_version' AND target_id=?1 AND operation_type='asset.restore_file'",
        [version],
        |row| row.get(0)
    ).unwrap();
    assert_eq!(operations, 1);
}

#[test]
fn same_names_distinct_bytes_and_repeated_content_reuse_immutable_files() {
    let mut db = fixture();
    let stored = RefCell::new(BTreeMap::new());
    let bytes1 = b"first synthetic file";
    let bytes2 = b"other synthetic file";
    let ingest = |db: &mut Connection, request: &ImportRequest, bytes: &[u8]| {
        import(db, ACTOR, request, &input(bytes), |file, create| {
            files(&stored, file, create, bytes)
        })
    };
    let original = importing(0, None);
    let first = ingest(&mut db, &original, bytes1).unwrap();
    let asset = first.selected_asset_id.unwrap();
    let initial = first.selected_version_id.unwrap();
    assert_eq!(ingest(&mut db, &original, bytes1).unwrap().revision, 1);
    let duplicate = ingest(&mut db, &importing(1, None), bytes1).unwrap();
    assert_eq!(duplicate.selected_asset_id.as_deref(), Some(asset.as_str()));
    assert_eq!(stored.borrow().len(), 1);
    let distinct = ingest(&mut db, &importing(2, None), bytes2).unwrap();
    assert_ne!(distinct.selected_asset_id.as_deref(), Some(asset.as_str()));
    let updated = ingest(&mut db, &importing(3, Some(asset.clone())), bytes2).unwrap();
    let newest = updated.selected_version_id.unwrap();
    assert_ne!(newest, initial);
    assert_eq!(stored.borrow().len(), 2);
    let (_, before) = storage::resolve(&db, PROJECT, &asset, Some(&initial)).unwrap();
    let (_, after) = storage::resolve(&db, PROJECT, &asset, Some(&newest)).unwrap();
    assert_eq!(stored.borrow()[&before.relative], bytes1);
    assert_eq!(stored.borrow()[&after.relative], bytes2);
    assert!(storage::resolve(&db, FOREIGN, &asset, Some(&newest)).is_err());
    assert_eq!(
        updated
            .versions
            .iter()
            .filter(|row| row["assetId"] == asset)
            .count(),
        2
    );
}

#[test]
fn files_survive_receipt_failure_and_the_same_command_can_retry() {
    let mut db = fixture();
    let stored = RefCell::new(BTreeMap::new());
    let bytes = b"retained synthetic evidence";
    let request = importing(0, None);
    db.execute_batch(
        "CREATE TRIGGER synthetic_fail BEFORE INSERT ON command_receipts
        WHEN NEW.command_type='asset.import' BEGIN SELECT RAISE(ABORT,'synthetic'); END;",
    )
    .unwrap();
    assert!(
        import(&mut db, ACTOR, &request, &input(bytes), |file, create| {
            files(&stored, file, create, bytes)
        })
        .is_err()
    );
    assert_eq!(stored.borrow().len(), 1);
    assert!(read(&db, PROJECT).unwrap().assets.is_empty());
    db.execute_batch("DROP TRIGGER synthetic_fail").unwrap();
    let saved = import(&mut db, ACTOR, &request, &input(bytes), |file, create| {
        files(&stored, file, create, bytes)
    })
    .unwrap();
    assert_eq!(saved.revision, 1);
    let asset = saved.selected_asset_id.unwrap();
    assert_eq!(stored.borrow().len(), 1);
    let attach = |target| {
        json!({"kind":"addReference","reference":{"id":ids::new_id().unwrap(),"assetId":asset,
        "targetType":"work","targetId":target,"usageRole":"参考"}})
    };
    assert_eq!(
        mutate(
            &mut db,
            ACTOR,
            &editing(1, attach(FOREIGN_WORK)),
            |_| Ok(())
        )
        .err()
        .as_deref(),
        Some(SCOPE)
    );
    let valid = mutate(&mut db, ACTOR, &editing(1, attach(WORK)), |_| Ok(())).unwrap();
    assert_eq!(valid.references[0]["targetId"], WORK);
    let result = mutate(
        &mut db,
        ACTOR,
        &editing(2, json!({"kind":"verifyAsset","id":asset})),
        |_| Err(CHANGED.into()),
    )
    .unwrap();
    assert_eq!(result.assets[0]["availability"], "hash_mismatch");
    assert_eq!(stored.borrow().len(), 1);
}

#[test]
fn media_preview_filters_active_formats_and_bounds_decoded_size() {
    assert_eq!(
        media::identify(b"<svg><script>ignored</script></svg>").kind,
        "attachment"
    );
    assert_eq!(media::identify(b"1234ftypisom").mime, "video/mp4");
    assert_eq!(media::identify(b"RIFF9999WAVE").mime, "audio/wav");
    let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
    png.extend_from_slice(&[0, 0, 0, 4, 0, 0, 0, 5]);
    assert_eq!(media::identify(&png).mime, "image/png");
    assert_eq!(media::dimensions("image/png", &png), Some((4, 5)));
    png[16] = 0xff;
    assert_eq!(media::dimensions("image/png", &png), None);
    assert_eq!(media::dimensions("image/jpeg", &png), None);
    assert_eq!(media::encode(b"ab\x00\xff"), "YWIA/w==");
    let mut frames = b"GIF89a\x01\x00\x01\x00\x00\x00\x00".to_vec();
    let frame = b"\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x00";
    frames.extend_from_slice(frame);
    frames.push(0x3b);
    assert!(media::static_image("image/gif", &frames));
    frames.pop();
    frames.extend_from_slice(frame);
    frames.push(0x3b);
    assert!(!media::static_image("image/gif", &frames));
}

#[test]
fn archived_document_and_retargeted_receipts_cannot_authorize_asset_writes() {
    let mut db = fixture();
    let bytes = b"synthetic scope proof";
    let job = importing(0, None);
    db.execute(
        "UPDATE documents SET status='archived' WHERE id=?1",
        [DOCUMENT],
    )
    .unwrap();
    let ingest = |db: &mut Connection| {
        import(db, ACTOR, &job, &input(bytes), |_, _| {
            panic!("unauthorized file operation")
        })
    };
    assert!(ingest(&mut db).is_err());
    assert!(
        read(&db, PROJECT)
            .unwrap()
            .targets
            .iter()
            .all(|row| row["id"] != DOCUMENT)
    );
    db.execute(
        "UPDATE documents SET status='draft' WHERE id=?1",
        [DOCUMENT],
    )
    .unwrap();
    let stored = RefCell::new(BTreeMap::new());
    let saved = import(&mut db, ACTOR, &job, &input(bytes), |file, create| {
        files(&stored, file, create, bytes)
    })
    .unwrap();
    assert_eq!(saved.revision, 1);
    db.execute(
        "UPDATE edit_operations SET target_id=?1 WHERE command_id=?2",
        params![ids::new_id().unwrap(), job.command_id],
    )
    .unwrap();
    assert_eq!(
        ingest(&mut db).err().as_deref(),
        Some("MIGRATION_SQL_FAILED")
    );
    assert_eq!(read(&db, PROJECT).unwrap().revision, 1);
    assert_eq!(stored.borrow().len(), 1);
}

#[test]
fn interrupted_deposit_can_be_registered_by_a_fresh_command_after_reopening() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("synthetic.sqlite");
    fixture()
        .execute("VACUUM INTO ?1", [path.to_str().unwrap()])
        .unwrap();
    let mut db = Connection::open(&path).unwrap();
    let original = importing(0, None);
    let bytes = b"synthetic offline receipt failure";
    let given = input(bytes);
    let relative = format!("assets/{}", given.deposit_name());
    let physical = temp.path().join(&relative);
    std::fs::create_dir(temp.path().join("assets")).unwrap();
    let deposit = |p: &Physical, create: bool| {
        use std::io::Write;
        require(p.relative == relative, INVALID)?;
        if create {
            match std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&physical)
            {
                Ok(mut out) => out.write_all(bytes).unwrap(),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("{e}"),
            }
        }
        require(
            digest(&std::fs::read(&physical).unwrap()) == p.sha256,
            CHANGED,
        )
    };
    db.execute_batch("CREATE TRIGGER fail_once BEFORE INSERT ON command_receipts BEGIN SELECT RAISE(ABORT,'synthetic'); END").unwrap();
    assert!(import(&mut db, ACTOR, &original, &given, deposit).is_err());
    drop(db);
    let mut db = Connection::open(path).unwrap();
    assert_eq!(read(&db, PROJECT).unwrap().revision, 0);
    assert_eq!(std::fs::read(&physical).unwrap(), bytes);
    db.execute_batch("DROP TRIGGER fail_once; PRAGMA foreign_keys=ON")
        .unwrap();
    let new = importing(0, None);
    let receipt = import(&mut db, ACTOR, &new, &given, deposit).unwrap();
    assert_ne!(new.command_id, original.command_id);
    assert_eq!(
        receipt.selected_asset_id.as_deref(),
        Some(new.command_id.as_str())
    );
    assert_eq!(
        import(&mut db, ACTOR, &new, &given, deposit)
            .unwrap()
            .revision,
        1
    );
    assert_eq!(
        std::fs::read_dir(temp.path().join("assets"))
            .unwrap()
            .count(),
        1
    );
    std::fs::write(&physical, b"changed source held for investigation").unwrap();
    let other = importing(1, None);
    assert_eq!(
        import(&mut db, ACTOR, &other, &given, deposit)
            .err()
            .as_deref(),
        Some(CHANGED)
    );
    assert_eq!(read(&db, PROJECT).unwrap().revision, 1);
    assert_eq!(
        std::fs::read(&physical).unwrap(),
        b"changed source held for investigation"
    );
}

#[cfg(windows)]
#[test]
fn offline_native_selection_revalidates_unregistered_content_and_retains_foreign_files() {
    let temp = tempfile::tempdir().unwrap();
    let root_path = temp.path().join("project");
    let assets = root_path.join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    std::fs::create_dir(root_path.join("data")).unwrap();
    let root = crate::folder::FolderGuard::open(&root_path).unwrap();
    let mut db = fixture();
    let bytes = b"retained after original source disappeared";
    let given = input(bytes);
    let key = given.deposit_name();
    let path = assets.join(&key);
    std::fs::write(&path, bytes).unwrap();
    std::fs::write(assets.join("personal.bin"), bytes).unwrap();
    let wrong = assets.join(format!("vss-{}.bin", "f".repeat(64)));
    std::fs::write(&wrong, b"unrelated bytes").unwrap();
    let list = serde_json::to_value(list_candidates(&db, &root, PROJECT).unwrap()).unwrap();
    assert_eq!(list["candidates"].as_array().unwrap().len(), 1);
    assert_eq!(list["candidates"][0]["key"], key);
    assert_eq!(list["rejected"], 1);
    assert!(select_candidate(&db, &root, PROJECT, "../personal.bin").is_err());
    std::fs::write(&path, b"changed since enumeration").unwrap();
    assert!(select_candidate(&db, &root, PROJECT, &key).is_err());
    std::fs::write(&path, bytes).unwrap();
    let selected = select_candidate(&db, &root, PROJECT, &key).unwrap();
    assert!(std::fs::write(&path, b"changed while selected").is_err());
    let request = importing(0, None);
    let result = import_selected(&mut db, &root, ACTOR, &request, &selected).unwrap();
    assert_eq!(result.revision, 1);
    drop(selected);
    assert!(select_candidate(&db, &root, PROJECT, &key).is_err());
    assert_eq!(std::fs::read(assets.join("personal.bin")).unwrap(), bytes);
    assert_eq!(std::fs::read(wrong).unwrap(), b"unrelated bytes");
}

#[test]
fn an_explicit_recovery_records_the_selected_deposit_even_with_a_matching_legacy_file() {
    let mut db = fixture();
    let stored = RefCell::new(BTreeMap::new());
    let bytes = b"duplicate historical representation";
    // 005 rows can predate both the library and the new deposit naming convention.
    let old = ids::new_id().unwrap();
    let path = format!("assets/{old}.bin");
    let hash = digest(bytes);
    db.execute("INSERT INTO assets(id,project_id,asset_type,file_name,relative_path,mime_type,file_size,hash,availability_status,created_at,updated_at)
        VALUES(?1,?2,'attachment','old.bin',?3,'application/octet-stream',?4,?5,'available',1,1)",params![old,PROJECT,path,bytes.len() as i64,hash]).unwrap();
    db.execute("INSERT INTO asset_library_items(asset_id,project_id,title,created_at,updated_at) VALUES(?1,?2,'old',1,1)",params![old,PROJECT]).unwrap();
    db.execute("INSERT INTO asset_library_versions(id,asset_id,project_id,file_asset_id,version_no,source_name,created_at)
        VALUES(?1,?1,?2,?1,1,'old.bin',1)",params![old,PROJECT]).unwrap();
    stored.borrow_mut().insert(path.clone(), bytes.to_vec());
    let mut given = input(bytes);
    given.recovered = true;
    let selected = format!("assets/{}", given.deposit_name());
    stored.borrow_mut().insert(selected.clone(), bytes.to_vec());
    let request = importing(0, Some(old.clone()));
    let saved = import(&mut db, ACTOR, &request, &given, |p, c| {
        files(&stored, p, c, bytes)
    })
    .unwrap();
    assert_eq!(saved.versions.len(), 2);
    let repl = import(&mut db, ACTOR, &request, &given, |p, c| {
        files(&stored, p, c, bytes)
    })
    .unwrap();
    assert_eq!(repl.revision, 1);
    given.recovered = false;
    assert_eq!(
        import(&mut db, ACTOR, &request, &given, |p, c| files(
            &stored, p, c, bytes
        ))
        .err()
        .as_deref(),
        Some("IDEMPOTENCY_KEY_REUSED")
    );
    assert_eq!(
        storage::resolve(&db, PROJECT, &old, None)
            .unwrap()
            .1
            .relative,
        selected
    );
    assert_eq!(
        storage::resolve(&db, PROJECT, &old, Some(&old))
            .unwrap()
            .1
            .relative,
        path
    );
    stored
        .borrow_mut()
        .insert(path.clone(), b"altered old copy".to_vec());
    let external = import(&mut db, ACTOR, &importing(1, None), &given, |p, c| {
        files(&stored, p, c, bytes)
    })
    .unwrap();
    assert_eq!(external.selected_version_id, saved.selected_version_id);
    assert_eq!(external.versions.len(), 2);
    assert_eq!(stored.borrow()[&path], b"altered old copy");
}

#[cfg(windows)]
#[test]
fn recovered_project_asset_survives_registered_reopen_and_verified_preservation_roundtrip() {
    use crate::{folder::FolderGuard, project::Project};
    use std::{fs, sync::atomic::AtomicBool};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let profile = temp.path().join("profile");
    let output = temp.path().join("backup");
    let restore = temp.path().join("restore");
    for path in [&root, &profile, &output, &restore] {
        fs::create_dir(path).unwrap()
    }
    let mut project =
        Project::create(&profile, FolderGuard::open(&root).unwrap(), "离线找回测试").unwrap();
    let id = project.id().to_owned();
    let doc = project
        .create_work("合成作品", &ids::new_id().unwrap())
        .unwrap()
        .document_id;
    let bytes = b"self-identifying project deposit, no external source";
    let key = input(bytes).deposit_name();
    fs::create_dir_all(root.join("assets")).unwrap();
    fs::write(root.join("assets").join(&key), bytes).unwrap();
    drop(project);
    let open = || Project::open(&profile, FolderGuard::open(&root).unwrap(), Some(&id)).unwrap();
    let mut project = open();
    let flag = AtomicBool::new(false);
    let destination = FolderGuard::open(&output).unwrap();
    assert!(
        project
            .create_backup(&profile, &destination, &flag)
            .is_err()
    );
    let list = serde_json::to_value(project.asset_recovery_candidates().unwrap()).unwrap();
    assert_eq!(list["candidates"][0]["key"], key);
    let selected = project.select_recoverable_asset(&key).unwrap();
    let request = ImportRequest {
        project_id: id.clone(),
        document_id: doc,
        command_id: ids::new_id().unwrap(),
        expected_revision: 0,
        token: ids::new_id().unwrap(),
        asset_id: None,
    };
    let graph = project.import_asset(&request, &selected).unwrap();
    assert_eq!(graph.revision, 1);
    drop(selected);
    drop(project);
    let project = open();
    assert_eq!(
        project.read_asset_library().unwrap().selected_asset_id,
        None
    );
    assert_eq!(project.read_asset_library().unwrap().versions.len(), 1);
    let saved = project
        .create_backup(&profile, &destination, &flag)
        .unwrap();
    let bundle = FolderGuard::open(&saved.path).unwrap();
    let verified = project.verify_backup(&profile, &bundle).unwrap();
    let restored = project
        .restore_backup(
            &profile,
            &bundle,
            &FolderGuard::open(&restore).unwrap(),
            &verified.manifest_sha256,
            &flag,
        )
        .unwrap();
    assert_eq!(
        fs::read(restored.path.join("assets").join(key)).unwrap(),
        bytes
    );
}

#[cfg(windows)]
#[test]
fn verified_image_handle_remains_pinned_until_its_consumer_finishes() {
    let temp = tempfile::tempdir().unwrap();
    let root_path = temp.path().join("project");
    std::fs::create_dir_all(root_path.join("data")).unwrap();
    let source = temp.path().join("合成海岸.png");
    let bytes = include_bytes!("../../../tests/fixtures/shoreline-1.png");
    std::fs::write(&source, bytes).unwrap();
    let mut db = fixture();
    let root = crate::folder::FolderGuard::open(&root_path).unwrap();
    let r = import_selected(
        &mut db,
        &root,
        ACTOR,
        &importing(0, None),
        &Selected::open(source).unwrap(),
    )
    .unwrap();
    let asset = r.selected_asset_id.unwrap();
    let version = r.selected_version_id.unwrap();
    let (_, physical) = storage::resolve(&db, PROJECT, &asset, Some(&version)).unwrap();
    let path = root_path.join(physical.relative);
    let hold = pin_image(&db, &root, PROJECT, &asset, &version).unwrap();
    assert!(std::fs::OpenOptions::new().write(true).open(&path).is_err());
    drop(hold);
    assert!(std::fs::OpenOptions::new().write(true).open(path).is_ok());
}

#[test]
fn audio_preview_checks_sealed_version_revision_and_recorded_bytes() {
    let (mut db, project) = crate::studio_tests::migrated_memory();
    let actor = ids::new_id().unwrap();
    let work = save::create_work(
        &mut db,
        &project,
        &actor,
        "合成配乐",
        &ids::new_id().unwrap(),
    )
    .unwrap();
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("data")).unwrap();
    let mut picker = fixture::Picker::playback();
    let mut import = |asset_id: Option<String>, expected_revision: i64| {
        let selection = picker.choose().unwrap();
        let request = ImportRequest {
            project_id: project.clone(),
            document_id: work.document_id.clone(),
            expected_revision,
            command_id: ids::new_id().unwrap(),
            token: selection["token"].as_str().unwrap().into(),
            asset_id,
        };
        picker
            .import(&mut db, root.path(), &actor, &request)
            .unwrap()
    };
    let first = import(None, 0);
    let asset = first.selected_asset_id.unwrap();
    let version_id = first.selected_version_id.unwrap();
    let second = import(Some(asset.clone()), 1);
    assert_ne!(
        second.selected_version_id.as_deref(),
        Some(version_id.as_str())
    );
    let request: PlaybackRequest = serde_json::from_value(json!({
        "projectId":project,"assetId":asset,"versionId":version_id,"libraryRevision":2,
    }))
    .unwrap();
    let selected = fixture::playback(&db, root.path(), &project, &request).unwrap();
    let evidence = serde_json::to_value(selected).unwrap();
    assert_eq!(evidence["versionId"], version_id);
    assert_eq!(evidence["durationMs"], 2000);
    let stale: PlaybackRequest = serde_json::from_value(json!({
        "projectId":project,"assetId":asset,"versionId":version_id,"libraryRevision":1,
    }))
    .unwrap();
    assert_eq!(
        fixture::playback(&db, root.path(), &project, &stale)
            .err()
            .as_deref(),
        Some("REVISION_CONFLICT")
    );
    let (_, source) = storage::resolve(&db, &project, &asset, Some(&version_id)).unwrap();
    let file = root.path().join(source.relative);
    let mut changed = std::fs::read(&file).unwrap();
    *changed.last_mut().unwrap() ^= 1;
    std::fs::write(file, changed).unwrap();
    assert_eq!(
        fixture::playback(&db, root.path(), &project, &request)
            .err()
            .as_deref(),
        Some(CHANGED)
    );
}

#[test]
fn typed_story_references_pin_identity_and_survive_a_later_asset_version() {
    let mut db = fixture();
    let [
        template,
        level,
        node,
        event,
        character,
        lore,
        board,
        item,
        other,
    ]: [String; 9] = std::array::from_fn(|_| ids::new_id().unwrap());
    db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?1,?2,'分册',1,1)",params![template,PROJECT]).unwrap();
    db.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,created_at,updated_at) VALUES(?1,?2,0,'场',1,1)",params![level,template]).unwrap();
    db.execute(
        "UPDATE works SET structure_template_id=?1 WHERE id=?2",
        params![template, WORK],
    )
    .unwrap();
    db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,created_at,updated_at) VALUES(?1,?2,?3,?4,'初遇',1,1)",params![node,WORK,template,level]).unwrap();
    db.execute("INSERT INTO story_events(id,project_id,title,event_category,created_at,updated_at) VALUES(?1,?2,'风暴','气象',1,1)",params![event,PROJECT]).unwrap();
    db.execute("INSERT INTO characters(id,project_id,name,character_type,created_at,updated_at) VALUES(?1,?2,'飞鸟','伙伴',1,1),(?3,?4,'飞鸟','伙伴',1,1)",params![character,PROJECT,other,FOREIGN]).unwrap();
    db.execute("INSERT INTO lore_entities(id,project_id,entity_type,name,created_at,updated_at) VALUES(?1,?2,'地点','小镇',1,1)",params![lore,PROJECT]).unwrap();
    db.execute("INSERT INTO visual_boards(id,project_id,title,board_type,settings_json,created_at,updated_at) VALUES(?1,?2,'日落','storyboard','{}',1,1)",params![board,PROJECT]).unwrap();
    db.execute(r#"INSERT INTO board_items(id,project_id,board_id,x,y,width,height,z_index,display_json,created_at,updated_at)
        VALUES(?1,?2,?3,0,0,170,120,0,'{"title":"近景"}',1,1)"#,params![item,PROJECT,board]).unwrap();
    let original = import(
        &mut db,
        ACTOR,
        &importing(0, None),
        &input(b"v1"),
        |_, _| Ok(()),
    )
    .unwrap();
    let asset = original.selected_asset_id.unwrap();
    let version = original.selected_version_id.unwrap();
    let link = |kind: &str, id: &str, rev: i64| {
        json!({"kind":"addReference","reference":{
        "id":ids::new_id().unwrap(),"assetId":asset,"versionId":version,
        "targetType":kind,"targetId":id,"targetRevision":rev,"usageRole":"剧照"}})
    };
    for invalid in [
        link("character", &other, 1),
        link("character", &character, 2),
        link("storyEvent", &character, 1),
        link("bogus", &node, 1),
    ] {
        assert!(mutate(&mut db, ACTOR, &editing(1, invalid), |_| Ok(())).is_err());
    }
    let stale = editing(1, link("character", &character, 1));
    assert_eq!(
        mutate(&mut db, ACTOR, &stale, |_| Err(CHANGED.into()))
            .err()
            .as_deref(),
        Some(CHANGED)
    );
    assert_eq!(read(&db, PROJECT).unwrap().revision, 1);
    let mut revision = 1;
    for (kind, id, title) in [
        ("storyNode", &node, "初遇"),
        ("storyEvent", &event, "风暴"),
        ("character", &character, "飞鸟"),
        ("loreEntity", &lore, "小镇"),
        ("boardItem", &item, "近景"),
    ] {
        let q = TargetQuery {
            project_id: PROJECT.into(),
            document_id: DOCUMENT.into(),
            target_type: kind.into(),
            query: title.into(),
            after_id: None,
        };
        let targets = search_targets(&db, PROJECT, &q).unwrap();
        assert_eq!(targets.items.len(), 1);
        assert_eq!(&targets.items[0].id, id);
        assert!(search_targets(&db, FOREIGN, &q).is_err());
        let request = editing(revision, link(kind, id, 1));
        let saved = mutate(&mut db, ACTOR, &request, |file| {
            assert_eq!(file.sha256, digest(b"v1"));
            Ok(())
        })
        .unwrap();
        revision += 1;
        assert_eq!(saved.revision, revision);
        let row = saved
            .references
            .iter()
            .find(|r| r["targetId"] == *id)
            .unwrap();
        assert_eq!(row["targetType"], kind);
        assert!(row["targetTitle"].as_str().unwrap().contains(title));
        assert_eq!(row["versionId"], version);
        assert_eq!(row["currentRevision"], 1);
        assert_eq!(
            mutate(&mut db, ACTOR, &request, |_| panic!(
                "receipt replay must not repin"
            ))
            .unwrap()
            .revision,
            revision
        );
        assert_eq!(
            mutate(
                &mut db,
                ACTOR,
                &editing(revision, link(kind, id, 1)),
                |_| Ok(())
            )
            .err()
            .as_deref(),
            Some(DUPLICATE)
        );
    }
    db.execute(
        "UPDATE characters SET name='远行者',revision=2 WHERE id=?1",
        [&character],
    )
    .unwrap();
    db.execute(
        "UPDATE story_events SET status='archived' WHERE id=?1",
        [&event],
    )
    .unwrap();
    db.execute(
        "UPDATE story_nodes SET status='archived' WHERE id=?1",
        [&node],
    )
    .unwrap();
    let q = TargetQuery {
        project_id: PROJECT.into(),
        document_id: DOCUMENT.into(),
        target_type: "storyNode".into(),
        query: node.clone(),
        after_id: None,
    };
    assert!(search_targets(&db, PROJECT, &q).unwrap().items.is_empty());
    let mut obsolete = link("storyNode", &node, 1);
    obsolete["reference"]["usageRole"] = json!("场地");
    assert!(mutate(&mut db, ACTOR, &editing(revision, obsolete), |_| Ok(())).is_err());
    let newer = import(
        &mut db,
        ACTOR,
        &importing(revision, Some(asset.clone())),
        &input(b"v2"),
        |_, _| Ok(()),
    )
    .unwrap();
    assert_ne!(newer.selected_version_id.as_ref(), Some(&version));
    assert!(newer.references.iter().all(|r| r["versionId"] == version));
    let changed = newer
        .references
        .iter()
        .find(|r| r["targetId"] == character)
        .unwrap();
    assert_eq!(changed["targetRevision"], 1);
    assert_eq!(changed["currentRevision"], 2);
    assert_eq!(changed["targetTitle"], "远行者");
    let archived = newer
        .references
        .iter()
        .find(|r| r["targetId"] == event)
        .unwrap();
    assert!(archived["targetTitle"].is_null());
    let hidden_node = newer
        .references
        .iter()
        .find(|r| r["targetId"] == node)
        .unwrap();
    assert!(hidden_node["targetTitle"].is_null());
    assert!(hidden_node["currentRevision"].is_null());
    let removed = mutate(
        &mut db,
        ACTOR,
        &editing(
            newer.revision,
            json!({"kind":"removeReference","id":archived["id"]}),
        ),
        |_| Ok(()),
    )
    .unwrap();
    assert_eq!(removed.references.len(), 4);
    assert_eq!(removed.versions.len(), 2);
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM asset_story_event_links WHERE deleted_at IS NOT NULL",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
}

#[test]
fn target_search_pages_by_stable_identity_and_never_interpolates_user_input() {
    let db = fixture();
    for _ in 0..42 {
        db.execute("INSERT INTO characters(id,project_id,name,character_type,created_at,updated_at) VALUES(?1,?2,'同名','配角',1,1)",params![ids::new_id().unwrap(),PROJECT]).unwrap();
    }
    let mut request = TargetQuery {
        project_id: PROJECT.into(),
        document_id: DOCUMENT.into(),
        target_type: "character".into(),
        query: "同名".into(),
        after_id: None,
    };
    let first = search_targets(&db, PROJECT, &request).unwrap();
    assert_eq!(first.items.len(), 40);
    request.after_id = first.next_after_id;
    let last = search_targets(&db, PROJECT, &request).unwrap();
    assert_eq!(last.items.len(), 2);
    assert!(last.next_after_id.is_none());
    assert!(last.items[0].id > first.items[39].id);
    request.after_id = None;
    request.query = first.items[0].id.clone();
    assert_eq!(
        search_targets(&db, PROJECT, &request).unwrap().items.len(),
        1
    );
    request.query = "%'; SELECT 1 --".into();
    assert!(
        search_targets(&db, PROJECT, &request)
            .unwrap()
            .items
            .is_empty()
    );
    request.target_type = "character; SELECT 1".into();
    assert!(search_targets(&db, PROJECT, &request).is_err());
}
