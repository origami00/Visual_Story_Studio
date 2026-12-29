// Windows-only test of the real Store and SQLite migration services.
use super::{MAXIMUM_SCHEMA, RECHECK};
use crate::{binding::Binding, bootstrap, host::Desktop, ids};
use std::fs;
use vss_migration_runner::{Backup, desktop_development};

#[path = "../../../tests/upgrade-service-support.rs"]
mod support;
use support::*;

#[test]
#[ignore = "requires the isolated Windows upgrade service driver"]
fn upgrade_and_restore_copy() {
    let root = fixture_root();
    let source = source(&root);
    let live = root.join("project");
    let database_path = database(&live);
    let profile = root.join("bindings");
    let marker = live.join("project.vss-dev.json");
    let binding_path = binding(&root, &source.project);
    let backups = live.join("backups").join("pre-migration");
    let count_backups = || fs::read_dir(&backups).unwrap().count();
    let baseline_backups = count_backups();
    let desktop = Desktop::new(&profile).unwrap();
    let mut store = desktop.0.lock().unwrap();

    let open_error = store.open(&live, Some(&source.project)).err().unwrap();
    assert_eq!(
        open_error,
        format!("VSS_UPGRADE_REQUIRED:{}:4", source.project)
    );
    assert!(store.active.is_none());
    let pending = store.prepare_upgrade(&source.project).unwrap();
    assert_eq!((pending.from, pending.to), (LEGACY_SCHEMA, MAXIMUM_SCHEMA));
    assert_eq!(pending.path, live);
    let wrong_token = ids::new_id().unwrap();
    assert_eq!(store.apply_upgrade(&wrong_token).err().unwrap(), RECHECK);

    let journal = database_path.with_file_name("project.sqlite3-journal");
    let journal_contents = b"synthetic unresolved rollback evidence";
    write_new(&journal, journal_contents);
    assert!(
        store
            .apply_upgrade(&pending.token)
            .err()
            .unwrap()
            .contains("数据库可能需要恢复")
    );
    assert_eq!(store.apply_upgrade(&pending.token).err().unwrap(), RECHECK);
    assert_eq!(digest(&database_path), source.database_sha);
    assert_eq!(digest(&binding_path), source.binding_sha);
    assert_eq!(fs::read(&journal).unwrap(), journal_contents);
    assert_eq!(count_backups(), baseline_backups);
    fs::remove_file(journal).unwrap();

    // A byte-identical replacement is still a different registration.
    // Reuse the original fixture file after the failed attempt.
    let held = store.prepare_upgrade(&source.project).unwrap();
    let original = root.join("original-registration");
    fs::rename(&binding_path, &original).unwrap();
    write_new(&binding_path, &fs::read(&original).unwrap());
    assert_eq!(digest(&binding_path), source.binding_sha);
    assert_eq!(store.apply_upgrade(&held.token).err().unwrap(), RECHECK);
    assert!(store.active.is_none());
    fs::rename(&binding_path, root.join("replacement-registration")).unwrap();
    // A trusted registration that no longer agrees with the database must
    // not produce a confirmation or alter the legacy project.
    let mut renamed: serde_json::Value =
        serde_json::from_slice(&fs::read(&original).unwrap()).unwrap();
    renamed["title"] = "另一份合成项目".into();
    write_new(&binding_path, &serde_json::to_vec(&renamed).unwrap());
    assert!(
        store
            .prepare_upgrade(&source.project)
            .err()
            .unwrap()
            .contains("与本机登记不符")
    );
    assert!(store.upgrade.is_none());
    fs::rename(&binding_path, root.join("renamed-registration")).unwrap();
    fs::rename(&original, &binding_path).unwrap();
    assert_eq!(store.apply_upgrade(&held.token).err().unwrap(), RECHECK);
    assert_eq!(digest(&database_path), source.database_sha);
    assert_eq!(count_backups(), baseline_backups);

    let confirmed = store.prepare_upgrade(&source.project).unwrap();
    assert_ne!(confirmed.token, pending.token);
    let upgraded = store.apply_upgrade(&confirmed.token).unwrap();
    assert_eq!(
        (upgraded.from, upgraded.to),
        (LEGACY_SCHEMA, MAXIMUM_SCHEMA)
    );
    let project = store.active.take().unwrap();
    let view = project.view().unwrap();
    assert_eq!(view.works.len(), 1);
    let work = &view.works[0];
    assert_eq!(work.id, source.work);
    assert_eq!(work.document_id, source.document);
    assert_eq!(work.chapters[0].id, source.chapter);
    assert_eq!(work.chapters[0].text, BODY);
    assert_eq!(
        project
            .history_preview(&source.document, &source.chapter, &source.version)
            .unwrap(),
        BODY
    );
    drop(project);
    assert_eq!(digest(&binding_path), source.binding_sha);
    assert_eq!(digest(&marker), source.marker_sha);
    assert_eq!(count_backups(), baseline_backups + 1);
    assert_eq!(
        inspect(&database_path, MAXIMUM_SCHEMA),
        (BODY.into(), source.receipts)
    );

    let backup = Backup {
        manifest_path: upgraded.backup_path.with_file_name("manifest.json"),
        backup_path: upgraded.backup_path,
    };
    let copy = root.join("offline-004");
    fs::create_dir(&copy).unwrap();
    fs::create_dir(copy.join("data")).unwrap();
    let copy_database = database(&copy);
    let ctx = bootstrap::context(&live, &database_path, &source.project).unwrap();
    let snapshot = [
        digest(&database_path),
        digest(&binding_path),
        digest(&backup.backup_path),
        digest(&backup.manifest_path),
    ];
    let native_binding = Binding::read(&profile, &source.project).unwrap();
    desktop_development::restore_backup(&ctx, &backup, &copy_database, || {
        native_binding.verify(&live, &database_path).map_err(|_| {
            vss_migration_runner::MigrationError {
                code: vss_migration_runner::ErrorCode::DatabaseIdentityMismatch,
                detail: "synthetic project binding changed".into(),
                scope_violations: Vec::new(),
                backup: None,
                backup_version: None,
                last_confirmed_version: None,
            }
        })
    })
    .unwrap();
    assert_eq!(
        inspect(&copy_database, LEGACY_SCHEMA),
        (BODY.into(), source.receipts)
    );
    assert_eq!(digest(&copy_database), snapshot[2]);
    write_new(
        &copy.join("project.vss-dev.json"),
        &fs::read(marker).unwrap(),
    );
    write_new(&copy.join(".vss-migration.lock"), b"");
    assert_eq!(
        snapshot,
        [
            digest(&database_path),
            digest(&binding_path),
            digest(&backup.backup_path),
            digest(&backup.manifest_path),
        ]
    );
    assert_eq!(fs::read_dir(&profile).unwrap().count(), 1);
}
