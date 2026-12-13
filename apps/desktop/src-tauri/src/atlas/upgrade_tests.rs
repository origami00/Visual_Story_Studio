use super::{tests::geography, types::*, *};
use crate::{bootstrap, characters::tests::connect, manuscripts::Work, maps::tests::asset, save};
use rusqlite::{OpenFlags, TransactionBehavior};
use serde_json::{Value, json};
use vss_migration_runner::{ErrorCode, MigrationError, desktop_development};

const MIGRATION: &str = include_str!(
    "../../../../../crates/migration-runner/database/migrations/022_atlas_terrain.sql"
);

struct Session {
    project: String,
    actor: String,
    work: Work,
}

impl Session {
    fn request(&self, db: &Connection, edit: Edit) -> Request {
        Request {
            project_id: self.project.clone(),
            snapshot: load(db, &self.project).unwrap().snapshot,
            command_id: ids::new_id().unwrap(),
            work_id: self.work.id.clone(),
            edit,
        }
    }

    fn run(&self, db: &mut Connection, request: Request) -> Response {
        commit(
            db,
            &self.project,
            &self.actor,
            &self.work.document_id,
            request,
            |_, _, _| Ok(()),
        )
        .unwrap()
    }

    fn edit(&self, db: &mut Connection, edit: Edit) -> Response {
        let request = self.request(db, edit);
        self.run(db, request)
    }
}

fn rows(db: &Connection, query: &str) -> Vec<Vec<Value>> {
    let mut statement = db.prepare(query).unwrap();
    let count = statement.column_count();
    statement
        .query_map([], |r| {
            (0..count)
                .map(|i| match r.get_ref(i)? {
                    rusqlite::types::ValueRef::Null => Ok(Value::Null),
                    rusqlite::types::ValueRef::Integer(v) => Ok(json!(v)),
                    rusqlite::types::ValueRef::Text(v) => {
                        Ok(json!(std::str::from_utf8(v).unwrap()))
                    }
                    _ => panic!("unexpected storage type in atlas migration evidence"),
                })
                .collect()
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn evidence(db: &Connection) -> Vec<Vec<Vec<Value>>> {
    [
        "SELECT * FROM atlas_features ORDER BY id",
        "SELECT * FROM atlas_generations ORDER BY id",
        "SELECT * FROM revision_subjects WHERE subject_type='atlas_feature' ORDER BY subject_id",
        "SELECT id,subject_id,revision_number,parent_revision_id,snapshot_json,snapshot_hash,transaction_id
         FROM revisions WHERE subject_type='atlas_feature' ORDER BY id",
        "SELECT command_id,request_hash,result_json,session_id,operation_id,transaction_id FROM command_receipts ORDER BY command_id",
        "SELECT name,sql FROM sqlite_schema WHERE tbl_name='atlas_features'
         AND (type='trigger' OR (type='index' AND sql IS NOT NULL)) ORDER BY name",
    ].iter().map(|q|rows(db,q)).collect()
}

#[test]
fn populated_021_rebuild_rolls_back_mid_swap_then_upgrades_and_restores_original_history() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("project.sqlite3");
    let project = ids::new_id().unwrap();
    bootstrap::initialize(tmp.path(), &path, &project, "海岸升级").unwrap();
    let ctx = bootstrap::context(tmp.path(), &path, &project).unwrap();

    // Stop the real Runner on a committed 021 boundary, regardless of later migrations.
    let probe = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let stopped = desktop_development::migrate(&ctx, || {
        let version: i64 = probe
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        if version == 21 {
            return Err(MigrationError {
                code: ErrorCode::ProjectBusy,
                detail: "test pauses at 021".into(),
                scope_violations: vec![],
                backup: None,
                backup_version: None,
                last_confirmed_version: None,
            });
        }
        Ok(())
    });
    assert!(stopped.is_err());
    drop(probe);
    assert_eq!(
        desktop_development::verify(&ctx, || Ok(()))
            .unwrap()
            .version,
        21
    );
    let mut db = connect(&path);
    let actor = ids::new_id().unwrap();
    let work =
        save::create_work(&mut db, &project, &actor, "旧稿", &ids::new_id().unwrap()).unwrap();
    let s = Session {
        project,
        actor,
        work,
    };
    let image = asset(&db, &s.project, None);
    let map = ids::new_id().unwrap();
    db.execute(
        "INSERT INTO image_maps(id,project_id,asset_id,asset_version_id,name,created_at,updated_at)
        VALUES(?,?,?,?,'旧图',1,1)",
        params![map, s.project, image.asset_id, image.asset_version_id],
    )
    .unwrap();
    let atlas = s
        .edit(
            &mut db,
            Edit::CreateAtlas {
                map_id: map,
                name: "旧图册".into(),
            },
        )
        .receipt
        .record_id;
    let old_fields = geography("原岛", vec![[0.1, 0.1], [0.7, 0.1], [0.4, 0.8]]);
    let old_request = s.request(
        &db,
        Edit::SaveFeature {
            atlas_id: atlas.clone(),
            feature_id: None,
            fields: old_fields.clone(),
        },
    );
    let sealed = serde_json::to_vec(&old_request).unwrap();
    let original = s.run(&mut db, old_request);
    let island = original.receipt.record_id.clone();
    let version = original.data.history[0].id.clone();
    let mut renamed = old_fields.clone();
    renamed.name = "新岛名".into();
    s.edit(
        &mut db,
        Edit::SaveFeature {
            atlas_id: atlas.clone(),
            feature_id: Some(island.clone()),
            fields: renamed,
        },
    );
    let recipe = Recipe {
        seed: "old-021".into(),
        prefix: "旧版河网".into(),
        count: 2,
        feature_type: FeatureType::River,
    };
    let candidates = preview(
        &db,
        &s.project,
        GenerationRequest {
            project_id: s.project.clone(),
            snapshot: load(&db, &s.project).unwrap().snapshot,
            atlas_id: atlas.clone(),
            recipe: recipe.clone(),
        },
    )
    .unwrap();
    let generated = s.edit(
        &mut db,
        Edit::ConfirmGeneration {
            atlas_id: atlas.clone(),
            recipe,
            token: candidates.token,
        },
    );
    let archived = generated
        .data
        .features
        .iter()
        .find(|f| f.generation_id.is_some())
        .unwrap()
        .id
        .clone();
    s.edit(
        &mut db,
        Edit::ArchiveFeature {
            atlas_id: atlas.clone(),
            feature_id: archived.clone(),
            archived: true,
        },
    );
    let before = evidence(&db);
    assert_eq!(before[0].len(), 3);
    assert_eq!(before[1].len(), 1);
    assert_eq!(before[2].len(), 3);
    assert_eq!(before[3].len(), 5);
    assert_eq!(before[5].len(), 5);

    // Simulate loss of the connection after DROP and before the replacement is renamed.
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    assert_eq!(
        tx.pragma_query_value(None, "foreign_keys", |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    let (before_rename, _) = MIGRATION
        .split_once("ALTER TABLE atlas_features_v022 RENAME")
        .unwrap();
    tx.execute_batch(before_rename).unwrap();
    assert!(
        !tx.prepare("SELECT 1 FROM sqlite_schema WHERE name='atlas_features'")
            .unwrap()
            .exists([])
            .unwrap()
    );
    drop(tx);
    drop(db);
    let db = connect(&path);
    assert_eq!(evidence(&db), before);
    // Registration follows the DDL in the Runner's same SQLite transaction.
    db.execute_batch(
        "CREATE TRIGGER synthetic_stop_022 BEFORE INSERT ON schema_migrations
        WHEN NEW.version=22 BEGIN SELECT RAISE(ABORT,'synthetic interrupted registration'); END;",
    )
    .unwrap();
    drop(db);
    let rejected = desktop_development::migrate(&ctx, || Ok(())).unwrap_err();
    assert_eq!(rejected.last_confirmed_version, Some(21));
    let db = connect(&path);
    assert_eq!(evidence(&db), before);
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        21
    );
    assert!(
        !db.prepare("SELECT 1 FROM sqlite_schema WHERE name='atlas_features_v022'")
            .unwrap()
            .exists([])
            .unwrap()
    );
    db.execute_batch("DROP TRIGGER synthetic_stop_022").unwrap();
    drop(db);

    let report = desktop_development::migrate(&ctx, || Ok(())).unwrap();
    assert_eq!(report.from_version, 21);
    assert!(report.to_version >= 22);
    let backup = report.backup.unwrap();
    let prior =
        Connection::open_with_flags(backup.backup_path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(evidence(&prior), before);
    let mut db = connect(&path);
    assert_eq!(evidence(&db), before);
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
    let replay = s.run(&mut db, serde_json::from_slice(&sealed).unwrap());
    assert_eq!(json!(replay.receipt), json!(original.receipt));
    assert_eq!(evidence(&db), before);
    assert!(
        replay
            .data
            .features
            .iter()
            .any(|f| f.id == archived && f.archived && f.generation_id.is_some())
    );
    let restored = s.edit(
        &mut db,
        Edit::RestoreVersion {
            atlas_id: atlas.clone(),
            feature_id: island.clone(),
            version_id: version,
        },
    );
    assert!(
        restored
            .data
            .features
            .iter()
            .any(|f| f.id == island && f.revision == 3 && f.fields.name == "原岛")
    );
    for (kind, vertices) in [
        (FeatureType::Terrain, vec![[0., 0.], [0.8, 0.], [0.4, 0.6]]),
        (FeatureType::Boundary, vec![[0.1, 0.2], [0.9, 0.2]]),
    ] {
        let mut fields = geography(kind.name(), vertices);
        fields.feature_type = kind;
        let created = s.edit(
            &mut db,
            Edit::SaveFeature {
                atlas_id: atlas.clone(),
                feature_id: None,
                fields,
            },
        );
        let checked = connect(&path);
        assert!(
            load(&checked, &s.project)
                .unwrap()
                .features
                .iter()
                .any(|f| f.id == created.receipt.record_id && f.fields.feature_type == kind)
        );
    }
}
