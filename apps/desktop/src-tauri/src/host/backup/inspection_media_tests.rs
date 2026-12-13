use super::*;
use crate::{asset_library, project::Project, recovery_read::media};
use std::io::Write;

fn write_new(path: &Path, bytes: &[u8]) {
    let mut file = fs::File::create_new(path).unwrap();
    file.write_all(bytes).unwrap();
    file.sync_all().unwrap();
}

fn id() -> String {
    ids::new_id().unwrap()
}

#[test]
fn registered_inspection_reads_pinned_pixels_and_denies_replaced_files_and_contexts() {
    let scratch = tempfile::tempdir().unwrap();
    let profile = scratch.path().join("profile");
    let root = scratch.path().join("origin");
    let destination = scratch.path().join("backups");
    for path in [&profile, &root, &destination] {
        fs::create_dir(path).unwrap();
    }
    let mut project =
        Project::create(&profile, FolderGuard::open(&root).unwrap(), "纯色保全").unwrap();
    let project_id = project.id().to_owned();
    let work = project.create_work("合成作品", &id()).unwrap();
    let (red, blue) = (media::color_png([255, 0, 0]), media::color_png([0, 0, 255]));
    let mut import = |location: &str, bytes: &[u8], previous: Option<&str>, expected: &Value| {
        let folder = scratch.path().join(location);
        fs::create_dir(&folder).unwrap();
        let file = folder.join("合成.png");
        write_new(&file, bytes);
        let request = serde_json::from_value(json!({
            "projectId":project_id,"documentId":work.document_id,"expectedRevision":expected,
            "commandId":id(),"token":id(),"assetId":previous
        }))
        .unwrap();
        json!(
            project
                .import_asset(&request, &asset_library::Selected::open(file).unwrap())
                .unwrap()
        )
    };
    let first = import("red", &red, None, &json!(0));
    let asset = first["selectedAssetId"].as_str().unwrap();
    let second = import("blue", &blue, Some(asset), &first["revision"]);
    let flag = AtomicBool::new(false);
    let report: Report = project
        .create_backup(&profile, &FolderGuard::open(&destination).unwrap(), &flag)
        .unwrap()
        .into();
    drop(project);
    let backup = FolderGuard::open(&report.path).unwrap();
    let mut catalog = storage::load(&profile, &project_id).unwrap();
    catalog
        .put(report.clone(), Directory::capture(&backup).unwrap())
        .unwrap();
    let legacy_id = id();
    let legacy = Report {
        id: legacy_id.clone(),
        manifest_sha256: None,
        ..report.clone()
    };
    catalog
        .put(legacy, Directory::capture(&backup).unwrap())
        .unwrap();
    storage::save(&FolderGuard::open(&profile).unwrap(), &mut catalog).unwrap();

    let original_db = root.join("data/project.sqlite3");
    fs::write(&original_db, b"synthetic faulted original").unwrap();
    let binding_file = profile.join(format!("{project_id}.dev-project.json"));
    let registration = fs::read(&binding_file).unwrap();
    let source = Source {
        project_id: project_id.clone(),
        backup_id: report.id.clone(),
        copy_token: None,
        context_hash: context(&profile, &project_id, &report.id).unwrap().hash,
    };
    let old = Source {
        backup_id: legacy_id.clone(),
        context_hash: context(&profile, &project_id, &legacy_id).unwrap().hash,
        ..source.clone()
    };
    let desktop = Desktop::new(&profile).unwrap();
    let store = desktop.0.lock().unwrap();
    let runtime = BackupState::default();
    assert!(store.active.is_none());
    assert_eq!(
        with_copy(&store, &runtime, &old, &flag, |_, _| Ok(()))
            .err()
            .as_deref(),
        Some(STALE)
    );
    let selected = |graph: &Value, bytes: &[u8]| media::Selection {
        target: media::Target::Version {
            asset_id: asset.into(),
            version_id: graph["selectedVersionId"].as_str().unwrap().into(),
        },
        expected_sha256: format!("{:x}", Sha256::digest(bytes)),
    };
    let (a, b) = (selected(&first, &red), selected(&second, &blue));
    let error = with_copy(&store, &runtime, &source, &flag, |reader, _| {
        reader.media_file(&media::Selection {
            target: a.target.clone(),
            expected_sha256: b.expected_sha256.clone(),
        })
    });
    assert_eq!(error.err().as_deref(), Some(STALE));
    let (relative, old_pixels) = with_copy(&store, &runtime, &source, &flag, |reader, checked| {
        assert_eq!(reader.media(None)?.items.len(), 2);
        let record = reader.media_file(&a)?;
        let relative = record.relative.clone();
        let path = report.path.join("project").join(&relative);
        assert!(fs::OpenOptions::new().write(true).open(path).is_err());
        Ok((relative, checked.media_image(record, &flag)?.bytes_base64))
    })
    .unwrap();
    let new_pixels = with_copy(&store, &runtime, &source, &flag, |reader, checked| {
        Ok(checked
            .media_image(reader.media_file(&b)?, &flag)?
            .bytes_base64)
    })
    .unwrap();
    assert_eq!(
        old_pixels,
        asset_library::static_raster_payload("image/png", &red)
            .unwrap()
            .2
    );
    assert_eq!(
        new_pixels,
        asset_library::static_raster_payload("image/png", &blue)
            .unwrap()
            .2
    );
    assert_ne!(old_pixels, new_pixels);

    let path = report.path.join("project").join(relative);
    let retained = scratch.path().join("retained-red.png");
    fs::rename(&path, &retained).unwrap();
    let read = |source: &Source| {
        with_copy(&store, &runtime, source, &flag, |reader, checked| {
            checked.media_image(reader.media_file(&a)?, &flag)
        })
    };
    assert_eq!(
        read(&source).err().as_deref(),
        Some("RECOVERY_MEDIA_MISSING")
    );
    write_new(&path, &blue); // the original storage basename must not authorize the newer version
    assert_eq!(
        read(&source).err().as_deref(),
        Some("RECOVERY_MEDIA_MISMATCH")
    );
    fs::rename(&path, scratch.path().join("retained-blue-conflict.png")).unwrap();
    fs::rename(retained, path).unwrap();
    assert!(read(&source).is_ok());

    let key = id();
    runtime.inner.lock().unwrap().tokens.insert(
        key.clone(),
        Token {
            project: project_id.clone(),
            purpose: Purpose::Inspect,
            folder: Arc::new(FolderGuard::open(&report.path).unwrap()),
            created: Instant::now(),
        },
    );
    let picked = Source {
        copy_token: Some(key.clone()),
        ..source.clone()
    };
    assert!(read(&picked).is_ok());
    let released = with_copy(&store, &runtime, &picked, &flag, |reader, checked| {
        let image = checked.media_image(reader.media_file(&a)?, &flag)?;
        runtime.inner.lock().unwrap().tokens.remove(&key).unwrap();
        Ok(image)
    });
    assert_eq!(released.err().as_deref(), Some(STALE));
    assert_eq!(read(&picked).err().as_deref(), Some(STALE));

    fs::rename(
        &binding_file,
        scratch.path().join("retained-registration.json"),
    )
    .unwrap();
    write_new(&binding_file, &registration);
    assert_ne!(
        context(&profile, &project_id, &report.id).unwrap().hash,
        source.context_hash
    );
    assert_eq!(read(&source).err().as_deref(), Some(STALE));
    assert_eq!(fs::read(&binding_file).unwrap(), registration);
    assert_eq!(
        fs::read(original_db).unwrap(),
        b"synthetic faulted original"
    );
    assert!(store.active.is_none());
}
