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
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;
        CREATE TEMP TABLE vss_migration_context(singleton INTEGER PRIMARY KEY,environment_id TEXT);
        INSERT INTO vss_migration_context VALUES(1,'development');",
    )
    .unwrap();
    for migration in [
        include_str!(
            "../../../../../crates/migration-runner/database/schema_vss_p0_baseline_retrieved_20261115.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/002_d10_history.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/003_command_receipts.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/004_document_work_scope.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/005_d09_assets.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/006_work_metadata.sql"
        ),
    ] {
        db.execute_batch(migration).unwrap();
    }
    seed(&db);
    db.execute_batch(include_str!(
        "../../../../../crates/migration-runner/database/migrations/016_asset_library.sql"
    ))
    .unwrap();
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
