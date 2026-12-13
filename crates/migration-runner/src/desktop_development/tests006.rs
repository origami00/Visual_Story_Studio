use super::tests::Fixture;
use super::*;

#[test]
fn failure_after_005_commit_retries_from_verified_005_with_a_distinct_backup() {
    let fixture = Fixture::new();
    let runner = MigrationRunner {
        hook: Some(|_, version, phase| {
            if version == 6 && phase == crate::tests::Phase::BeforeChecks {
                return Err(invalid("synthetic 006 failure"));
            }
            Ok(())
        }),
    };
    let error = migrate_with_runner(&runner, &fixture.ctx, || Ok(()), None).unwrap_err();
    assert_eq!(error.last_confirmed_version, Some(5));
    assert_eq!(error.backup_version, Some(4));
    let old = error.backup.unwrap();
    let old_bytes = fs::read(&old.backup_path).unwrap();
    let old_manifest = fs::read(&old.manifest_path).unwrap();
    assert_eq!(verify(&fixture.ctx, || Ok(())).unwrap().version, 5);
    let retried = migrate(&fixture.ctx, || Ok(())).unwrap();
    assert_eq!((retried.from_version, retried.to_version), (5, 6));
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
    assert_eq!(verify(&fixture.ctx, || Ok(())).unwrap().version, 6);
}

#[test]
fn candidate_backup_restore_matrix_preserves_004_005_006_and_stable_restore_ceiling() {
    let fixture = Fixture::new();
    let scratch = tempfile::tempdir().unwrap();
    let before4 =
        backup::create_desktop(&fixture.ctx.project_root, &fixture.db(), &fixture.ctx, 4).unwrap();
    {
        let locked = paths::LockedProject::open(&fixture.ctx, false).unwrap();
        MigrationRunner::default()
            .migrate_at(
                &fixture.ctx,
                &locked.root,
                &locked.database,
                5,
                || Ok(()),
                None,
            )
            .unwrap();
    }
    let before5 =
        backup::create_desktop(&fixture.ctx.project_root, &fixture.db(), &fixture.ctx, 5).unwrap();
    migrate(&fixture.ctx, || Ok(())).unwrap();
    let before6 =
        backup::create_desktop(&fixture.ctx.project_root, &fixture.db(), &fixture.ctx, 6).unwrap();
    for (version, pair) in [(4, before4), (5, before5), (6, before6)] {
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
