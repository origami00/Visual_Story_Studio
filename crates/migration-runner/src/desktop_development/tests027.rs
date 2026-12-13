use super::tests::Fixture;
use super::*;

#[test]
fn project_workspace_uniqueness_scope_and_layout_rollback() {
    let f = Fixture::new();
    let lock = paths::LockedProject::open(&f.ctx, false).unwrap();
    MigrationRunner::default()
        .migrate_at(&f.ctx, &lock.root, &lock.database, 26, || Ok(()), None)
        .unwrap();
    drop(lock);
    let runner = MigrationRunner {
        hook: Some(|db, version, phase| {
            if version == 27 && phase == crate::tests::Phase::BeforeCommit {
                assert!(db.prepare("SELECT * FROM workspace_layouts").is_ok());
                assert!(
                    db.prepare("SELECT 1 FROM schema_migrations WHERE version=27")
                        .unwrap()
                        .exists([])
                        .unwrap()
                );
                return Err(invalid(
                    "synthetic interruption after registering workspace layouts",
                ));
            }
            Ok(())
        }),
    };
    let err = migrate_with_runner(&runner, &f.ctx, || Ok(()), None).unwrap_err();
    assert_eq!(
        (err.last_confirmed_version, err.backup_version),
        (Some(26), Some(26))
    );
    assert_eq!(verify(&f.ctx, || Ok(())).unwrap().version, 26);
    {
        let db = f.db();
        assert!(!db.prepare("SELECT 1 FROM sqlite_schema WHERE name IN ('workspaces','workspace_layouts','uq_workspace_layout_active','trg_workspace_layout_frozen')").unwrap().exists([]).unwrap());
        assert!(
            !db.prepare("SELECT 1 FROM schema_migrations WHERE version=27")
                .unwrap()
                .exists([])
                .unwrap()
        );
    }
    let report = migrate(&f.ctx, || Ok(())).unwrap();
    assert_eq!(
        (report.from_version, report.to_version),
        (26, MAXIMUM_SCHEMA)
    );
    let db = f.db();
    let project = f.ctx.project_id.as_str();
    let create = |id: &str, scope: &str, owner: Option<&str>, default: i64| {
        db.execute(
            "INSERT INTO workspaces(id,name,scope,project_id,is_default,created_at,updated_at)
       VALUES(?1,?1,?2,?3,?4,1,1)",
            rusqlite::params![id, scope, owner, default],
        )
    };
    assert!(create("wrong", "global", Some(project), 1).is_err());
    assert!(create("foreign", "project", Some("other"), 1).is_err());
    assert!(create("missing", "project", None, 1).is_err());
    create("global", "global", None, 1).unwrap();
    assert!(create("other-global", "global", None, 1).is_err());
    create("team", "project", Some(project), 1).unwrap();
    assert!(create("other", "project", Some(project), 1).is_err());
    create("other", "project", Some(project), 0).unwrap();
    let insert = |id: &str, parent: &str, body: &str, active: i64| {
        db.execute(
        "INSERT INTO workspace_layouts(id,workspace_id,layout_name,layout_json,layout_schema_version,screen_profile,is_active,created_at,updated_at)
        VALUES(?1,?2,?1,?3,1,'adaptive',?4,1,1)",rusqlite::params![id,parent,body,active])
    };
    assert!(insert("bad", "team", "[]", 1).is_err());
    assert!(insert("orphan", "absent", "{}", 1).is_err());
    insert("first", "team", "{}", 1).unwrap();
    insert("second", "other", "{}", 1).unwrap();
    assert!(insert("third", "team", "{}", 1).is_err());
    insert("third", "team", "{}", 0).unwrap();
    assert!(db.execute("UPDATE workspaces SET scope='global',project_id=NULL,updated_at=2,revision=2 WHERE id='other'",[]).is_err());
    assert!(db.execute("UPDATE workspace_layouts SET layout_json='{\"tree\":{}}',updated_at=2,revision=2 WHERE id='first'",[]).is_err());
    assert!(db.execute("UPDATE workspace_layouts SET workspace_id='other',updated_at=2,revision=2 WHERE id='third'",[]).is_err());
    db.execute_batch(
        "UPDATE workspace_layouts SET is_active=0,updated_at=2,revision=2 WHERE id='first';
        UPDATE workspace_layouts SET is_active=1,updated_at=2,revision=2 WHERE id='third';",
    )
    .unwrap();
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}
