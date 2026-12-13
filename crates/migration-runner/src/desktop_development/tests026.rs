use super::tests::Fixture;
use super::*;

#[test]
fn frozen_prompts_bind_all_optional_contexts_and_rollback_before_commit() {
    let f = Fixture::new();
    let lock = paths::LockedProject::open(&f.ctx, false).unwrap();
    MigrationRunner::default()
        .migrate_at(&f.ctx, &lock.root, &lock.database, 25, || Ok(()), None)
        .unwrap();
    drop(lock);
    let runner = MigrationRunner {
        hook: Some(|db, version, phase| {
            if version == 26 && phase == crate::tests::Phase::BeforeCommit {
                assert!(
                    db.prepare("SELECT selection_snapshot_json FROM prompt_tasks")
                        .is_ok()
                );
                assert!(
                    db.prepare("SELECT 1 FROM schema_migrations WHERE version=26")
                        .unwrap()
                        .exists([])
                        .unwrap()
                );
                return Err(invalid(
                    "synthetic interruption after registering prompt tasks",
                ));
            }
            Ok(())
        }),
    };
    let err = migrate_with_runner(&runner, &f.ctx, || Ok(()), None).unwrap_err();
    assert_eq!(
        (err.last_confirmed_version, err.backup_version),
        (Some(25), Some(25))
    );
    assert_eq!(verify(&f.ctx, || Ok(())).unwrap().version, 25);
    {
        let db = f.db();
        assert!(!db.prepare("SELECT 1 FROM sqlite_schema WHERE name IN ('prompt_tasks','idx_prompt_task_work','trg_prompt_task_frozen')").unwrap().exists([]).unwrap());
        assert!(
            !db.prepare("SELECT 1 FROM schema_migrations WHERE version=26")
                .unwrap()
                .exists([])
                .unwrap()
        );
    }
    let report = migrate(&f.ctx, || Ok(())).unwrap();
    assert_eq!(
        (report.from_version, report.to_version),
        (25, MAXIMUM_SCHEMA)
    );
    let db = f.db();
    db.execute_batch(
        "INSERT INTO projects(id,name,created_at,updated_at) VALUES('foreign','foreign',1,1);",
    )
    .unwrap();
    let project = &f.ctx.project_id;
    for (work, owner) in [
        ("a", project.as_str()),
        ("b", project.as_str()),
        ("x", "foreign"),
    ] {
        db.execute(
            "INSERT INTO works(id,project_id,name,created_at,updated_at) VALUES(?1,?2,?1,1,1)",
            [work, owner],
        )
        .unwrap();
        db.execute(
            "INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES(?1,?1,?1,1,1)",
            [work],
        )
        .unwrap();
    }
    db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES('t',?1,'acts',1,1)",[project]).unwrap();
    db.execute_batch(
       "INSERT INTO structure_levels(id,template_id,level_index,level_name,created_at,updated_at) VALUES('l','t',0,'act',1,1);
        UPDATE works SET structure_template_id='t' WHERE id='a';
        INSERT INTO story_nodes(id,work_id,template_id,level_id,title,created_at,updated_at) VALUES('n','a','t','l','first',1,1);"
    ).unwrap();
    let insert = |key: &str, work: Option<&str>, doc: Option<&str>, node: Option<&str>| {
        db.execute(
        "INSERT INTO prompt_tasks(id,project_id,work_id,document_id,node_id,selection_snapshot_json,task_type,prompt_text,created_at)
         VALUES(?1,?2,?3,?4,?5,'{}','review','review this',1)",
         rusqlite::params![key,project,work,doc,node])
    };
    insert("project", None, None, None).unwrap();
    insert("work", Some("b"), None, None).unwrap();
    insert("node", Some("a"), None, Some("n")).unwrap();
    insert("task", Some("a"), Some("a"), Some("n")).unwrap();
    assert!(insert("no-work", None, Some("a"), None).is_err());
    assert!(insert("cross", Some("x"), Some("x"), None).is_err());
    assert!(insert("wrong-document", Some("a"), Some("b"), None).is_err());
    assert!(insert("wrong-node", Some("b"), Some("b"), Some("n")).is_err());
    assert!(
        db.execute(
            "UPDATE prompt_tasks SET prompt_text='replace' WHERE id='task'",
            []
        )
        .is_err()
    );
    assert!(
        db.execute("DELETE FROM prompt_tasks WHERE id='task'", [])
            .is_err()
    );
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}
