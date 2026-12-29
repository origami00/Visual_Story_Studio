use super::*;

pub(super) struct Fixture {
    _temp: tempfile::TempDir,
    pub(super) ctx: MigrationContext,
}
impl Fixture {
    pub(super) fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let ctx = MigrationContext {
            environment: Environment::Development,
            environment_id: "development".into(),
            project_id: "79dcf915-3dd4-4d53-806c-bb7f8b95aa81".into(),
            database_path: temp.path().join("project.sqlite3"),
            project_root: temp.path().into(),
            expected_application_id: Environment::Development.product_application_id(),
            app_version: Version::new(0, 1, 0),
            minimum_app_versions: std::array::from_fn(|_| Version::new(0, 1, 0)),
            journal_policy: JournalPolicy::Preserve,
        };
        let db = Connection::open(&ctx.database_path).unwrap();
        db.execute_batch(MIGRATIONS[0].sql).unwrap();
        db.execute(
            "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,'原始项目',1,1)",
            [&ctx.project_id],
        )
        .unwrap();
        db.pragma_update(None, "application_id", ctx.expected_application_id)
            .unwrap();
        lineage::register(&db, &MIGRATIONS[0], &ctx.app_version).unwrap();
        drop(db);
        MigrationRunner::default().migrate(&ctx).unwrap();
        Self { _temp: temp, ctx }
    }
    pub(super) fn bytes(&self) -> Vec<u8> {
        fs::read(&self.ctx.database_path).unwrap()
    }
    pub(super) fn db(&self) -> Connection {
        connect(&self.ctx.database_path, false).unwrap()
    }
}

#[test]
fn preflight_refuses_mismatched_registration_or_backup_lineage_without_writes() {
    let fixture = Fixture::new();
    let backups = fixture.ctx.project_root.join("backups/pre-migration");
    let count = || fs::read_dir(&backups).unwrap().count();
    let before = fixture.bytes();
    let initial = count();
    // An ordinary schema read alone succeeds: it has no registration title.
    assert_eq!(verify(&fixture.ctx, || Ok(())).unwrap().version, 4);
    let failure = prepare_upgrade(&fixture.ctx, "另一份登记", || Ok(())).unwrap_err();
    assert_eq!(failure.code, ErrorCode::DatabaseIdentityMismatch);
    assert!(failure.backup.is_none());
    assert_eq!(fixture.bytes(), before);

    let confirmed = prepare_upgrade(&fixture.ctx, "原始项目", || Ok(())).unwrap();
    assert_eq!(confirmed.version, 4);
    fixture
        .db()
        .execute("UPDATE projects SET name='更名后的项目'", [])
        .unwrap();
    let renamed = fixture.bytes();
    let stale = migrate_confirmed(
        &fixture.ctx,
        confirmed.version,
        &confirmed.sha256,
        || Ok(()),
    )
    .unwrap_err();
    assert_eq!(stale.code, ErrorCode::DatabaseIdentityMismatch);
    assert!(stale.backup.is_none());
    assert!(prepare_upgrade(&fixture.ctx, "原始项目", || Ok(())).is_err());
    let current = prepare_upgrade(&fixture.ctx, "更名后的项目", || Ok(())).unwrap();
    assert_ne!(current.sha256, confirmed.sha256);
    assert_eq!(fixture.bytes(), renamed);

    // This drift leaves the version, checksums, FKs and shape intact, but
    // wouldn't qualify as the source for a verified offline snapshot.
    fixture
        .db()
        .execute(
            "UPDATE schema_migrations SET migration_name='foreign' WHERE version=2",
            [],
        )
        .unwrap();
    let corrupt = fixture.bytes();
    assert!(prepare_upgrade(&fixture.ctx, "更名后的项目", || Ok(())).is_err());
    assert_eq!(fixture.bytes(), corrupt);
    assert_eq!(count(), initial);
}

#[test]
fn explicit_development_upgrade_preserves_004_and_does_not_replay_005() {
    let fixture = Fixture::new();
    assert_eq!(verify(&fixture.ctx, || Ok(())).unwrap().version, 4);
    let report = migrate(&fixture.ctx, || Ok(())).unwrap();
    assert_eq!(
        (report.from_version, report.to_version),
        (4, MAXIMUM_SCHEMA)
    );
    assert_eq!(report.applied.len(), (MAXIMUM_SCHEMA - 4) as usize);
    let backup = report.backup.unwrap();
    let snapshot =
        Connection::open_with_flags(&backup.backup_path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(
        snapshot
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        4
    );
    assert!(backup.manifest_path.is_file());
    assert_eq!(
        fixture
            .db()
            .query_row("SELECT name FROM projects", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "原始项目"
    );
    assert_eq!(
        fixture
            .db()
            .query_row(
                "SELECT app_version FROM schema_migrations WHERE version=5",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
        lineage::D09_LABEL
    );
    assert_eq!(
        verify(&fixture.ctx, || Ok(())).unwrap().version,
        MAXIMUM_SCHEMA
    );
    assert!(migrate(&fixture.ctx, || Ok(())).unwrap().backup.is_none());
    assert_eq!(
        product_preflight(Environment::Development, &Version::new(0, 1, 0))
            .unwrap()
            .maximum_schema,
        4
    );
}

#[test]
fn legacy_open_refuses_a_real_upgraded_source_and_can_restore_its_separate_004_pair() {
    let fixture = Fixture::new();
    let backup = migrate(&fixture.ctx, || Ok(())).unwrap().backup.unwrap();
    let upgraded = fixture.bytes();
    let saved_database = fs::read(&backup.backup_path).unwrap();
    let saved_manifest = fs::read(&backup.manifest_path).unwrap();
    let legacy = MigrationRunner::default();
    assert_eq!(
        legacy.verify(&fixture.ctx).unwrap_err().code,
        ErrorCode::DatabaseSchemaNewerThanApp
    );
    assert_eq!(
        legacy.migrate(&fixture.ctx).unwrap_err().code,
        ErrorCode::DatabaseSchemaNewerThanApp
    );
    let destination = tempfile::tempdir().unwrap();
    let original = destination.path().join("legacy.sqlite");
    RestoreService
        .restore(&fixture.ctx, &backup, &original)
        .unwrap();
    assert_eq!(fs::read(&original).unwrap(), saved_database);
    let offline = Connection::open_with_flags(&original, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(
        lineage::read_state_at(&offline, &fixture.ctx, 4)
            .unwrap()
            .version,
        4
    );
    assert_eq!(fixture.bytes(), upgraded);
    assert_eq!(fs::read(&backup.backup_path).unwrap(), saved_database);
    assert_eq!(fs::read(&backup.manifest_path).unwrap(), saved_manifest);
    assert_eq!(
        verify(&fixture.ctx, || Ok(())).unwrap().version,
        MAXIMUM_SCHEMA
    );
}

#[test]
fn staging_production_preview_labels_and_managed_packages_are_rejected_unchanged() {
    for environment in [Environment::Staging, Environment::Production] {
        let mut fixture = Fixture::new();
        let before = fixture.bytes();
        fixture.ctx.environment = environment;
        fixture.ctx.environment_id = environment.id().into();
        fixture.ctx.expected_application_id = environment.product_application_id();
        assert!(migrate(&fixture.ctx, || Ok(())).is_err());
        assert_eq!(before, fixture.bytes());
    }
    let mut fixture = Fixture::new();
    let before = fixture.bytes();
    fixture.ctx.app_version = Version::parse(lineage::D09_LABEL).unwrap();
    assert!(migrate(&fixture.ctx, || Ok(())).is_err());
    fixture.ctx.app_version = Version::new(0, 1, 0);
    fs::write(
        fixture.ctx.project_root.join("project.vss.json"),
        b"managed evidence",
    )
    .unwrap();
    assert!(migrate(&fixture.ctx, || Ok(())).is_err());
    assert_eq!(before, fixture.bytes());
}

#[test]
fn journals_missing_lock_and_lost_native_authority_never_modify_the_source() {
    let fixture = Fixture::new();
    for suffix in ["-journal", "-wal", "-shm"] {
        let path = fixture
            .ctx
            .project_root
            .join(format!("project.sqlite3{suffix}"));
        fs::write(&path, b"preserve recovery evidence").unwrap();
        let before = fixture.bytes();
        assert_eq!(
            prepare_upgrade(&fixture.ctx, "原始项目", || Ok(()))
                .unwrap_err()
                .code,
            ErrorCode::DatabaseRecoveryRequired
        );
        assert_eq!(
            migrate(&fixture.ctx, || Ok(())).unwrap_err().code,
            ErrorCode::DatabaseRecoveryRequired
        );
        assert_eq!(fs::read(&path).unwrap(), b"preserve recovery evidence");
        assert_eq!(fixture.bytes(), before);
        fs::remove_file(path).unwrap();
    }
    let before = fixture.bytes();
    assert!(migrate(&fixture.ctx, || Err(invalid("registration changed"))).is_err());
    fs::remove_file(fixture.ctx.project_root.join(".vss-migration.lock")).unwrap();
    assert!(prepare_upgrade(&fixture.ctx, "原始项目", || Ok(())).is_err());
    assert!(migrate(&fixture.ctx, || Ok(())).is_err());
    assert!(
        !fixture
            .ctx
            .project_root
            .join(".vss-migration.lock")
            .exists()
    );
    assert_eq!(before, fixture.bytes());
}

#[test]
fn failed_005_rolls_back_and_retains_verified_004_backup() {
    let fixture = Fixture::new();
    let runner = MigrationRunner {
        hook: Some(|_, version, phase| {
            if version == 5 && phase == crate::tests::Phase::BeforeChecks {
                return Err(invalid("synthetic precommit failure"));
            }
            Ok(())
        }),
    };
    let error = migrate_with_runner(&runner, &fixture.ctx, || Ok(()), None).unwrap_err();
    assert_eq!(error.backup_version, Some(4));
    assert_eq!(error.last_confirmed_version, Some(4));
    assert!(error.backup.unwrap().backup_path.is_file());
    assert_eq!(verify(&fixture.ctx, || Ok(())).unwrap().version, 4);
    assert!(
        !fixture
            .db()
            .prepare("SELECT 1 FROM sqlite_schema WHERE name='assets'")
            .unwrap()
            .exists([])
            .unwrap()
    );
}

#[test]
fn foreign_identity_catalog_drift_and_unapproved_future_schema_fail_closed() {
    let fixture = Fixture::new();
    fixture
        .db()
        .pragma_update(None, "user_version", MAXIMUM_SCHEMA + 1)
        .unwrap();
    let before = fixture.bytes();
    assert_eq!(
        migrate(&fixture.ctx, || Ok(())).unwrap_err().code,
        ErrorCode::DatabaseSchemaNewerThanApp
    );
    assert_eq!(before, fixture.bytes());
    fixture.db().pragma_update(None, "user_version", 4).unwrap();
    fixture
        .db()
        .execute_batch("CREATE TABLE unexpected(value TEXT)")
        .unwrap();
    assert_eq!(
        migrate(&fixture.ctx, || Ok(())).unwrap_err().code,
        ErrorCode::MigrationSchemaMismatch
    );
    fixture.db().execute_batch("DROP TABLE unexpected").unwrap();
    fixture
        .db()
        .pragma_update(None, "application_id", 123)
        .unwrap();
    assert_eq!(
        migrate(&fixture.ctx, || Ok(())).unwrap_err().code,
        ErrorCode::DatabaseIdentityMismatch
    );
}

#[test]
fn a_same_schema_edit_after_backup_requires_a_new_confirmation() {
    use std::cell::Cell;

    let fixture = Fixture::new();
    let digest = backup::digest_file(&fixture.ctx.database_path).unwrap();
    let backups = fixture.ctx.project_root.join("backups/pre-migration");
    let initial = fs::read_dir(&backups).unwrap().count();
    let changed = Cell::new(false);
    let error = migrate_confirmed(&fixture.ctx, 4, &digest, || {
        if !changed.get() && fs::read_dir(&backups).unwrap().count() > initial {
            fixture
                .db()
                .execute("UPDATE projects SET name='确认后更改'", [])
                .unwrap();
            changed.set(true);
        }
        Ok(())
    })
    .unwrap_err();
    assert!(changed.get());
    assert_eq!(error.code, ErrorCode::DatabaseIdentityMismatch);
    assert_eq!(error.last_confirmed_version, Some(4));
    let snapshot = error.backup.unwrap();
    let original = connect(&snapshot.backup_path, true).unwrap();
    assert_eq!(
        original
            .query_row("SELECT name FROM projects", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "原始项目"
    );
    assert_eq!(
        fixture
            .db()
            .query_row("SELECT name FROM projects", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "确认后更改"
    );
    assert_eq!(verify(&fixture.ctx, || Ok(())).unwrap().version, 4);

    let digest = backup::digest_file(&fixture.ctx.database_path).unwrap();
    let report = migrate_confirmed(&fixture.ctx, 4, &digest, || Ok(())).unwrap();
    assert_eq!(report.to_version, MAXIMUM_SCHEMA);
    assert_ne!(report.backup.unwrap().backup_path, snapshot.backup_path);
}
