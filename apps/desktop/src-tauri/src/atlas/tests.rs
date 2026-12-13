use super::*;
use crate::{
    characters::tests::{Fixture, connect},
    maps::tests::{asset, map_fixture},
};
use types::{FeatureType, Fields, Recipe};

fn fixture() -> (Fixture, Connection, String) {
    let (f, db) = map_fixture();
    let current: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    if current < 20 {
        let tx = db.unchecked_transaction().unwrap();
        tx.execute_batch(include_str!(
            "../../../../../crates/migration-runner/database/migrations/020_atlas_geography.sql"
        ))
        .unwrap();
        assert!(
            !tx.prepare("PRAGMA foreign_key_check")
                .unwrap()
                .exists([])
                .unwrap()
        );
        tx.pragma_update(None, "user_version", 20).unwrap();
        tx.commit().unwrap();
    }
    let image = asset(&db, &f.project, None);
    let source = ids::new_id().unwrap();
    db.execute(
        "INSERT INTO image_maps(id,project_id,asset_id,asset_version_id,name,created_at,updated_at)
        VALUES(?1,?2,?3,?4,'地图原稿',1,1)",
        params![source, f.project, image.asset_id, image.asset_version_id],
    )
    .unwrap();
    (f, db, source)
}
fn request(f: &Fixture, data: &Data, edit: Edit) -> Request {
    Request {
        project_id: f.project.clone(),
        snapshot: data.snapshot.clone(),
        work_id: f.primary.id.clone(),
        command_id: ids::new_id().unwrap(),
        edit,
    }
}
fn execute(f: &Fixture, db: &mut Connection, data: &Data, edit: Edit) -> Result<Response, String> {
    let request = request(f, data, edit);
    let frame = image_for_new_atlas(db, &f.project, &request);
    commit(
        db,
        &f.project,
        &f.actor,
        &f.primary.document_id,
        request,
        frame,
    )
}
fn geography(label: &str, vertices: Vec<[f64; 2]>) -> Fields {
    Fields {
        name: label.into(),
        description: "合成测试".into(),
        feature_type: FeatureType::Island,
        vertices,
        lore_entity_id: None,
    }
}
fn base(f: &Fixture, db: &mut Connection, source: &str) -> Response {
    let empty = load(db, &f.project).unwrap();
    execute(
        f,
        db,
        &empty,
        Edit::CreateAtlas {
            map_id: source.into(),
            name: "海图".into(),
        },
    )
    .unwrap()
}

#[test]
fn advanced_geometry_reopens_and_restores_verified_history_on_its_original_frame() {
    let (f, mut db, source) = fixture();
    let atlas = base(&f, &mut db, &source);
    let id = &atlas.receipt.record_id;
    let shape = vec![[0.1, 0.1], [0.5, 0.1], [0.3, 0.6]];
    let created = execute(
        &f,
        &mut db,
        &atlas.data,
        Edit::SaveFeature {
            atlas_id: id.clone(),
            feature_id: None,
            fields: geography("虚构岛", shape.clone()),
        },
    )
    .unwrap();
    let feature = &created.receipt.record_id;
    let original_version = &created.data.history[0].id;
    let edited = execute(
        &f,
        &mut db,
        &created.data,
        Edit::SaveFeature {
            atlas_id: id.clone(),
            feature_id: Some(feature.clone()),
            fields: geography("修订岛", vec![[0.2, 0.2], [0.5, 0.2], [0.35, 0.7]]),
        },
    )
    .unwrap();
    assert_eq!(edited.data.features[0].revision, 2);
    let wrong = execute(
        &f,
        &mut db,
        &edited.data,
        Edit::RestoreVersion {
            atlas_id: id.clone(),
            feature_id: feature.clone(),
            version_id: ids::new_id().unwrap(),
        },
    )
    .unwrap_err();
    assert_eq!(wrong, MISSING);
    let durable = execute(
        &f,
        &mut db,
        &edited.data,
        Edit::RestoreVersion {
            atlas_id: id.clone(),
            feature_id: feature.clone(),
            version_id: original_version.clone(),
        },
    )
    .unwrap();
    assert_eq!(durable.data.features[0].fields.vertices, shape);
    assert_eq!(durable.data.features[0].revision, 3);
    let archived = execute(
        &f,
        &mut db,
        &durable.data,
        Edit::ArchiveFeature {
            atlas_id: id.clone(),
            feature_id: feature.clone(),
            archived: true,
        },
    )
    .unwrap();
    assert!(archived.data.features[0].archived);
    let restored = execute(
        &f,
        &mut db,
        &archived.data,
        Edit::ArchiveFeature {
            atlas_id: id.clone(),
            feature_id: feature.clone(),
            archived: false,
        },
    )
    .unwrap();
    assert_eq!(restored.data.features[0].revision, 5);
    assert_eq!(restored.data.history.len(), 5);
    assert!(!restored.data.features[0].archived);
    let new_frame = asset(&db, &f.project, None);
    db.execute(
        "UPDATE image_maps SET asset_id=?1,asset_version_id=?2 WHERE id=?3",
        params![new_frame.asset_id, new_frame.asset_version_id, source],
    )
    .unwrap();
    let before_version = &atlas.data.atlases[0].frame.asset_version_id;
    drop(db);
    let reopened = load(&connect(&f.path), &f.project).unwrap();
    assert_eq!(reopened.atlases[0].frame.asset_version_id, *before_version);
    assert_ne!(reopened.maps[0].asset_version_id, *before_version);
    assert_eq!(reopened.features[0].fields.vertices, shape);
}

#[test]
fn seed_preview_is_reproducible_and_only_confirmation_creates_the_batch() {
    let (f, mut db, source) = fixture();
    let initial = base(&f, &mut db, &source);
    let atlas = &initial.receipt.record_id;
    let recipe = Recipe {
        seed: "synthetic-27".into(),
        prefix: "雾海".into(),
        feature_type: FeatureType::Lake,
        count: 4,
    };
    let generation = || GenerationRequest {
        project_id: f.project.clone(),
        snapshot: initial.data.snapshot.clone(),
        atlas_id: atlas.clone(),
        recipe: recipe.clone(),
    };
    let first = preview(&db, &f.project, generation()).unwrap();
    let second = preview(&db, &f.project, generation()).unwrap();
    assert_eq!(first.token, second.token);
    assert_eq!(
        serde_json::to_string(&first.candidates).unwrap(),
        serde_json::to_string(&second.candidates).unwrap()
    );
    assert!(load(&db, &f.project).unwrap().features.is_empty());
    let forged = execute(
        &f,
        &mut db,
        &initial.data,
        Edit::ConfirmGeneration {
            atlas_id: atlas.clone(),
            recipe: recipe.clone(),
            token: "fake".into(),
        },
    );
    assert!(forged.is_err());
    assert!(load(&db, &f.project).unwrap().features.is_empty());
    let confirmation = request(
        &f,
        &initial.data,
        Edit::ConfirmGeneration {
            atlas_id: atlas.clone(),
            recipe,
            token: first.token,
        },
    );
    let replay = serde_json::to_vec(&confirmation).unwrap();
    let confirmed = commit(
        &mut db,
        &f.project,
        &f.actor,
        &f.primary.document_id,
        confirmation,
        Ok(None),
    )
    .unwrap();
    assert_eq!(confirmed.data.features.len(), 4);
    assert!(
        confirmed
            .data
            .features
            .iter()
            .all(|feature| feature.generation_id.as_ref() == Some(&confirmed.receipt.record_id))
    );
    assert_eq!(confirmed.data.history.len(), 4);
    assert_eq!(
        db.query_row("SELECT count(*) FROM atlas_generations", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM image_map_markers", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    let replayed = commit(
        &mut db,
        &f.project,
        &f.actor,
        &f.primary.document_id,
        serde_json::from_slice(&replay).unwrap(),
        Ok(None),
    )
    .unwrap();
    assert_eq!(replayed.receipt.record_id, confirmed.receipt.record_id);
    assert_eq!(replayed.data.features.len(), 4);
}
