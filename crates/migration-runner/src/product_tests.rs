use super::*;

fn product(environment: Environment) -> Fixture {
    let mut f = Fixture::new();
    f.ctx.environment = environment;
    f.ctx.environment_id = environment.id().into();
    f.ctx.expected_application_id = environment.product_application_id();
    f.ctx.app_version = Version::new(0, 1, 0);
    f.db()
        .pragma_update(None, "application_id", f.ctx.expected_application_id)
        .unwrap();
    f
}

const ENVIRONMENTS: [Environment; 3] = [
    Environment::Development,
    Environment::Staging,
    Environment::Production,
];

#[test]
fn pm01_product_environment_ids_and_cross_environment_rejection() {
    for (source, expected) in ENVIRONMENTS
        .into_iter()
        .zip([0x5653_5344, 0x5653_5353, 0x5653_5350])
    {
        let mut f = product(source);
        assert_eq!(f.ctx.expected_application_id, expected);
        let runner = MigrationRunner::default();
        let original = fs::read(&f.ctx.database_path).unwrap();
        for other in ENVIRONMENTS.into_iter().filter(|other| *other != source) {
            let lock = f.ctx.project_root.join(".vss-migration.lock");
            let lock_existed = lock.exists();
            f.ctx.environment = other;
            f.ctx.environment_id = other.id().into();
            assert_eq!(
                runner.migrate(&f.ctx).unwrap_err().code,
                ErrorCode::DatabaseIdentityMismatch
            );
            assert_eq!(lock.exists(), lock_existed);
            f.ctx.expected_application_id = other.product_application_id();
            assert_eq!(
                runner.migrate(&f.ctx).unwrap_err().code,
                ErrorCode::DatabaseIdentityMismatch
            );
            f.ctx.expected_application_id = expected;
            assert_eq!(fs::read(&f.ctx.database_path).unwrap(), original);
        }
        f.ctx.environment = source;
        f.ctx.environment_id = source.id().into();
        for fixture_id in [0x5653_5301, 0x5653_5302, 0x5653_5303] {
            f.ctx.expected_application_id = fixture_id;
            assert_eq!(
                runner.inspect(&f.ctx).unwrap_err().code,
                ErrorCode::MigrationContextInvalid
            );
        }
        f.ctx.expected_application_id = expected;
        assert_eq!(runner.migrate(&f.ctx).unwrap().to_version, 4);
    }
}

#[test]
fn pm03_release_precedence_and_production_stable_gate_before_lock_or_restore() {
    let mut f = product(Environment::Production);
    let runner = MigrationRunner::default();
    let fake = Backup {
        backup_path: f.space.path().join("none.sqlite"),
        manifest_path: f.space.path().join("none.json"),
    };
    for version in ["0.0.99", "0.1.0-rc.1", "0.2.0-alpha.1+build"] {
        f.ctx.app_version = Version::parse(version).unwrap();
        assert_eq!(
            runner.migrate(&f.ctx).unwrap_err().code,
            ErrorCode::MigrationContextInvalid
        );
        assert_eq!(
            RestoreService
                .restore(&f.ctx, &fake, &f.space.path().join("never.sqlite"))
                .unwrap_err()
                .code,
            ErrorCode::MigrationContextInvalid
        );
        assert!(!f.ctx.project_root.join(".vss-migration.lock").exists());
        assert!(!f.ctx.project_root.join("backups").exists());
    }
    for environment in [Environment::Development, Environment::Staging] {
        assert_eq!(
            product_preflight(environment, &Version::parse("0.2.0-alpha").unwrap())
                .unwrap_err()
                .code,
            ErrorCode::MigrationContextInvalid
        );
    }
    f.ctx.app_version = Version::parse("0.1.0+build.a").unwrap();
    let a = product_preflight(f.ctx.environment, &f.ctx.app_version).unwrap();
    let b =
        product_preflight(f.ctx.environment, &Version::parse("0.1.0+build.b").unwrap()).unwrap();
    assert_eq!(a, b);
    f.ctx.minimum_app_versions = [
        Version::new(999, 0, 0),
        Version::new(0, 0, 0),
        Version::new(1, 0, 0),
    ];
    assert_eq!(runner.migrate(&f.ctx).unwrap().to_version, 4);
}

#[test]
fn pm04_policy_runtime_boundary_and_native_v4() {
    let env = Environment::Production;
    let stable = Version::new(0, 1, 0);
    for old in [3_046_001, 3_052_999] {
        assert_eq!(policy::product_limit(&stable, old, false).unwrap(), 3);
        assert_eq!(
            policy::product_limit(&stable, old, true).unwrap_err().code,
            ErrorCode::SqliteVersionUnsupported
        );
    }
    assert_eq!(
        policy::product_limit(&stable, 3_046_000, false)
            .unwrap_err()
            .code,
        ErrorCode::SqliteVersionUnsupported
    );
    assert_eq!(policy::product_limit(&stable, 3_053_000, true).unwrap(), 4);
    assert_eq!(
        product_preflight(env, &stable)
            .unwrap()
            .sqlite_version_number,
        3_054_001
    );
    let f = product(env);
    assert_eq!(
        MigrationRunner::default()
            .migrate(&f.ctx)
            .unwrap()
            .to_version,
        4
    );
    assert_eq!(
        f.db()
            .query_row(
                "SELECT [notnull] FROM pragma_table_info('documents') WHERE name='work_id'",
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
}

#[test]
fn pm02_product_shape_and_applied_schema_cannot_be_forged() {
    let f = product(Environment::Production);
    let runner = MigrationRunner::default();
    let db = f.db();
    db.execute_batch("CREATE VIEW foreign_view AS SELECT 1")
        .unwrap();
    assert_eq!(
        runner.migrate(&f.ctx).unwrap_err().code,
        ErrorCode::MigrationSchemaMismatch
    );
    assert!(!f.ctx.project_root.join("backups").exists());
    db.execute_batch("DROP VIEW foreign_view").unwrap();
    f.db().pragma_update(None, "user_version", 5).unwrap();
    assert_eq!(
        runner.inspect(&f.ctx).unwrap_err().code,
        ErrorCode::DatabaseSchemaNewerThanApp
    );
    f.db().pragma_update(None, "user_version", 1).unwrap();
    runner.migrate(&f.ctx).unwrap();
    assert!(runner.migrate(&f.ctx).unwrap().applied.is_empty());
    db.execute_batch("DROP TRIGGER trg_adr010_link_insert;
        CREATE TRIGGER trg_adr010_link_insert BEFORE INSERT ON document_node_links BEGIN SELECT 1; END;").unwrap();
    assert_eq!(
        runner.migrate(&f.ctx).unwrap_err().code,
        ErrorCode::MigrationSchemaMismatch
    );

    let fake = product(Environment::Production);
    let db = fake.db();
    db.execute_batch(
        "CREATE TEMP TABLE vss_migration_context(singleton, environment_id);
        INSERT INTO vss_migration_context VALUES(1,'production');",
    )
    .unwrap();
    db.execute_batch(MIGRATIONS[1].sql).unwrap();
    db.execute_batch(MIGRATIONS[2].sql).unwrap();
    for migration in &MIGRATIONS[1..] {
        lineage::register(&db, migration, &fake.ctx.app_version).unwrap();
    }
    assert_eq!(
        runner.inspect(&fake.ctx).unwrap_err().code,
        ErrorCode::MigrationSchemaMismatch
    );
}

#[test]
fn pm16_legacy_002_and_unmarked_prototype_refused() {
    let f = product(Environment::Production);
    let db = f.db();
    db.execute_batch(
        "CREATE TEMP TABLE vss_migration_context(singleton, environment_id);
        INSERT INTO vss_migration_context VALUES(1,'production');",
    )
    .unwrap();
    db.execute_batch(MIGRATIONS[1].sql).unwrap();
    lineage::register(&db, &MIGRATIONS[1], &f.ctx.app_version).unwrap();
    db.execute(
        "UPDATE schema_migrations SET checksum=?1 WHERE version=2",
        ["8617eb0e9db031b471f521aaa1a1ac4ead7116d7a424b0b0a4eebfa4fc6ea227"],
    )
    .unwrap();
    let runner = MigrationRunner::default();
    assert_eq!(
        runner.migrate(&f.ctx).unwrap_err().code,
        ErrorCode::MigrationChecksumMismatch
    );
    db.execute_batch(
        "PRAGMA application_id=0; PRAGMA user_version=0; DELETE FROM schema_migrations;",
    )
    .unwrap();
    assert_eq!(
        runner.migrate(&f.ctx).unwrap_err().code,
        ErrorCode::DatabaseIdentityMismatch
    );
    assert!(!f.ctx.project_root.join("backups").exists());
}

const GRAPH: &str = "
    INSERT INTO works(id,project_id,name,created_at,updated_at) VALUES
        ('w1','test-project','W1',1,1),('w2','test-project','W2',1,1),('w3','test-project','W3',1,1);
    INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES
        ('d1','w1','D1',1,1),('d2','w2','D2',1,1),('d3','w1','D3',1,1),('d4','w3','D4',1,1);
    INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES('t','test-project','T',1,1);
    INSERT INTO structure_levels(id,template_id,level_index,level_name,created_at,updated_at) VALUES('l','t',0,'root',1,1);
    INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at) VALUES
        ('n1','w1','t','l','N1',0,1,1),('n2','w2','t','l','N2',0,1,1),('n3','w1','t','l','N3',1,1,1);
    INSERT INTO content_variants(id,node_id,name,created_at,updated_at) VALUES
        ('v1','n1','V1',1,1),('v2','n2','V2',1,1),('v3','n3','V3',1,1);
    INSERT INTO document_node_links(id,document_id,node_id,content_variant_id,created_at,updated_at)
        VALUES('link','d1','n1','v1',1,1);";

#[test]
fn pm10_records_all_invalid_document_and_link_scopes_before_writes() {
    let f = product(Environment::Production);
    f.db().execute_batch(GRAPH).unwrap();
    f.db()
        .execute_batch(
            "PRAGMA foreign_keys=OFF;
        INSERT INTO documents(id,work_id,title,created_at,updated_at,deleted_at) VALUES
             ('null-work',NULL,'Null',1,1,2),('missing-work','unavailable','Missing',1,1,NULL);
        INSERT INTO works(id,project_id,name,created_at,updated_at) VALUES('orphan-work','absent-project','Orphan',1,1);
        UPDATE document_node_links SET document_id='d2' WHERE id='link';",
        )
        .unwrap();
    let source = fs::read(&f.ctx.database_path).unwrap();
    let error = MigrationRunner::default().migrate(&f.ctx).unwrap_err();
    assert_eq!(error.code, ErrorCode::DocumentWorkScopeInvalid);
    for (id, expected) in [
        ("null-work", ScopeViolationKind::NullWork),
        ("missing-work", ScopeViolationKind::MissingWork),
        ("link", ScopeViolationKind::CrossWork),
        ("orphan-work", ScopeViolationKind::Project),
    ] {
        assert!(
            error
                .scope_violations
                .iter()
                .any(|row| row.record_id.as_deref() == Some(id) && row.kind == expected)
        );
    }
    assert_eq!(fs::read(&f.ctx.database_path).unwrap(), source);
    assert!(!f.ctx.project_root.join("backups").exists());
}

#[test]
fn pm11_v4_preserves_standalone_and_soft_deleted_history() {
    let f = product(Environment::Production);
    let db = f.db();
    db.execute_batch(GRAPH).unwrap();
    db.execute_batch(
        "UPDATE documents SET deleted_at=22 WHERE id='d4';
                      UPDATE works SET deleted_at=23 WHERE id='w3';",
    )
    .unwrap();
    db.execute("INSERT INTO revisions(id,entity_type,entity_id,revision_number,checkpoint_type,snapshot_json,created_at)
       VALUES ('old-document','document','d4',1,'manual',?1,42)", [SNAPSHOT]).unwrap();
    let runner = MigrationRunner::default();
    assert_eq!(runner.migrate(&f.ctx).unwrap().to_version, 4);
    let history = db.query_row("SELECT r.snapshot_json,r.snapshot_hash,r.created_at,d.deleted_at,w.deleted_at,s.lifecycle_state
        FROM revisions r JOIN documents d ON d.id=r.subject_id JOIN works w ON w.id=d.work_id
        JOIN revision_subjects s ON s.subject_id=d.id AND s.subject_type='document' WHERE r.id='old-document'", [], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, i64>(2)?,
            row.get::<_, i64>(3)?, row.get::<_, i64>(4)?, row.get::<_, String>(5)?))
    }).unwrap();
    assert_eq!(
        history,
        (
            SNAPSHOT.into(),
            lineage::sha256(SNAPSHOT.as_bytes()),
            42,
            22,
            23,
            "deleted".into()
        )
    );
    assert!(
        db.execute_batch(
            "INSERT INTO documents(id,title,created_at,updated_at) VALUES('bad','Bad',1,1)"
        )
        .unwrap_err()
        .to_string()
        .contains("NOT NULL")
    );
    assert_eq!(runner.verify(&f.ctx).unwrap().version, 4);
}

fn require_constraint(db: &Connection, sql: &str, expected: &str) {
    let error = db.execute_batch(sql).unwrap_err();
    assert!(error.to_string().contains(expected), "{sql}: {error}");
}

#[test]
fn pm12_direct_link_and_all_local_reverse_edges_enforced() {
    let f = product(Environment::Production);
    f.db().execute_batch(GRAPH).unwrap();
    f.legacy_snapshot("project");
    MigrationRunner::default().migrate(&f.ctx).unwrap();
    let db = f.db();
    db.execute_batch("INSERT INTO edit_sessions(id,environment_id,project_id,editor_type,document_id,variant_id,started_at,last_activity_at,base_revision_id)
        VALUES('dual','production','test-project','novel','d3','v3',1,1,'rev-1'),
              ('document-only','production','test-project','novel','d4',NULL,1,1,NULL);
        INSERT INTO projects VALUES('other-project','Other',1,1,NULL);
        INSERT INTO document_node_links(id,document_id,node_id,content_variant_id,display_order,created_at,updated_at)
        VALUES('repeat','d1','n1','v1',2,1,1);
        INSERT INTO document_items(id,document_id,item_type,variant_id,document_node_link_id,created_at,updated_at)
        VALUES('item','d1','node_title','v1','link',1,1);").unwrap();
    for (sql, expected) in [
        (
            "INSERT INTO document_node_links(id,document_id,node_id,content_variant_id,created_at,updated_at) VALUES('bad','d2','n1','v1',1,1)",
            "must share a Work",
        ),
        (
            "UPDATE document_node_links SET node_id='n2',content_variant_id='v2' WHERE id='repeat'",
            "must share a Work",
        ),
        (
            "UPDATE document_node_links SET content_variant_id='v2' WHERE id='repeat'",
            "FOREIGN KEY",
        ),
        (
            "UPDATE document_items SET document_id='d2' WHERE id='item'",
            "FOREIGN KEY",
        ),
        (
            "DELETE FROM document_node_links WHERE id='link'",
            "FOREIGN KEY",
        ),
        (
            "UPDATE documents SET work_id='w2' WHERE id='d1'",
            "invalidate a Link",
        ),
        (
            "UPDATE story_nodes SET work_id='w2',sort_order=2 WHERE id='n1'",
            "invalidate a Link",
        ),
        (
            "UPDATE documents SET work_id='w2' WHERE id='d3'",
            "invalidate an EditSession",
        ),
        (
            "UPDATE story_nodes SET work_id='w2' WHERE id='n3'",
            "invalidate an EditSession",
        ),
        (
            "UPDATE content_variants SET node_id='n2' WHERE id='v3'",
            "invalidate an EditSession",
        ),
        (
            "UPDATE works SET project_id='other-project' WHERE id='w3'",
            "invalidate an EditSession",
        ),
        (
            "UPDATE works SET project_id='other-project' WHERE id='w2'",
            "invalidate a StoryNode template",
        ),
        (
            "UPDATE structure_templates SET project_id='other-project' WHERE id='t'",
            "invalidate a StoryNode",
        ),
        (
            "UPDATE edit_sessions SET environment_id='staging' WHERE id='dual'",
            "base Revision must share",
        ),
        (
            "UPDATE edit_sessions SET project_id='other-project' WHERE id='dual'",
            "base Revision must share",
        ),
        (
            "UPDATE revisions SET snapshot_json='{}' WHERE id='rev-1'",
            "immutable",
        ),
    ] {
        require_constraint(&db, sql, expected);
    }
    for table in [
        "projects",
        "works",
        "story_nodes",
        "content_variants",
        "documents",
    ] {
        db.execute_batch(&format!("UPDATE {table} SET id=id"))
            .unwrap();
        require_constraint(
            &db,
            &format!("UPDATE {table} SET id=id||'-new'"),
            "ID is immutable",
        );
    }
    db.execute_batch("UPDATE documents SET title='Revised' WHERE id='d1';
                      UPDATE revision_subjects SET lifecycle_state='archived' WHERE subject_type='project' AND subject_id='other-project';
                      DELETE FROM projects WHERE id='other-project';
                      UPDATE documents SET work_id='w1' WHERE id='d2';").unwrap();
}

#[test]
fn pm14_004_sql_failure_keeps_v3_and_retry_creates_new_v3_backup() {
    let f = product(Environment::Production);
    let fail = MigrationRunner {
        hook: Some(|db, version, phase| {
            if version == 4 && phase == Phase::BeforeSql {
                db.execute_batch("CREATE TRIGGER trg_adr010_link_insert BEFORE INSERT ON document_node_links BEGIN SELECT 1; END;").unwrap();
            }
            Ok(())
        }),
    };
    let error = fail.migrate(&f.ctx).unwrap_err();
    assert_eq!(error.code, ErrorCode::MigrationSqlFailed);
    assert!(error.detail.contains("already exists"));
    assert_eq!(
        (error.last_confirmed_version, error.backup_version),
        (Some(3), Some(1))
    );
    let first = error.backup.unwrap();
    let runner = MigrationRunner::default();
    assert_eq!(runner.verify(&f.ctx).unwrap().version, 3);
    assert!(!exists(&f.db(), "trg_adr010_link_insert"));
    assert_eq!(
        connect(&first.backup_path, true)
            .unwrap()
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        1
    );
    let retried = runner.migrate(&f.ctx).unwrap();
    assert_eq!((retried.from_version, retried.to_version), (3, 4));
    assert_eq!(retried.applied.len(), 1);
    let second = retried.backup.unwrap();
    assert_ne!(first.backup_path, second.backup_path);
    let restored = RestoreService
        .restore(&f.ctx, &second, &f.space.path().join("v3-offline.sqlite"))
        .unwrap();
    assert_eq!(
        lineage::read_state(&connect(&restored, true).unwrap(), &f.ctx)
            .unwrap()
            .version,
        3
    );
}

#[test]
fn pm14_004_commit_acknowledgment_loss_reconciles_committed_shape() {
    let f = product(Environment::Production);
    let runner = MigrationRunner {
        hook: Some(|_, version, phase| {
            if version == 4 && phase == Phase::CommitResult {
                return Err(MigrationError::new(
                    ErrorCode::MigrationCommitUnknown,
                    "injected acknowledgment loss",
                ));
            }
            Ok(())
        }),
    };
    let report = runner.migrate(&f.ctx).unwrap();
    assert_eq!(report.to_version, 4);
    assert!(report.applied.last().unwrap().reconciled_commit);
    let retry = runner.migrate(&f.ctx).unwrap();
    assert!(retry.applied.is_empty());
    assert!(retry.backup.is_none());
}

#[test]
fn pm10_reports_legacy_session_base_and_typed_history_scope() {
    let f = product(Environment::Production);
    f.db().execute_batch(GRAPH).unwrap();
    let fail = MigrationRunner {
        hook: Some(|_, version, phase| {
            if version == 4 && phase == Phase::BeforeSql {
                return Err(MigrationError::new(
                    ErrorCode::MigrationSqlFailed,
                    "stop at v3 fixture",
                ));
            }
            Ok(())
        }),
    };
    assert_eq!(
        fail.migrate(&f.ctx).unwrap_err().last_confirmed_version,
        Some(3)
    );
    let db = f.db();
    let hash = lineage::sha256(b"{}");
    db.execute(
        "INSERT INTO revisions(id,environment_id,project_id,subject_type,subject_id,revision_number,transaction_id,revision_kind,snapshot_json,snapshot_hash,created_at)
         VALUES('history','production','test-project','document','d4',1,'txn','manual','{}',?1,1)",
        [&hash],
    ).unwrap();
    db.execute_batch("INSERT INTO edit_sessions(id,environment_id,project_id,editor_type,variant_id,started_at,last_activity_at,base_revision_id)
        VALUES('bad-base','production','test-project','novel','v1',1,1,'history');
        UPDATE edit_sessions SET environment_id='staging' WHERE id='bad-base';
        DELETE FROM documents WHERE id='d4';").unwrap();
    let error = MigrationRunner::default().migrate(&f.ctx).unwrap_err();
    assert_eq!(error.code, ErrorCode::DocumentWorkScopeInvalid);
    for (id, kind) in [
        ("bad-base", ScopeViolationKind::SessionBaseRevision),
        ("bad-base", ScopeViolationKind::Environment),
        ("history", ScopeViolationKind::HistoricalSubject),
    ] {
        assert!(
            error
                .scope_violations
                .iter()
                .any(|row| row.record_id.as_deref() == Some(id) && row.kind == kind)
        );
    }
    assert_eq!(
        db.query_row(
            "SELECT snapshot_hash FROM revisions WHERE id='history'",
            [],
            |row| row.get::<_, String>(0)
        )
        .unwrap(),
        hash
    );
    db.execute_batch("UPDATE edit_sessions SET environment_id='production' WHERE id='bad-base';
                     UPDATE revision_subjects SET lifecycle_state='archived' WHERE subject_type='document' AND subject_id='d4';").unwrap();
    assert_eq!(
        MigrationRunner::default()
            .migrate(&f.ctx)
            .unwrap()
            .to_version,
        4
    );
}

#[test]
fn pm13_product_wal_inspection_and_backup_preserve_committed_state() {
    let f = product(Environment::Production);
    let runner = MigrationRunner::default();
    paths::check_legacy_read_journal(&f.ctx.database_path).unwrap();
    let writer = f.db();
    writer
        .execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0; PRAGMA wal_checkpoint(TRUNCATE);
        UPDATE projects SET name='committed in WAL';",
        )
        .unwrap();
    assert_eq!(
        paths::check_legacy_read_journal(&f.ctx.database_path)
            .unwrap_err()
            .code,
        ErrorCode::SqliteVersionUnsupported
    );
    assert_eq!(runner.inspect(&f.ctx).unwrap().version, 1);
    let report = runner.migrate(&f.ctx).unwrap();
    assert_eq!(report.to_version, 4);
    let backup = report.backup.unwrap();
    let db = connect(&backup.backup_path, true).unwrap();
    assert_eq!(
        db.query_row("SELECT name FROM projects", [], |row| row
            .get::<_, String>(0))
            .unwrap(),
        "committed in WAL"
    );
    drop(writer);
    assert!(!f.ctx.project_root.join("test.sqlite-wal").exists());
    assert!(!f.ctx.project_root.join("test.sqlite-shm").exists());
    assert_eq!(runner.plan(&f.ctx).unwrap().to_version, 4);
    assert_eq!(runner.verify(&f.ctx).unwrap().version, 4);
}

#[test]
fn pm14_subprocess_004_interrupted_before_and_after_commit() {
    let runner = MigrationRunner::default();
    for (mode, durable) in [("product-spill", 3), ("product-after", 4)] {
        let f = product(Environment::Production);
        let mut child = subprocess(&f, mode);
        child.ready(&f);
        assert!(!child.kill().success());
        if durable == 3 {
            assert!(f.ctx.project_root.join("test.sqlite-journal").exists());
            assert_eq!(
                runner.inspect(&f.ctx).unwrap_err().code,
                ErrorCode::DatabaseRecoveryRequired
            );
        } else {
            assert_eq!(runner.verify(&f.ctx).unwrap().version, 4);
        }
        let report = runner.migrate(&f.ctx).unwrap();
        assert_eq!((report.from_version, report.to_version), (durable, 4));
        assert_eq!(report.applied.len() as i64, 4 - durable);
        assert_eq!(report.backup.is_some(), durable == 3);
        assert_eq!(runner.verify(&f.ctx).unwrap().version, 4);
    }
}

#[test]
fn pm15_restore_checks_environment_binding_manifest_and_existing_sidecar() {
    let mut f = product(Environment::Production);
    let runner = MigrationRunner::default();
    let backup = runner.migrate(&f.ctx).unwrap().backup.unwrap();
    let restore = RestoreService;
    let target = f.space.path().join("offline.sqlite");
    let source = fs::read(&f.ctx.database_path).unwrap();
    let manifest = fs::read(&backup.manifest_path).unwrap();
    f.ctx.environment = Environment::Staging;
    f.ctx.environment_id = f.ctx.environment.id().into();
    f.ctx.expected_application_id = f.ctx.environment.product_application_id();
    assert_eq!(
        restore.restore(&f.ctx, &backup, &target).unwrap_err().code,
        ErrorCode::RestoreFailed
    );
    f.ctx.environment = Environment::Production;
    f.ctx.environment_id = f.ctx.environment.id().into();
    f.ctx.expected_application_id = f.ctx.environment.product_application_id();
    fs::write(&backup.manifest_path, b"{}").unwrap();
    assert_eq!(
        restore.restore(&f.ctx, &backup, &target).unwrap_err().code,
        ErrorCode::RestoreFailed
    );
    fs::write(&backup.manifest_path, manifest).unwrap();
    let sidecar = f.space.path().join("offline.sqlite-wal");
    fs::write(&sidecar, b"preexisting").unwrap();
    assert_eq!(
        restore.restore(&f.ctx, &backup, &target).unwrap_err().code,
        ErrorCode::RestoreFailed
    );
    assert_eq!(fs::read(&sidecar).unwrap(), b"preexisting");
    assert!(!target.exists());
    assert_eq!(fs::read(&f.ctx.database_path).unwrap(), source);
}

#[test]
fn pm10_v4_postflight_diagnoses_invalid_work_and_rolls_back() {
    let f = product(Environment::Production);
    let runner = MigrationRunner {
        hook: Some(|db, version, phase| {
            if version == 4 && phase == Phase::BeforeChecks {
                db.execute_batch(
                    "PRAGMA defer_foreign_keys=ON;
                INSERT INTO documents(id,work_id,title,created_at,updated_at)
                VALUES('bad-after-ddl','absent','Bad',1,1);",
                )
                .unwrap();
            }
            Ok(())
        }),
    };
    let error = runner.migrate(&f.ctx).unwrap_err();
    assert_eq!(error.code, ErrorCode::DocumentWorkScopeInvalid);
    assert_eq!(error.last_confirmed_version, Some(3));
    assert!(
        error
            .scope_violations
            .iter()
            .any(|row| row.record_id.as_deref() == Some("bad-after-ddl")
                && row.kind == ScopeViolationKind::MissingWork)
    );
    let db = f.db();
    assert_eq!(
        db.query_row("SELECT count(*) FROM documents", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        MigrationRunner::default().verify(&f.ctx).unwrap().version,
        3
    );
}

#[test]
fn pm14_real_004_commit_error_reconciles_confirmed_v3() {
    let f = product(Environment::Production);
    let runner = MigrationRunner {
        hook: Some(|db, version, phase| {
            if version == 4 && phase == Phase::BeforeCommit {
                db.execute_batch(
                    "PRAGMA defer_foreign_keys=ON;
                INSERT INTO structure_templates(id,project_id,name,created_at,updated_at)
                VALUES('invalid','absent','Bad',1,1);",
                )
                .unwrap();
            }
            Ok(())
        }),
    };
    let error = runner.migrate(&f.ctx).unwrap_err();
    assert_eq!(error.code, ErrorCode::MigrationSqlFailed);
    assert!(error.detail.contains("reopening confirmed rollback"));
    assert_eq!(
        (error.last_confirmed_version, error.backup_version),
        (Some(3), Some(1))
    );
    assert_eq!(
        MigrationRunner::default().verify(&f.ctx).unwrap().version,
        3
    );
}

#[test]
fn pm12_active_typed_leaf_deletes_are_rejected_and_explicit_history_is_preserved() {
    let f = product(Environment::Production);
    let runner = MigrationRunner::default();
    let db = f.db();
    db.execute_batch(GRAPH).unwrap();
    db.execute_batch("INSERT INTO works(id,project_id,name,created_at,updated_at) VALUES('empty-work','test-project','Empty',1,1);
        INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at)
        VALUES('empty-node','w2','t','l','Empty',9,1,1);").unwrap();
    db.execute("INSERT INTO revisions(id,entity_type,entity_id,revision_number,checkpoint_type,snapshot_json,created_at)
        VALUES ('active-history','document','d2',1,'manual',?1,42),('soft-history','document','d4',1,'manual',?1,43)", [SNAPSHOT]).unwrap();
    assert_eq!(runner.migrate(&f.ctx).unwrap().to_version, 4);
    db.execute_batch("INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES('no-history','w3','No history',1,1);
        INSERT INTO projects VALUES('project-without-children','Empty',1,1,NULL);").unwrap();
    assert_eq!(
        db.pragma_query_value(None, "recursive_triggers", |row| row.get::<_, i64>(0))
            .unwrap(),
        1
    );
    require_constraint(&db,
        "INSERT OR REPLACE INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at)
         VALUES('replacement','w2','t','l','Replace',9,1,1)",
        "active registered StoryNode");
    db.execute_batch(
        "INSERT INTO documents(id,work_id,title,created_at,updated_at)
        VALUES('d2','w2','Updated',1,1) ON CONFLICT(id) DO UPDATE SET title=excluded.title;",
    )
    .unwrap();
    assert_eq!(
        db.query_row("SELECT title FROM documents WHERE id='d2'", [], |row| {
            row.get::<_, String>(0)
        })
        .unwrap(),
        "Updated"
    );
    for (sql, expected) in [
        (
            "DELETE FROM documents WHERE id='d2'",
            "active registered Document",
        ),
        (
            "DELETE FROM documents WHERE id='no-history'",
            "active registered Document",
        ),
        (
            "DELETE FROM works WHERE id='empty-work'",
            "active registered Work",
        ),
        (
            "DELETE FROM story_nodes WHERE id='empty-node'",
            "active registered StoryNode",
        ),
        (
            "DELETE FROM content_variants WHERE id='v2'",
            "active registered ContentVariant",
        ),
        (
            "DELETE FROM projects WHERE id='project-without-children'",
            "active registered Project",
        ),
    ] {
        require_constraint(&db, sql, expected);
    }

    db.execute_batch(
        "UPDATE revision_subjects SET lifecycle_state='archived'
        WHERE subject_type='document' AND subject_id='d1';",
    )
    .unwrap();
    require_constraint(&db, "DELETE FROM documents WHERE id='d1'", "FOREIGN KEY");
    db.execute_batch("UPDATE revision_subjects SET lifecycle_state='active' WHERE subject_type='document' AND subject_id='d1';
        UPDATE projects SET deleted_at=7 WHERE id='project-without-children';
        DELETE FROM projects WHERE id='project-without-children';
        DELETE FROM revision_subjects WHERE subject_type='project' AND subject_id='project-without-children';
        UPDATE documents SET deleted_at=44 WHERE id='d4';
        UPDATE revision_subjects SET lifecycle_state='archived' WHERE subject_type='document' AND subject_id='d2';
        DELETE FROM documents WHERE id='d2';").unwrap();
    let rows = db.prepare("SELECT r.id, r.snapshot_json, s.lifecycle_state, d.deleted_at
        FROM revisions r JOIN revision_subjects s ON s.subject_type=r.subject_type AND s.subject_id=r.subject_id
        LEFT JOIN documents d ON d.id=r.subject_id ORDER BY r.id").unwrap().query_map([], |row| {
        Ok((row.get::<_,String>(0)?, row.get::<_,String>(1)?, row.get::<_,String>(2)?,row.get::<_,Option<i64>>(3)?))
    }).unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap();
    assert_eq!(
        rows,
        vec![
            (
                "active-history".into(),
                SNAPSHOT.into(),
                "archived".into(),
                None
            ),
            (
                "soft-history".into(),
                SNAPSHOT.into(),
                "deleted".into(),
                Some(44)
            ),
        ]
    );
    assert_eq!(runner.verify(&f.ctx).unwrap().version, 4);
}

#[test]
fn pm10_v3_active_dangling_directory_has_record_id_even_without_history() {
    let f = product(Environment::Production);
    f.db().execute_batch(GRAPH).unwrap();
    let stop = MigrationRunner {
        hook: Some(|_, version, phase| {
            if version == 4 && phase == Phase::BeforeSql {
                return Err(MigrationError::new(
                    ErrorCode::MigrationSqlFailed,
                    "stop at v3 fixture",
                ));
            }
            Ok(())
        }),
    };
    assert_eq!(
        stop.migrate(&f.ctx).unwrap_err().last_confirmed_version,
        Some(3)
    );
    let db = f.db();
    db.execute_batch("DELETE FROM documents WHERE id='d2';")
        .unwrap();
    let before = fs::read(&f.ctx.database_path).unwrap();
    let error = MigrationRunner::default().migrate(&f.ctx).unwrap_err();
    assert_eq!(error.code, ErrorCode::DocumentWorkScopeInvalid);
    assert!(error.scope_violations.iter().any(|row| {
        row.entity == "revision_subject"
            && row.record_id.as_deref() == Some("d2")
            && row.kind == ScopeViolationKind::HistoricalSubject
    }));
    assert!(error.backup.is_none());
    assert_eq!(fs::read(&f.ctx.database_path).unwrap(), before);
}
