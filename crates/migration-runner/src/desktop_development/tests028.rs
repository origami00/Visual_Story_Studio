use super::tests::Fixture;
use super::*;

const ASSET: &str = "idx_board_items_asset_version";
const NODE: &str = "idx_board_items_story_node";
const BY_PIN: &str = "SELECT id FROM board_items
    WHERE asset_version_id='version' AND project_id=?1
      AND asset_id='aa893a15-764d-47d7-8d95-12dedaaacccf'
      AND deleted_at IS NULL AND asset_version_id IS NOT NULL ORDER BY id LIMIT 101";
const BY_NODE: &str = "SELECT id FROM board_items
    WHERE node_id='node' AND work_id='work' AND project_id=?1
      AND deleted_at IS NULL AND node_id IS NOT NULL ORDER BY id LIMIT 101";

fn populate(db: &Connection, project: &str) {
    // Synthetic data only. The unavailable test asset has no file on disk.
    db.execute_batch(&format!(
        "INSERT INTO works(id,project_id,name,created_at,updated_at) VALUES('work','{project}','月台',1,1);
         INSERT INTO structure_templates(id,project_id,name,created_at,updated_at)
           VALUES('template','{project}','整部',1,1);
         INSERT INTO structure_levels(id,template_id,level_index,level_name,created_at,updated_at)
           VALUES('level','template',0,'幕',1,1);
         UPDATE works SET structure_template_id='template' WHERE id='work';
         INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at)
           VALUES('node','work','template','level','离站',0,1,1);
         INSERT INTO assets(id,project_id,asset_type,file_name,relative_path,mime_type,file_size,hash,availability_status,created_at,updated_at)
           VALUES('aa893a15-764d-47d7-8d95-12dedaaacccf','{project}','image','合成.png','assets/sample.png','image/png',1,'{}','missing',1,1);
         INSERT INTO asset_library_items(asset_id,project_id,title,created_at,updated_at)
           SELECT id,project_id,'远景',1,1 FROM assets;
         INSERT INTO asset_library_versions(id,asset_id,project_id,file_asset_id,version_no,source_name,created_at)
           SELECT 'version',id,project_id,id,1,file_name,1 FROM assets;
         INSERT INTO visual_boards(id,project_id,work_id,title,board_type,settings_json,created_at,updated_at)
           VALUES('board','{project}','work','合成场景','storyboard','{{}}',1,1);
         WITH RECURSIVE numbers(n) AS (VALUES(0) UNION ALL SELECT n+1 FROM numbers WHERE n<299)
         INSERT INTO board_items(id,project_id,board_id,work_id,node_id,asset_id,asset_version_id,x,y,width,height,z_index,display_json,created_at,updated_at,deleted_at)
           SELECT printf('card-%03d',n),'{project}','board','work',
             CASE WHEN n IN (0,1,2) THEN 'node' END,
             CASE WHEN n IN (0,2,3) THEN 'aa893a15-764d-47d7-8d95-12dedaaacccf' END,
             CASE WHEN n IN (0,2,3) THEN 'version' END,
             n,n,160,100,n,json_object('caption',printf('分镜 %03d',n)),1,1,
             CASE WHEN n=2 THEN 1 END FROM numbers;",
         "0".repeat(64))).unwrap();
}

fn project_cards(db: &Connection, project: &str) -> Vec<String> {
    db.prepare(
        "SELECT json_array(id,project_id,board_id,work_id,node_id,asset_id,asset_version_id,
        x,y,width,height,z_index,display_json,created_at,updated_at,deleted_at)
        FROM board_items WHERE project_id=?1 ORDER BY id",
    )
    .unwrap()
    .query_map([project], |row| row.get(0))
    .unwrap()
    .collect::<rusqlite::Result<_>>()
    .unwrap()
}

fn indexes(db: &Connection) -> i64 {
    db.query_row(
        "SELECT COUNT(*) FROM sqlite_schema WHERE type='index' AND tbl_name='board_items'
        AND name IN (?1,?2)",
        [ASSET, NODE],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn interrupted_board_reverse_indexes_rollback_preserves_027_cards_and_retries() {
    let f = Fixture::new();
    let project = &f.ctx.project_id;
    let lock = paths::LockedProject::open(&f.ctx, false).unwrap();
    MigrationRunner::default()
        .migrate_at(&f.ctx, &lock.root, &lock.database, 27, || Ok(()), None)
        .unwrap();
    drop(lock);
    let cards = {
        let db = f.db();
        populate(&db, project);
        assert_eq!(indexes(&db), 0);
        project_cards(&db, project)
    };
    assert_eq!(cards.len(), 300);
    let runner = MigrationRunner {
        hook: Some(|db, version, phase| {
            if version == 28 && phase == crate::tests::Phase::BeforeCommit {
                assert_eq!(indexes(db), 2);
                assert!(
                    db.prepare("SELECT 1 FROM schema_migrations WHERE version=28")
                        .unwrap()
                        .exists([])
                        .unwrap()
                );
                return Err(invalid(
                    "synthetic interruption after registering board indexes",
                ));
            }
            Ok(())
        }),
    };
    let err = migrate_with_runner(&runner, &f.ctx, || Ok(()), None).unwrap_err();
    assert_eq!(
        (err.last_confirmed_version, err.backup_version),
        (Some(27), Some(27))
    );
    assert_eq!(verify(&f.ctx, || Ok(())).unwrap().version, 27);
    {
        let db = f.db();
        assert_eq!(indexes(&db), 0);
        assert!(
            !db.prepare("SELECT 1 FROM schema_migrations WHERE version=28")
                .unwrap()
                .exists([])
                .unwrap()
        );
        assert_eq!(project_cards(&db, project), cards);
    }
    let report = migrate(&f.ctx, || Ok(())).unwrap();
    assert_eq!(
        (report.from_version, report.to_version),
        (27, MAXIMUM_SCHEMA)
    );
    let original = Connection::open_with_flags(
        &report.backup.unwrap().backup_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    assert_eq!(indexes(&original), 0);
    assert_eq!(project_cards(&original, project), cards);
    let db = f.db();
    assert_eq!(indexes(&db), 2);
    assert_eq!(project_cards(&db, project), cards);
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
    assert_eq!(
        db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    for (sql, index, expected) in [
        (BY_PIN, ASSET, ["card-000", "card-003"]),
        (BY_NODE, NODE, ["card-000", "card-001"]),
    ] {
        let plan = db
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap()
            .query_map([project], |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<rusqlite::Result<Vec<String>>>()
            .unwrap()
            .join("\n");
        assert!(
            plan.contains(index) && plan.contains("SEARCH") && !plan.contains("TEMP B-TREE"),
            "{plan}"
        );
        let candidates = db
            .prepare(sql)
            .unwrap()
            .query_map([project], |r| r.get::<_, String>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<String>>>()
            .unwrap();
        assert_eq!(candidates, expected);
        assert!(!db.prepare(sql).unwrap().exists(["foreign"]).unwrap());
    }
    drop(db);
    assert!(migrate(&f.ctx, || Ok(())).unwrap().applied.is_empty());
    assert_eq!(project_cards(&f.db(), project), cards);
}
