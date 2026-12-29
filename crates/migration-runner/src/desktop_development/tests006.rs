use super::tests::Fixture;
use super::*;

#[test]
fn failure_after_005_commit_retries_from_verified_005_with_a_distinct_backup() {
    let fixture = Fixture::new();
    let prepared = prepare_upgrade(&fixture.ctx, "原始项目", || Ok(())).unwrap();
    let runner = MigrationRunner {
        hook: Some(|_, version, phase| {
            if version == 6 && phase == crate::tests::Phase::BeforeChecks {
                return Err(invalid("synthetic 006 failure"));
            }
            Ok(())
        }),
    };
    let error = migrate_with_runner(
        &runner,
        &fixture.ctx,
        || Ok(()),
        Some((prepared.version, &prepared.sha256)),
    )
    .unwrap_err();
    assert_eq!(error.last_confirmed_version, Some(5));
    assert_eq!(error.backup_version, Some(4));
    let old = error.backup.unwrap();
    let old_bytes = fs::read(&old.backup_path).unwrap();
    let old_manifest = fs::read(&old.manifest_path).unwrap();
    assert_eq!(verify(&fixture.ctx, || Ok(())).unwrap().version, 5);
    let stale =
        migrate_confirmed(&fixture.ctx, prepared.version, &prepared.sha256, || Ok(())).unwrap_err();
    assert_eq!(stale.code, ErrorCode::DatabaseIdentityMismatch);
    assert!(stale.backup.is_none());
    let pending = prepare_upgrade(&fixture.ctx, "原始项目", || Ok(())).unwrap();
    assert_eq!(pending.version, 5);
    let retried =
        migrate_confirmed(&fixture.ctx, pending.version, &pending.sha256, || Ok(())).unwrap();
    assert_eq!(
        (retried.from_version, retried.to_version),
        (5, MAXIMUM_SCHEMA)
    );
    let fresh = retried.backup.unwrap();
    assert_ne!(fresh.backup_path, old.backup_path);
    assert_eq!(fs::read(&old.backup_path).unwrap(), old_bytes);
    assert_eq!(fs::read(&old.manifest_path).unwrap(), old_manifest);
    let prior =
        Connection::open_with_flags(&fresh.backup_path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(
        prior
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        5
    );
    assert_eq!(
        verify(&fixture.ctx, || Ok(())).unwrap().version,
        MAXIMUM_SCHEMA
    );
}

fn advance_to(fixture: &Fixture, version: i64) {
    if version > 4 {
        let locked = paths::LockedProject::open(&fixture.ctx, false).unwrap();
        MigrationRunner::default()
            .migrate_at(
                &fixture.ctx,
                &locked.root,
                &locked.database,
                version,
                || Ok(()),
                None,
            )
            .unwrap();
    }
}

// The ordinary matrix walks one database forward by one version at a time.
// Each explicit run below uses a new source and exercises the entire remaining
// migration chain under one confirmation, including the actual backup it took.
#[test]
#[ignore = "explicit all-source Development upgrade and offline restore rehearsal"]
fn source_to_current_upgrade_and_offline_restore_matrix() {
    for version in 4..MAXIMUM_SCHEMA {
        let fixture = Fixture::new();
        advance_to(&fixture, version);
        let ctx = &fixture.ctx;
        let backups = ctx.project_root.join("backups/pre-migration");
        let count = || fs::read_dir(&backups).unwrap().count();
        let initial = count();
        let before = fixture.bytes();
        let source = prepare_upgrade(ctx, "原始项目", || Ok(())).unwrap();
        assert_eq!(source.version, version);
        assert_eq!(source.sha256, lineage::sha256(&before));
        assert_eq!(source.bytes, before.len() as u64);
        assert_eq!(count(), initial);

        let upgraded = migrate_confirmed(ctx, version, &source.sha256, || Ok(())).unwrap();
        assert_eq!(upgraded.from_version, version);
        assert_eq!(upgraded.to_version, MAXIMUM_SCHEMA);
        assert_eq!(upgraded.applied.len(), (MAXIMUM_SCHEMA - version) as usize);
        assert_eq!(count(), initial + 1);
        assert_eq!(verify(ctx, || Ok(())).unwrap().version, MAXIMUM_SCHEMA);
        let after = fixture.bytes();
        assert!(prepare_upgrade(ctx, "原始项目", || Ok(())).is_err());
        assert!(migrate_confirmed(ctx, version, &source.sha256, || Ok(())).is_err());
        assert_eq!(fixture.bytes(), after);
        assert_eq!(count(), initial + 1);

        let pair = upgraded.backup.unwrap();
        let offline = tempfile::tempdir().unwrap();
        let target = offline.path().join("restored.sqlite3");
        restore_backup(ctx, &pair, &target, || Ok(())).unwrap();
        let db = Connection::open_with_flags(&target, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        verify_snapshot(&db, ctx, version).unwrap();
        assert_eq!(
            fs::read(&target).unwrap(),
            fs::read(&pair.backup_path).unwrap()
        );
        assert_eq!(fixture.bytes(), after);
        eprintln!(
            "Verified {version:03} to {MAXIMUM_SCHEMA:03} and offline restore to {version:03}"
        );
    }
}

#[test]
fn candidate_backup_restore_matrix_preserves_each_source_and_stable_restore_ceiling() {
    let fixture = Fixture::new();
    let scratch = tempfile::tempdir().unwrap();
    for version in 4..=MAXIMUM_SCHEMA {
        advance_to(&fixture, version);
        let original = fixture.bytes();
        let source = prepare_upgrade(&fixture.ctx, "原始项目", || Ok(()));
        if version < MAXIMUM_SCHEMA {
            let source = source.unwrap();
            assert_eq!(source.version, version);
            assert_eq!(source.bytes, original.len() as u64);
            assert_eq!(source.sha256, lineage::sha256(&original));
        } else {
            assert!(source.is_err(), "already current");
        }
        assert_eq!(fixture.bytes(), original);
        let pair = backup::create_desktop(
            &fixture.ctx.project_root,
            &fixture.db(),
            &fixture.ctx,
            version,
        )
        .unwrap();
        let before = fs::read(&pair.backup_path).unwrap();
        let target = scratch.path().join(format!("schema-{version}.sqlite"));
        if version == 4 {
            RestoreService
                .restore(&fixture.ctx, &pair, &target)
                .unwrap();
        } else {
            assert!(
                RestoreService
                    .restore(&fixture.ctx, &pair, &target)
                    .is_err()
            );
            assert!(!target.exists());
            restore_backup(&fixture.ctx, &pair, &target, || Ok(())).unwrap();
        }
        assert_eq!(fs::read(&target).unwrap(), before);
        assert_eq!(fs::read(&pair.backup_path).unwrap(), before);
        assert!(restore_backup(&fixture.ctx, &pair, &target, || Ok(())).is_err());
        let db = Connection::open_with_flags(&target, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(
            db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .unwrap(),
            version
        );
    }
}

#[test]
fn existing_nodes_need_explicit_template_mapping_before_any_upgrade() {
    let fixture = Fixture::new();
    let db = fixture.db();
    db.execute("INSERT INTO works(id,project_id,name,created_at,updated_at) VALUES('work',?1,'已有骨架',1,1)",[&fixture.ctx.project_id]).unwrap();
    db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES('template',?1,'模板',1,1)",[&fixture.ctx.project_id]).unwrap();
    db.execute_batch("INSERT INTO structure_levels(id,template_id,level_index,level_name,created_at,updated_at) VALUES('level','template',0,'章',1,1);
        INSERT INTO story_nodes(id,work_id,template_id,level_id,title,created_at,updated_at) VALUES('node','work','template','level','已有节点',1,1);").unwrap();
    drop(db);
    let before = fixture.bytes();
    assert_eq!(
        prepare_upgrade(&fixture.ctx, "原始项目", || Ok(()))
            .unwrap_err()
            .code,
        ErrorCode::DocumentWorkScopeInvalid
    );
    let error = migrate(&fixture.ctx, || Ok(())).unwrap_err();
    assert_eq!(error.code, ErrorCode::DocumentWorkScopeInvalid);
    assert_eq!(error.scope_violations[0].record_id.as_deref(), Some("node"));
    assert!(error.backup.is_none());
    assert_eq!(fixture.bytes(), before);
    assert_eq!(verify(&fixture.ctx, || Ok(())).unwrap().version, 4);
}

#[test]
fn metadata_migration_preserves_work_and_validates_archived_lifecycle_and_foreign_keys() {
    let fixture = Fixture::new();
    fixture.db().execute("INSERT INTO works(id,project_id,name,created_at,updated_at) VALUES('work',?1,'原始作品',1,1)",[&fixture.ctx.project_id]).unwrap();
    migrate(&fixture.ctx, || Ok(())).unwrap();
    let db = fixture.db();
    let row: (String, String, i64, Option<i64>) = db
        .query_row(
            "SELECT name,description,revision,archived_at FROM works WHERE id='work'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(row, ("原始作品".into(), "".into(), 1, None));
    let triggers: i64 = db.query_row("SELECT count(*) FROM sqlite_schema WHERE type='trigger' AND name IN ('trg_work_template_insert','trg_work_template_update','trg_template_preserve_work_scope','trg_node_bound_template_insert','trg_node_bound_template_update','trg_revision_subject_work_insert','trg_revision_subject_work_lifecycle')",[],|r|r.get(0)).unwrap();
    assert_eq!(triggers, 7);
    db.execute_batch("UPDATE works SET archived_at=2,updated_at=2 WHERE id='work'")
        .unwrap();
    assert_eq!(db.query_row("SELECT lifecycle_state FROM revision_subjects WHERE subject_type='work' AND subject_id='work'",[],|r|r.get::<_,String>(0)).unwrap(),"archived");
    drop(db);
    verify(&fixture.ctx, || Ok(())).unwrap();
    let db = fixture.db();
    db.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
    db.execute("INSERT INTO assets(id,project_id,asset_type,file_name,relative_path,mime_type,file_size,hash,availability_status,created_at,updated_at) VALUES('aa893a15-764d-47d7-8d95-12dedaaacccf','foreign','image','x','assets/x','image/png',1,?1,'available',1,1)",["0".repeat(64)]).unwrap();
    drop(db);
    assert_eq!(
        verify(&fixture.ctx, || Ok(())).unwrap_err().code,
        ErrorCode::MigrationFkCheckFailed
    );
}

#[cfg(feature = "desktop-development-story")]
#[test]
fn typed_story_subjects_must_match_the_fact_and_its_lifecycle() {
    let f = Fixture::new();
    migrate(&f.ctx, || Ok(())).unwrap();
    let db = Connection::open(&f.ctx.database_path).unwrap();
    db.execute(
        "INSERT INTO story_events(id,project_id,title,event_category,created_at,updated_at)
        VALUES('sample-event',?1,'合成事件','转折',1,1)",
        [&f.ctx.project_id],
    )
    .unwrap();
    db.execute(
        "INSERT INTO characters(id,project_id,name,character_type,status,created_at,updated_at)
        VALUES('sample-character',?1,'合成人物','人物','archived',1,1)",
        [&f.ctx.project_id],
    )
    .unwrap();
    verify_snapshot(&db, &f.ctx, MAXIMUM_SCHEMA).unwrap();
    for (id, state) in [("sample-event", "archived"), ("sample-character", "active")] {
        let tx = db.unchecked_transaction().unwrap();
        tx.execute(
            "UPDATE revision_subjects SET lifecycle_state=?1 WHERE subject_id=?2",
            [state, id],
        )
        .unwrap();
        let err = verify_snapshot(&tx, &f.ctx, MAXIMUM_SCHEMA).unwrap_err();
        assert_eq!(err.code, ErrorCode::DocumentWorkScopeInvalid);
        assert!(
            err.scope_violations
                .iter()
                .any(|v| v.record_id.as_deref() == Some(id))
        );
        tx.rollback().unwrap();
    }
    db.execute("INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
        VALUES('story_event','missing',?1,'active',2,2)", [&f.ctx.project_id]).unwrap();
    assert_eq!(
        verify_snapshot(&db, &f.ctx, MAXIMUM_SCHEMA)
            .unwrap_err()
            .code,
        ErrorCode::DocumentWorkScopeInvalid
    );
}

#[cfg(feature = "desktop-development-story")]
#[test]
fn atlas_022_before_commit_failure_restores_021_schema_and_retries_registration() {
    let fixture = Fixture::new();
    let locked = paths::LockedProject::open(&fixture.ctx, false).unwrap();
    MigrationRunner::default()
        .migrate_at(
            &fixture.ctx,
            &locked.root,
            &locked.database,
            21,
            || Ok(()),
            None,
        )
        .unwrap();
    drop(locked);
    let schema = |db: &Connection| {
        db.query_row(
            "SELECT sql FROM sqlite_schema WHERE type='table' AND name='atlas_features'",
            [],
            |r| r.get::<_, String>(0),
        )
        .unwrap()
    };
    let before = schema(&fixture.db());
    let interrupted = MigrationRunner {
        hook: Some(|db, version, phase| {
            if version == 22 && phase == crate::tests::Phase::BeforeCommit {
                assert_eq!(
                    db.pragma_query_value(None, "foreign_keys", |r| r.get::<_, i64>(0))
                        .unwrap(),
                    1
                );
                assert_eq!(
                    db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                        .unwrap(),
                    22
                );
                assert!(
                    db.prepare(
                        "SELECT 1 FROM sqlite_schema WHERE name='atlas_features'
              AND instr(sql,'atlas_feature_type')>0"
                    )
                    .unwrap()
                    .exists([])
                    .unwrap()
                );
                return Err(invalid("synthetic interruption after 022 registration"));
            }
            Ok(())
        }),
    };
    let failure = migrate_with_runner(&interrupted, &fixture.ctx, || Ok(()), None).unwrap_err();
    assert_eq!(failure.last_confirmed_version, Some(21));
    assert_eq!(failure.backup_version, Some(21));
    assert_eq!(verify(&fixture.ctx, || Ok(())).unwrap().version, 21);
    assert_eq!(schema(&fixture.db()), before);
    assert!(
        !fixture
            .db()
            .prepare("SELECT 1 FROM schema_migrations WHERE version=22")
            .unwrap()
            .exists([])
            .unwrap()
    );
    let retried = migrate(&fixture.ctx, || Ok(())).unwrap();
    assert_eq!(
        (retried.from_version, retried.to_version),
        (21, MAXIMUM_SCHEMA)
    );
    assert_ne!(schema(&fixture.db()), before);
}

#[cfg(feature = "desktop-development-story")]
#[test]
fn typed_asset_links_leave_no_partial_tables_or_receipt_when_023_is_interrupted() {
    let f = Fixture::new();
    let locked = paths::LockedProject::open(&f.ctx, false).unwrap();
    MigrationRunner::default()
        .migrate_at(&f.ctx, &locked.root, &locked.database, 22, || Ok(()), None)
        .unwrap();
    drop(locked);
    let runner = MigrationRunner {
        hook: Some(|db, version, phase| {
            if version == 23 && phase == crate::tests::Phase::BeforeCommit {
                assert!(
                    db.prepare("SELECT version_id,target_revision FROM asset_character_links")
                        .is_ok()
                );
                assert!(
                    db.prepare("SELECT 1 FROM schema_migrations WHERE version=23")
                        .unwrap()
                        .exists([])
                        .unwrap()
                );
                return Err(invalid(
                    "synthetic interruption after asset-link registration",
                ));
            }
            Ok(())
        }),
    };
    let failure = migrate_with_runner(&runner, &f.ctx, || Ok(()), None).unwrap_err();
    assert_eq!(failure.last_confirmed_version, Some(22));
    assert_eq!(failure.backup_version, Some(22));
    assert_eq!(verify(&f.ctx, || Ok(())).unwrap().version, 22);
    assert!(
        !f.db()
            .prepare("SELECT 1 FROM schema_migrations WHERE version=23")
            .unwrap()
            .exists([])
            .unwrap()
    );
    for name in [
        "asset_story_node_links",
        "asset_story_event_links",
        "asset_character_links",
        "asset_lore_entity_links",
        "asset_board_item_links",
    ] {
        assert!(
            !f.db()
                .prepare("SELECT 1 FROM sqlite_schema WHERE name=?1")
                .unwrap()
                .exists([name])
                .unwrap()
        );
    }
    let retried = migrate(&f.ctx, || Ok(())).unwrap();
    assert_eq!(
        (retried.from_version, retried.to_version),
        (22, MAXIMUM_SCHEMA)
    );
    assert!(
        f.db()
            .prepare("SELECT node_id,version_id FROM asset_story_node_links")
            .is_ok()
    );
    assert!(
        !f.db()
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}

#[cfg(feature = "desktop-development-story")]
#[test]
fn typed_marker_links_leave_no_partial_tables_or_receipt_when_024_is_interrupted() {
    let f = Fixture::new();
    let locked = paths::LockedProject::open(&f.ctx, false).unwrap();
    MigrationRunner::default()
        .migrate_at(&f.ctx, &locked.root, &locked.database, 23, || Ok(()), None)
        .unwrap();
    drop(locked);
    let runner = MigrationRunner {
        hook: Some(|db, version, phase| {
            if version == 24 && phase == crate::tests::Phase::BeforeCommit {
                assert!(
                    db.prepare("SELECT map_id,target_revision FROM image_marker_character_links")
                        .is_ok()
                );
                assert!(
                    db.prepare("SELECT 1 FROM schema_migrations WHERE version=24")
                        .unwrap()
                        .exists([])
                        .unwrap()
                );
                return Err(invalid(
                    "synthetic interruption after map marker link registration",
                ));
            }
            Ok(())
        }),
    };
    let failure = migrate_with_runner(&runner, &f.ctx, || Ok(()), None).unwrap_err();
    assert_eq!(failure.last_confirmed_version, Some(23));
    assert_eq!(failure.backup_version, Some(23));
    assert_eq!(verify(&f.ctx, || Ok(())).unwrap().version, 23);
    assert!(
        !f.db()
            .prepare("SELECT 1 FROM schema_migrations WHERE version=24")
            .unwrap()
            .exists([])
            .unwrap()
    );
    for name in [
        "image_marker_story_node_links",
        "image_marker_story_event_links",
        "image_marker_character_links",
    ] {
        assert!(
            !f.db()
                .prepare("SELECT 1 FROM sqlite_schema WHERE name=?1")
                .unwrap()
                .exists([name])
                .unwrap()
        );
    }
    let retried = migrate(&f.ctx, || Ok(())).unwrap();
    assert_eq!(
        (retried.from_version, retried.to_version),
        (23, MAXIMUM_SCHEMA)
    );
    assert!(
        f.db()
            .prepare("SELECT node_id,map_id FROM image_marker_story_node_links")
            .is_ok()
    );
    assert!(
        !f.db()
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}
