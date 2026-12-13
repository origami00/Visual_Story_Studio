use super::tests::Fixture;
use super::*;

#[test]
fn interrupted_relationship_migration_preserves_024_and_retry_enforces_work_identity() {
    let f = Fixture::new();
    let lock = paths::LockedProject::open(&f.ctx, false).unwrap();
    MigrationRunner::default()
        .migrate_at(&f.ctx, &lock.root, &lock.database, 24, || Ok(()), None)
        .unwrap();
    drop(lock);
    let runner = MigrationRunner {
        hook: Some(|db, v, phase| {
            if v == 25 && phase == crate::tests::Phase::BeforeCommit {
                assert!(
                    db.prepare("SELECT source_work_id,target_work_id FROM work_relations")
                        .is_ok()
                );
                assert!(
                    db.prepare("SELECT 1 FROM schema_migrations WHERE version=25")
                        .unwrap()
                        .exists([])
                        .unwrap()
                );
                return Err(invalid("interrupt after registering D01 relationships"));
            }
            Ok(())
        }),
    };
    let err = migrate_with_runner(&runner, &f.ctx, || Ok(()), None).unwrap_err();
    assert_eq!(
        (err.last_confirmed_version, err.backup_version),
        (Some(24), Some(24))
    );
    assert_eq!(verify(&f.ctx, || Ok(())).unwrap().version, 24);
    let db = f.db();
    assert!(!db.prepare("SELECT 1 FROM sqlite_schema WHERE name IN ('work_relations','uq_work_relation_active','trg_work_relation_identity')").unwrap().exists([]).unwrap());
    assert!(
        !db.prepare("SELECT 1 FROM schema_migrations WHERE version=25")
            .unwrap()
            .exists([])
            .unwrap()
    );
    drop(db);
    let report = migrate(&f.ctx, || Ok(())).unwrap();
    assert_eq!(
        (report.from_version, report.to_version),
        (24, MAXIMUM_SCHEMA)
    );
    let db = f.db();
    db.execute_batch("INSERT INTO projects(id,name,created_at,updated_at) VALUES('x','other',1,1)")
        .unwrap();
    for (key, owner) in [
        ("a", f.ctx.project_id.as_str()),
        ("b", f.ctx.project_id.as_str()),
        ("c", "x"),
    ] {
        db.execute(
            "INSERT INTO works(id,project_id,name,created_at,updated_at) VALUES(?1,?2,?1,1,1)",
            [key, owner],
        )
        .unwrap();
    }
    let add = |key: &str, source: &str, target: &str| {
        db.execute(
        "INSERT INTO work_relations(id,project_id,source_work_id,target_work_id,relation_type,created_at,updated_at)
         VALUES(?1,?2,?3,?4,'related',1,1)",[key,&f.ctx.project_id,source,target])
    };
    assert!(add("self", "a", "a").is_err());
    assert!(add("foreign", "a", "c").is_err());
    add("ab", "a", "b").unwrap();
    assert!(add("dup", "a", "b").is_err());
    add("ba", "b", "a").unwrap();
    assert!(db.execute("UPDATE work_relations SET source_work_id='b', target_work_id='a',relation_type='other',revision=2,updated_at=2 WHERE id='ab'",[]).is_err());
    db.execute(
        "UPDATE work_relations SET revision=2,updated_at=2,deleted_at=2 WHERE id='ab'",
        [],
    )
    .unwrap();
    add("new-ab", "a", "b").unwrap();
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM works", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        3
    );
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}
