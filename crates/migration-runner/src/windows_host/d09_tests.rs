use std::os::windows::fs::OpenOptionsExt;

use super::restore_tests::{active_binding, cross_volume_target};
use super::*;
use crate::{MigrationRunner, lineage};

const ONE: &str = "3ab823cc-17cc-4384-aac6-965a4d36c0a1";
const TWO: &str = "3ab823cc-17cc-4384-aac6-965a4d36c0a2";
const FIRST: &[u8] = b"first capture asset";
const SECOND: &[u8] = b"other capture asset";
const DELETED: &[u8] = b"preserved soft-deleted asset";

fn candidate(fixture: &Fixture) -> WindowsProjectHost {
    let mut host = fixture.initialize();
    host.release = Release::d09_candidate();
    host
}

fn insert_asset(
    tx: &rusqlite::Transaction<'_>,
    project: &str,
    id: &str,
    path: &str,
    bytes: &[u8],
    deleted_at: Option<i64>,
) -> Result<()> {
    tx.execute(
        "INSERT INTO assets(id,project_id,asset_type,file_name,relative_path,mime_type,
         file_size,hash,availability_status,metadata_json,created_at,updated_at,deleted_at,revision)
         VALUES (?1,?2,'reference',?3,?4,'text/plain',?5,?6,'available','{\"note\":\"fixture\"}',10,11,?7,2)",
        rusqlite::params![id, project, path.rsplit('/').next().unwrap(), path, bytes.len() as i64, lineage::sha256(bytes), deleted_at],
    ).code(SQL)?;
    Ok(())
}

fn setup_assets(fixture: &Fixture) -> (WindowsProjectHost, ActivationReceipt, PathBuf) {
    let host = candidate(fixture);
    let p = host
        .new_project(&new_operation_id().unwrap(), "source", "D09 preview")
        .unwrap();
    let root = fixture.packages().join("source");
    fs::create_dir(root.join("assets").join("分镜")).unwrap();
    fs::write(root.join("assets").join("分镜").join("影像.txt"), FIRST).unwrap();
    fs::write(root.join("assets").join("retired.txt"), DELETED).unwrap();
    host.test_d09_batch(&p.registration_id, 1, |tx| {
        insert_asset(tx, &p.project_id, ONE, "assets/分镜/影像.txt", FIRST, None)?;
        insert_asset(
            tx,
            &p.project_id,
            TWO,
            "assets/retired.txt",
            DELETED,
            Some(12),
        )
    })
    .unwrap();
    (host, p, root)
}

fn capture(host: &WindowsProjectHost, project: &ActivationReceipt) -> CaptureReceipt {
    host.capture_project(&new_operation_id().unwrap(), &project.registration_id, 1)
        .unwrap()
}

fn asset_path(root: &Path) -> PathBuf {
    root.join("assets").join("分镜").join("影像.txt")
}

#[test]
fn d09_schema5_captures_two_assets_and_restores_with_fault_source_sealed() {
    let fixture = Fixture::new(Environment::Staging);
    let (host, project, source) = setup_assets(&fixture);
    let archived = capture(&host, &project);
    assert_d09_restore(&host, &project, &source, &archived, &fixture.packages());
}

#[test]
#[ignore = "requires Windows Temp and the crate's Cargo target on distinct NTFS volumes"]
fn d09_cross_volume_restore_preserves_assets_and_confirms_activation() {
    for environment in [Environment::Development, Environment::Staging] {
        let fixture = Fixture::new(environment);
        let (host, project, source) = setup_assets(&fixture);
        let archived = capture(&host, &project);
        let target = cross_volume_target(&fixture, &host, &archived)
            .expect("D09 cross-volume RESTORE requires two distinct NTFS volumes");
        let archive = fixture
            .projects()
            .join(format!("capture-{}", archived.capture_id))
            .canonicalize()
            .unwrap();
        let archive_before = snapshot_fixture(&archive);
        for path in [asset_path(&archive), archive.join("assets/retired.txt")] {
            let asset = Pin::offline_file(&path, &host.owner).unwrap();
            assert_eq!(asset.id.volume_serial, target.capture_serial);
        }

        assert_d09_restore(&host, &project, &source, &archived, target.directory.path());

        assert_eq!(snapshot_fixture(&archive), archive_before);
    }
}

fn assert_d09_restore(
    host: &WindowsProjectHost,
    project: &ActivationReceipt,
    source: &Path,
    archived: &CaptureReceipt,
    destination_parent: &Path,
) {
    let destination_volume = {
        let (_, pins) = native_files::pin_known_parent(destination_parent, &host.owner).unwrap();
        pins.last().unwrap().id.volume_serial
    };
    let db = source.join(DATABASE);
    let checkpoint = crate::connect(&db, true).unwrap();
    assert_eq!(
        checkpoint
            .pragma_query_value::<i64, _>(None, "user_version", |r| r.get(0))
            .unwrap(),
        5
    );
    assert_eq!(
        checkpoint
            .query_row(
                "SELECT app_version FROM schema_migrations WHERE version=5",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
        lineage::D09_LABEL,
    );
    checkpoint.close().unwrap();
    let old = active_binding(host, &project.registration_id);
    let ctx = host.project_context(&old.descriptor, &old.root_path);
    let original_db = fs::read(&db).unwrap();
    assert_eq!(
        MigrationRunner::default().migrate(&ctx).unwrap_err().code,
        ErrorCode::DatabaseSchemaNewerThanApp
    );
    assert_eq!(fs::read(&db).unwrap(), original_db);
    let mut files = vec![db.clone()];
    fs::write(&db, b"synthetic damaged header").unwrap();
    for extension in ["-journal", "-wal", "-shm"] {
        let sidecar = db.with_file_name(format!("project.sqlite3{extension}"));
        fs::write(&sidecar, extension.as_bytes()).unwrap();
        files.push(sidecar);
    }
    fs::remove_file(source.join(PROJECT_LOCK)).unwrap();
    let fault = snapshot_fixture(source);
    let exclusive = files
        .iter()
        .map(|file| {
            OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(0)
                .open(file)
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert!(files.iter().all(|path| fs::File::open(path).is_err()));

    let operation = new_operation_id().unwrap();
    let receipt = host
        .restore_offline(
            &operation,
            &project.registration_id,
            &archived.capture_id,
            1,
            destination_parent,
            "offline",
        )
        .unwrap();
    assert_eq!(active_binding(host, &project.registration_id), old);
    assert!(
        host.recover_restore_activation(&receipt.activation_operation_id)
            .unwrap()
            .is_none()
    );
    let restored = &receipt.final_root;
    assert_eq!(
        *restored,
        destination_parent.join("offline").canonicalize().unwrap()
    );
    let restored_db = restored.join(DATABASE);
    let published_ids = [
        Pin::dir(restored, &host.owner).unwrap().id,
        Pin::file(&restored_db, &host.owner).unwrap().id,
        Pin::file(&restored.join(PROJECT_LOCK), &host.owner)
            .unwrap()
            .id,
    ];
    assert!(
        published_ids
            .iter()
            .all(|id| id.volume_serial == destination_volume),
        "the restored package, database and lock must all be on the destination volume"
    );
    let target_asset = asset_path(restored);
    for (path, bytes) in [
        (target_asset.clone(), FIRST),
        (restored.join("assets/retired.txt"), DELETED),
    ] {
        let id = Pin::file(&path, &host.owner).unwrap().id;
        assert_eq!(id.volume_serial, destination_volume);
        assert_eq!(fs::read(path).unwrap(), bytes);
    }

    let held = destination_parent.join("retained-asset");
    fs::rename(&target_asset, &held).unwrap();
    assert!(host.activate_restored_project(&receipt, 1).is_err());
    fs::copy(&held, &target_asset).unwrap();
    assert!(host.activate_restored_project(&receipt, 1).is_err());
    fs::write(&target_asset, SECOND).unwrap();
    assert!(host.activate_restored_project(&receipt, 1).is_err());
    fs::remove_file(&target_asset).unwrap();
    fs::rename(held, target_asset).unwrap();
    assert_eq!(active_binding(host, &project.registration_id), old);
    assert!(
        host.activate_restored_project(&receipt, receipt.target_generation)
            .is_err()
    );
    assert_eq!(active_binding(host, &project.registration_id), old);
    let active = host.activate_restored_project(&receipt, 1).unwrap();
    assert_eq!(active.generation, 2);
    let confirmed = active_binding(host, &project.registration_id);
    assert_eq!(&confirmed.root_path, restored);
    assert_eq!(confirmed.descriptor.generation, active.generation);
    assert_eq!(
        [confirmed.root, confirmed.database, confirmed.lock],
        published_ids
    );
    assert_eq!(
        host.recover_restore_activation(&active.operation_id)
            .unwrap(),
        Some(active.clone())
    );
    assert!(host.read_project(&project.registration_id, 1).is_err());
    assert_eq!(
        host.read_project(&project.registration_id, 2).unwrap().name,
        "D09 preview"
    );
    let target = crate::connect(&restored_db, true).unwrap();
    assert_eq!(
        target
            .query_row("SELECT count(*) FROM assets", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_eq!(
        target
            .query_row("SELECT deleted_at FROM assets WHERE id=?1", [TWO], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        12
    );
    drop(exclusive);
    assert_eq!(snapshot_fixture(source), fault);
    assert!(!source.join(PROJECT_LOCK).exists());
    eprintln!(
        "D09 {} published the package, DB, lock and two assets on NTFS {destination_volume:#018x}. \
         The fault package and its three sidecars were byte-identical, and confirmation changed \
         the sole active binding from generation {} to {}.",
        host.application.environment.id(),
        old.descriptor.generation,
        active.generation
    );
}

#[test]
fn d09_source_scope_and_status_preserve_original_files() {
    let fixture = Fixture::new(Environment::Development);
    let (host, project, source) = setup_assets(&fixture);
    assert!(
        host.move_project(
            &new_operation_id().unwrap(),
            &project.registration_id,
            1,
            &fixture.packages(),
            "move-v5"
        )
        .is_err()
    );
    let foreign = host
        .test_d09_batch(&project.registration_id, 1, |tx| {
            insert_asset(
                tx,
                "foreign-key",
                "3ab823cc-17cc-4384-aac6-965a4d36c0a3",
                "assets/wrong",
                FIRST,
                None,
            )
        })
        .unwrap_err();
    assert!(foreign.detail.contains("FOREIGN KEY"), "{foreign}");
    let delete = host
        .test_d09_batch(&project.registration_id, 1, |tx| {
            tx.execute("DELETE FROM projects WHERE id=?1", [&project.project_id])
                .code(SQL)?;
            Ok(())
        })
        .unwrap_err();
    assert_eq!(delete.code, ErrorCode::MigrationSqlFailed);
    let db = crate::connect(&source.join(DATABASE), true).unwrap();
    assert_eq!(
        db.query_row(
            "SELECT on_delete FROM pragma_foreign_key_list('assets') WHERE [table]='projects'",
            [],
            |r| r.get::<_, String>(0),
        )
        .unwrap(),
        "RESTRICT"
    );
    db.close().unwrap();
    let operation = new_operation_id().unwrap();
    let check = || host.capture_project(&operation, &project.registration_id, 1);
    let path = asset_path(&source);
    let held = fixture.scope.path().join("original");
    fs::rename(&path, &held).unwrap();
    assert!(check().unwrap_err().detail.contains("missing"));
    fs::rename(held, &path).unwrap();
    let original_id = Pin::file(&path.canonicalize().unwrap(), &host.owner)
        .unwrap()
        .id;
    assert_eq!(FIRST.len(), SECOND.len());
    fs::write(&path, SECOND).unwrap();
    assert_eq!(
        Pin::file(&path.canonicalize().unwrap(), &host.owner)
            .unwrap()
            .id,
        original_id
    );
    assert!(check().unwrap_err().detail.contains("hash_mismatch"));
    assert_eq!(fs::read(&path).unwrap(), SECOND);
    fs::write(&path, FIRST).unwrap();
    let writer = OpenOptions::new().write(true).open(&path).unwrap();
    assert!(check().is_err());
    drop(writer);
    let linked = fixture.scope.path().join("linked-asset");
    fs::hard_link(&path, &linked).unwrap();
    assert!(check().is_err());
    fs::remove_file(linked).unwrap();
    for unsafe_path in [
        "assets/NUL.txt",
        "assets/COM¹.png",
        "assets/../escape",
        "assets/name:stream",
        "assets/trailing. ",
    ] {
        host.test_d09_batch(&project.registration_id, 1, |tx| {
            tx.execute(
                "UPDATE assets SET relative_path=?1 WHERE id=?2",
                [unsafe_path, ONE],
            )
            .code(SQL)?;
            Ok(())
        })
        .unwrap();
        assert!(
            check()
                .unwrap_err()
                .detail
                .contains("unsafe D09 relative path"),
            "{unsafe_path}"
        );
    }
    host.test_d09_batch(&project.registration_id, 1, |tx| {
        tx.execute("UPDATE assets SET relative_path='assets/分镜/影像.txt', availability_status='unverified' WHERE id=?1", [ONE]).code(SQL)?;
        Ok(())
    }).unwrap();
    assert!(check().unwrap_err().detail.contains("unverified"));
    assert!(
        !fixture
            .projects()
            .join(format!("capture-{operation}"))
            .exists()
    );
    assert_eq!(fs::read(path).unwrap(), FIRST);
}

#[test]
fn d09_archive_rejects_mixed_captures_and_asset_file_replacement() {
    let fixture = Fixture::new(Environment::Development);
    let (host, project, source) = setup_assets(&fixture);
    let first = capture(&host, &project);
    fs::write(asset_path(&source), SECOND).unwrap();
    host.test_d09_batch(&project.registration_id, 1, |tx| {
        tx.execute(
            "UPDATE assets SET hash=?1,file_size=?2,revision=revision+1 WHERE id=?3",
            rusqlite::params![lineage::sha256(SECOND), SECOND.len() as i64, ONE],
        )
        .code(SQL)?;
        Ok(())
    })
    .unwrap();
    let second = capture(&host, &project);
    let a = fixture
        .projects()
        .join(format!("capture-{}", first.capture_id));
    let b = fixture
        .projects()
        .join(format!("capture-{}", second.capture_id));
    let operation = new_operation_id().unwrap();
    let restore = || {
        host.restore_offline(
            &operation,
            &project.registration_id,
            &first.capture_id,
            1,
            &fixture.packages(),
            "eligible",
        )
    };
    for (initial, mixed) in [
        (a.join("database.sqlite"), b.join("database.sqlite")),
        (a.join("assets.json"), b.join("assets.json")),
        (asset_path(&a), asset_path(&b)),
    ] {
        let bytes = fs::read(&initial).unwrap();
        let foreign = fs::read(mixed).unwrap();
        assert_ne!(bytes, foreign);
        fs::write(&initial, foreign).unwrap();
        assert!(restore().is_err());
        assert!(!fixture.packages().join("eligible").exists());
        fs::write(initial, bytes).unwrap();
    }
    let initial = asset_path(&a);
    let held = fixture.scope.path().join("retained-archive-asset");
    fs::rename(&initial, &held).unwrap();
    assert!(restore().is_err());
    fs::copy(&held, &initial).unwrap();
    assert_eq!(fs::read(&initial).unwrap(), FIRST);
    assert!(restore().is_err());
    fs::remove_file(&initial).unwrap();
    fs::rename(held, initial).unwrap();
    let offline = restore().unwrap();
    assert_eq!(fs::read(asset_path(&offline.final_root)).unwrap(), FIRST);
    assert_eq!(fs::read(asset_path(&source)).unwrap(), SECOND);
}

#[test]
fn d09_preview_rejects_production_and_preserves_v4_archive_format() {
    let fixture = Fixture::new(Environment::Production);
    let mut host = candidate(&fixture);
    assert!(
        host.new_project(&new_operation_id().unwrap(), "preview", "Denied")
            .is_err()
    );
    assert!(!fixture.packages().join("preview").exists());
    host.release = Release::embedded();
    let v4 = host
        .new_project(&new_operation_id().unwrap(), "stable", "Stable")
        .unwrap();
    let old = capture(&host, &v4);
    assert!(host.recover_capture(&old.capture_id, false).is_ok());
    let root = fixture
        .projects()
        .join(format!("capture-{}", old.capture_id));
    assert_eq!(
        fs::read(root.join("assets.json")).unwrap(),
        br#"{"kind":"managed-assets","files":[]}"#
    );
    assert!(!root.join("assets").exists());
}

#[test]
fn d09_candidate_can_restore_an_existing_v4_capture_without_migrating_it() {
    let fixture = Fixture::new(Environment::Development);
    let mut host = fixture.initialize();
    let v4 = host
        .new_project(&new_operation_id().unwrap(), "stable", "Stable proof")
        .unwrap();
    let archived = capture(&host, &v4);
    host.release = Release::d09_candidate();
    assert_eq!(
        host.recover_capture(&archived.capture_id, false).unwrap(),
        archived
    );
    let offline = host
        .restore_offline(
            &new_operation_id().unwrap(),
            &v4.registration_id,
            &archived.capture_id,
            1,
            &fixture.packages(),
            "restored-v4",
        )
        .unwrap();
    let active = host.activate_restored_project(&offline, 1).unwrap();
    let bytes = crate::connect(
        &offline.final_root.join("data").join("project.sqlite3"),
        true,
    )
    .unwrap();
    assert_eq!(
        bytes
            .pragma_query_value::<i64, _>(None, "user_version", |r| r.get(0))
            .unwrap(),
        4
    );
    assert_eq!(
        host.read_project(&active.registration_id, active.generation)
            .unwrap()
            .name,
        "Stable proof"
    );
}

#[test]
fn d09_oversized_capture_evidence_is_never_published() {
    let fixture = Fixture::new(Environment::Development);
    let (host, project, source) = setup_assets(&fixture);
    let oversized = serde_json::json!({"fixture": "x".repeat(4_194_304)}).to_string();
    host.test_d09_batch(&project.registration_id, 1, |tx| {
        tx.execute(
            "UPDATE assets SET metadata_json=?1 WHERE id=?2",
            [&oversized, ONE],
        )
        .code(SQL)?;
        Ok(())
    })
    .unwrap();
    let before = snapshot_fixture(&source);
    let id = new_operation_id().unwrap();
    let error = host
        .capture_project(&id, &project.registration_id, 1)
        .unwrap_err();
    assert!(
        error.detail.contains("exceeds its verified readback limit"),
        "{error}"
    );
    assert!(!fixture.projects().join(format!("capture-{id}")).exists());
    assert_eq!(snapshot_fixture(&source), before);
}
