use std::os::windows::fs::OpenOptionsExt;

use super::*;

pub(super) fn run_child(host: &WindowsProjectHost, root: &Path, operation: &str) {
    let capture = env::var("VSS_D3_RESTORE_CAPTURE").unwrap();
    let registration = env::var("VSS_D3_RESTORE_REGISTRATION").unwrap();
    let mode = env::var("VSS_D3_CHILD_ACTION").unwrap();
    let parent = root
        .join("VisualStoryStudio")
        .join(host.application.app_id())
        .join("projects")
        .join("packages");
    if mode.starts_with("capture-") {
        host.capture_project(&capture, &registration, 1).unwrap();
    } else if mode == "restore-pointer"
        || mode == "restore-readback"
        || mode == "restore-activation-intent"
    {
        let OfflineRecovery::Ready(receipt) =
            host.recover_offline_restore(operation, false).unwrap()
        else {
            panic!("child requires a confirmed offline result");
        };
        host.activate_restored_project(&receipt, 1).unwrap();
    } else {
        host.restore_offline(operation, &registration, &capture, 1, &parent, "candidate")
            .unwrap();
    }
    panic!("child should exit at {mode}");
}

fn setup_project(fixture: &Fixture) -> (WindowsProjectHost, ActivationReceipt) {
    let host = fixture.initialize();
    let receipt = host
        .new_project(&new_operation_id().unwrap(), "source", "Captured title")
        .unwrap();
    (host, receipt)
}

fn record_capture(host: &WindowsProjectHost, receipt: &ActivationReceipt) -> CaptureReceipt {
    let id = new_operation_id().unwrap();
    host.capture_project(&id, &receipt.registration_id, receipt.generation)
        .unwrap()
}

#[test]
fn historical_capture_restores_and_activates_without_touching_locked_fault_files() {
    let fixture = Fixture::new(Environment::Production);
    let (host, created) = setup_project(&fixture);
    let captured = record_capture(&host, &created);
    assert_eq!(captured.captured_generation, 1);
    assert_eq!(
        host.recover_capture(&captured.capture_id, false).unwrap(),
        captured
    );
    let moved = host
        .move_project(
            &new_operation_id().unwrap(),
            &created.registration_id,
            1,
            &fixture.packages(),
            "later",
        )
        .unwrap();
    assert_eq!(moved.generation, 2);
    host.test_write_display_name(&moved.registration_id, 2, "Written after capture")
        .unwrap();
    let broken = fixture.packages().join("later");
    let main = broken.join(DATABASE);
    let before = fs::read(&main).unwrap();
    assert_ne!(
        before,
        fs::read(
            fixture
                .projects()
                .join(format!("capture-{}", captured.capture_id))
                .join("database.sqlite")
        )
        .unwrap(),
    );
    fs::write(&main, b"synthetic damaged SQLite header").unwrap();
    for suffix in ["-journal", "-wal", "-shm"] {
        fs::write(
            main.with_file_name(format!("project.sqlite3{suffix}")),
            suffix.as_bytes(),
        )
        .unwrap();
    }
    fs::remove_file(broken.join(PROJECT_LOCK)).unwrap();
    let paths = [
        main.clone(),
        main.with_file_name("project.sqlite3-journal"),
        main.with_file_name("project.sqlite3-wal"),
        main.with_file_name("project.sqlite3-shm"),
    ];
    let snapshots = paths
        .iter()
        .map(|path| fs::read(path).unwrap())
        .collect::<Vec<_>>();
    let locked = paths
        .iter()
        .map(|path| {
            OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(0)
                .open(path)
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert!(fs::File::open(&main).is_err());

    let operation = new_operation_id().unwrap();
    assert!(
        host.restore_offline(
            &operation,
            &created.registration_id,
            &captured.capture_id,
            1,
            &fixture.packages(),
            "stale",
        )
        .is_err()
    );
    let fault_destination = host
        .restore_offline(
            &operation,
            &created.registration_id,
            &captured.capture_id,
            2,
            &broken.join("data").join("project.sqlite3"),
            "forbidden",
        )
        .unwrap_err();
    assert!(
        fault_destination.detail.contains("protected old package"),
        "{fault_destination}"
    );
    let offline = host
        .restore_offline(
            &operation,
            &created.registration_id,
            &captured.capture_id,
            2,
            &fixture.packages(),
            "isolated",
        )
        .unwrap();
    assert_eq!(offline.captured_generation, 1);
    assert_eq!(offline.expected_active_generation, 2);
    assert_eq!(offline.target_generation, 3);
    assert_eq!(
        host.recover_restore_activation(&offline.activation_operation_id)
            .unwrap(),
        None
    );
    {
        let registry = Registry::open(&host).unwrap();
        assert_eq!(
            registry
                .binding(&created.registration_id)
                .unwrap()
                .descriptor
                .generation,
            2
        );
    }
    assert!(host.read_project(&created.registration_id, 3).is_err());
    assert!(host.activate_restored_project(&offline, 1).is_err());
    let actual = host.activate_restored_project(&offline, 2).unwrap();
    assert_eq!(actual.generation, 3);
    assert_eq!(
        host.read_project(&created.registration_id, 3).unwrap().name,
        "Captured title"
    );
    assert!(
        host.validate_write_batch(&created.registration_id, 2)
            .is_err()
    );
    host.test_write_display_name(&created.registration_id, 3, "Changed recovered data")
        .unwrap();
    assert_eq!(
        host.recover_restore_activation(&offline.activation_operation_id)
            .unwrap(),
        Some(actual.clone())
    );
    assert_eq!(
        host.recover_offline_restore(&operation, false).unwrap(),
        OfflineRecovery::Ready(Box::new(offline.clone()))
    );
    let following_move = host
        .move_project(
            &new_operation_id().unwrap(),
            &created.registration_id,
            3,
            &fixture.packages(),
            "again",
        )
        .unwrap();
    assert_eq!(following_move.generation, 4);
    assert_eq!(
        host.recover_restore_activation(&offline.activation_operation_id)
            .unwrap(),
        Some(actual.clone())
    );
    assert_eq!(host.activate_restored_project(&offline, 2).unwrap(), actual);
    assert_eq!(
        host.recover_move(&moved.operation_id, false).unwrap(),
        MoveRecovery::Committed(moved)
    );
    assert_eq!(
        host.recover_new(&created.operation_id, false).unwrap(),
        NewRecovery::Committed(created.clone())
    );
    assert_eq!(
        host.read_project(&created.registration_id, 4).unwrap().name,
        "Changed recovered data"
    );
    assert!(!broken.join(PROJECT_LOCK).exists());
    drop(locked);
    assert_eq!(
        paths
            .iter()
            .map(|path| fs::read(path).unwrap())
            .collect::<Vec<_>>(),
        snapshots
    );
    {
        let registry = Registry::open(&host).unwrap();
        let count: i64 = registry
            .db
            .query_row("SELECT count(*) FROM active_binding", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }
}

#[test]
fn capture_and_offline_reject_ambiguous_assets_and_mixed_proofs() {
    let fixture = Fixture::new(Environment::Development);
    let (host, project) = setup_project(&fixture);
    let source = fixture.packages().join("source");
    let capture = new_operation_id().unwrap();
    let asset = source.join("assets").join("unknown.bin");
    fs::write(&asset, b"cannot account for this asset").unwrap();
    assert!(
        host.capture_project(&capture, &project.registration_id, 1)
            .is_err()
    );
    assert_eq!(fs::read(&asset).unwrap(), b"cannot account for this asset");
    fs::remove_file(asset).unwrap();
    let db = crate::connect(&source.join(DATABASE), false).unwrap();
    db.execute(
        "INSERT INTO structure_templates(id,project_id,name,settings_json,created_at,updated_at)
         VALUES('opaque',?1,'Opaque','{\"ref\":\"unresolved\"}',1,1)",
        [&project.project_id],
    )
    .unwrap();
    db.close().unwrap();
    assert!(
        host.capture_project(&capture, &project.registration_id, 1)
            .is_err()
    );
    let db = crate::connect(&source.join(DATABASE), false).unwrap();
    db.execute("UPDATE structure_templates SET settings_json='{}'", [])
        .unwrap();
    db.close().unwrap();
    let original = record_capture(&host, &project);
    host.test_write_display_name(&project.registration_id, 1, "Changed")
        .unwrap();
    let second = record_capture(&host, &project);
    let archive = |id: &str| fixture.projects().join(format!("capture-{id}"));
    let protected = archive(&original.capture_id).join("database.sqlite");
    let protected_bytes = fs::read(&protected).unwrap();
    fs::copy(
        archive(&second.capture_id).join("database.sqlite"),
        &protected,
    )
    .unwrap();
    let operation = new_operation_id().unwrap();
    let restore = || {
        host.restore_offline(
            &operation,
            &project.registration_id,
            &original.capture_id,
            1,
            &fixture.packages(),
            "candidate",
        )
    };
    assert!(restore().is_err());
    assert!(!fixture.packages().join("candidate").exists());
    fs::write(&protected, protected_bytes).unwrap();
    let external = archive(&original.capture_id).join("external.json");
    let retained = external.with_file_name("retained.json");
    fs::rename(&external, &retained).unwrap();
    fs::copy(&retained, &external).unwrap();
    assert!(restore().is_err());
    fs::remove_file(external).unwrap();
    fs::rename(
        retained,
        archive(&original.capture_id).join("external.json"),
    )
    .unwrap();
    let other = host
        .new_project(&new_operation_id().unwrap(), "other", "Other")
        .unwrap();
    assert!(
        host.restore_offline(
            &operation,
            &other.registration_id,
            &original.capture_id,
            1,
            &fixture.packages(),
            "candidate"
        )
        .is_err()
    );
    let foreign_id = original.capture_id.clone();
    std::thread::spawn(move || {
        let foreign = Fixture::new(Environment::Staging);
        let (host, project) = setup_project(&foreign);
        assert!(
            host.restore_offline(
                &new_operation_id().unwrap(),
                &project.registration_id,
                &foreign_id,
                1,
                &foreign.packages(),
                "foreign",
            )
            .is_err()
        );
    })
    .join()
    .unwrap();
    assert!(restore().is_ok());
    assert_eq!(
        host.read_project(&project.registration_id, 1).unwrap().name,
        "Changed"
    );
}

#[test]
fn restore_offline_conflicts_and_later_generation_do_not_activate_candidate() {
    let fixture = Fixture::new(Environment::Staging);
    let (host, project) = setup_project(&fixture);
    let capture = record_capture(&host, &project);
    let operation = new_operation_id().unwrap();
    let stage = fixture.packages().join(format!(".restore-{operation}"));
    fs::create_dir(&stage).unwrap();
    let restore = |name| {
        host.restore_offline(
            &operation,
            &project.registration_id,
            &capture.capture_id,
            1,
            &fixture.packages(),
            name,
        )
    };
    assert!(restore("candidate").is_err());
    fs::remove_dir(stage).unwrap();
    fs::create_dir(fixture.packages().join("OCCUPIED")).unwrap();
    assert!(restore("occupied").is_err());
    assert!(restore("..").is_err());
    let receipt = restore("candidate").unwrap();
    let candidate_db = receipt.final_root.join("data").join("project.sqlite3");
    let held = candidate_db.with_file_name("original.sqlite3");
    fs::rename(&candidate_db, &held).unwrap();
    fs::copy(&held, &candidate_db).unwrap();
    assert!(host.activate_restored_project(&receipt, 1).is_err());
    assert!(host.recover_offline_restore(&operation, true).is_err());
    assert_eq!(
        host.read_project(&project.registration_id, 1).unwrap().name,
        "Captured title"
    );
    fs::remove_file(&candidate_db).unwrap();
    fs::rename(held, candidate_db).unwrap();
    let moved = host
        .move_project(
            &new_operation_id().unwrap(),
            &project.registration_id,
            1,
            &fixture.packages(),
            "moved",
        )
        .unwrap();
    assert_eq!(moved.generation, receipt.target_generation + 1);
    assert!(host.activate_restored_project(&receipt, 1).is_err());
    assert!(
        host.activate_restored_project(&receipt, moved.generation)
            .is_err()
    );
    assert_eq!(
        host.recover_restore_activation(&receipt.activation_operation_id)
            .unwrap(),
        None
    );
    assert!(receipt.final_root.exists());
    assert_eq!(
        host.read_project(&project.registration_id, moved.generation)
            .unwrap()
            .name,
        "Captured title"
    );
}

#[test]
fn real_child_reconciles_capture_offline_and_activation_boundaries() {
    for phase in [
        "capture-published",
        "restore-intent",
        "restore-prepared",
        "restore-published",
        "restore-offline-readback",
        "restore-activation-intent",
        "restore-pointer",
        "restore-readback",
    ] {
        let fixture = Fixture::new(Environment::Production);
        let (host, project) = setup_project(&fixture);
        let capture_id = new_operation_id().unwrap();
        let operation = new_operation_id().unwrap();
        let captures = phase == "capture-published";
        let activates = matches!(
            phase,
            "restore-activation-intent" | "restore-pointer" | "restore-readback"
        );
        if !captures {
            host.capture_project(&capture_id, &project.registration_id, 1)
                .unwrap();
        }
        let receipt = if activates {
            Some(
                host.restore_offline(
                    &operation,
                    &project.registration_id,
                    &capture_id,
                    1,
                    &fixture.packages(),
                    "candidate",
                )
                .unwrap(),
            )
        } else {
            None
        };
        drop(host);
        assert_eq!(
            fixture
                .child_command(phase, &operation)
                .env("VSS_D3_RESTORE_CAPTURE", &capture_id)
                .env("VSS_D3_RESTORE_REGISTRATION", &project.registration_id)
                .status()
                .unwrap()
                .code(),
            Some(93),
            "{phase}"
        );
        let fresh = fixture.host();
        if captures {
            assert!(fresh.recover_capture(&capture_id, false).is_err());
            assert_eq!(
                fresh
                    .recover_capture(&capture_id, true)
                    .unwrap()
                    .captured_generation,
                1
            );
        } else if let Some(receipt) = receipt {
            if phase == "restore-pointer" {
                let db = receipt.final_root.join("data").join("project.sqlite3");
                let held = db.with_file_name("retained.sqlite3");
                fs::rename(&db, &held).unwrap();
                fs::copy(&held, &db).unwrap();
                assert!(
                    fresh
                        .recover_restore_activation(&receipt.activation_operation_id)
                        .is_err()
                );
                assert!(fresh.activate_restored_project(&receipt, 1).is_err());
                assert!(fresh.recover_offline_restore(&operation, false).is_err());
                fs::remove_file(&db).unwrap();
                fs::rename(held, db).unwrap();
            }
            let observed = fresh
                .recover_restore_activation(&receipt.activation_operation_id)
                .unwrap();
            assert_eq!(observed.is_none(), phase == "restore-activation-intent");
            let committed = fresh.activate_restored_project(&receipt, 1).unwrap();
            assert_eq!(
                fresh
                    .recover_restore_activation(&receipt.activation_operation_id)
                    .unwrap(),
                Some(committed)
            );
            assert!(fresh.read_project(&project.registration_id, 1).is_err());
            assert_eq!(
                fresh
                    .read_project(&project.registration_id, 2)
                    .unwrap()
                    .name,
                "Captured title"
            );
        } else {
            let state = fresh.recover_offline_restore(&operation, false).unwrap();
            if phase == "restore-published" {
                assert_eq!(state, OfflineRecovery::PublishedAwaitingRecord);
            }
            let state = fresh.recover_offline_restore(&operation, true).unwrap();
            if phase == "restore-prepared" {
                assert_eq!(state, OfflineRecovery::Paused);
                assert!(
                    fixture
                        .packages()
                        .join(format!(".restore-{operation}"))
                        .exists()
                );
            } else {
                let OfflineRecovery::Ready(receipt) = state else {
                    panic!("expected ready: {phase}")
                };
                assert!(
                    fresh
                        .recover_restore_activation(&receipt.activation_operation_id)
                        .unwrap()
                        .is_none()
                );
                assert_eq!(
                    fresh
                        .read_project(&project.registration_id, 1)
                        .unwrap()
                        .name,
                    "Captured title"
                );
            }
            let registry = Registry::open(&fresh).unwrap();
            assert_eq!(
                registry
                    .binding(&project.registration_id)
                    .unwrap()
                    .descriptor
                    .generation,
                1
            );
        }
    }
}

#[test]
fn capture_upgrades_preexisting_move_registry_and_preserves_history() {
    let fixture = Fixture::new(Environment::Production);
    let (host, created) = setup_project(&fixture);
    let moved = host
        .move_project(
            &new_operation_id().unwrap(),
            &created.registration_id,
            1,
            &fixture.packages(),
            "moved",
        )
        .unwrap();
    let before = {
        let registry = Registry::open(&host).unwrap();
        assert_eq!(super::super::relocate::version(&registry.db).unwrap(), 2);
        registry.binding(&moved.registration_id).unwrap()
    };
    let capture = record_capture(&host, &moved);
    assert_eq!(capture.captured_generation, 2);
    {
        let registry = Registry::open(&host).unwrap();
        assert_eq!(super::super::relocate::version(&registry.db).unwrap(), 3);
        assert_eq!(registry.binding(&moved.registration_id).unwrap(), before);
        let count: i64 = registry
            .db
            .query_row("SELECT count(*) FROM active_binding", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }
    assert_eq!(
        host.recover_move(&moved.operation_id, false).unwrap(),
        MoveRecovery::Committed(moved)
    );
    assert_eq!(
        host.recover_new(&created.operation_id, false).unwrap(),
        NewRecovery::Committed(created)
    );
}
