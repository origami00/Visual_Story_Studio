use super::*;
use crate::characters::tests::{Fixture, connect};
use geometry::{Calibration, Kind};
use types::{Details, MarkFields};

pub(crate) fn map_fixture() -> (Fixture, Connection) {
    let (fixture, db) = crate::worldbook::tests::fixture();
    let old: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    let migrations = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../crates/migration-runner/database/migrations");
    for (version, file) in [(16, "016_asset_library.sql"), (17, "017_image_maps.sql")] {
        if old < version {
            let tx = db.unchecked_transaction().unwrap();
            tx.execute_batch(&std::fs::read_to_string(migrations.join(file)).unwrap())
                .unwrap();
            assert!(
                !tx.prepare("PRAGMA foreign_key_check")
                    .unwrap()
                    .exists([])
                    .unwrap()
            );
            tx.pragma_update(None, "user_version", version).unwrap();
            tx.commit().unwrap();
        }
    }
    (fixture, db)
}

pub(crate) fn asset(db: &Connection, project: &str, existing: Option<&Image>) -> Image {
    let file = ids::new_id().unwrap();
    let filename = format!("{file}.png");
    db.execute("INSERT INTO assets(id,project_id,asset_type,file_name,relative_path,mime_type,file_size,hash,availability_status,created_at,updated_at)
        VALUES(?1,?2,'image',?3,?4,'image/png',518,?5,'available',1,1)",
        params![file,project,filename,format!("assets/{filename}"),"a".repeat(64)]).unwrap();
    let (id, version, no) = if let Some(old) = existing {
        (old.asset_id.clone(), ids::new_id().unwrap(), 2)
    } else {
        db.execute("INSERT INTO asset_library_items(asset_id,project_id,title,created_at,updated_at) VALUES(?1,?2,'地图图片',1,1)",
            params![file,project]).unwrap();
        (file.clone(), file.clone(), 1)
    };
    db.execute("INSERT INTO asset_library_versions(id,asset_id,project_id,file_asset_id,version_no,source_name,width,height,created_at)
        VALUES(?1,?2,?3,?4,?5,?6,300,200,1)",params![version,id,project,file,no,filename]).unwrap();
    Image {
        asset_id: id,
        asset_version_id: version,
    }
}

fn request(f: &Fixture, data: &Data, edit: Edit) -> Request {
    Request {
        project_id: f.project.clone(),
        work_id: f.primary.id.clone(),
        snapshot: data.snapshot.clone(),
        command_id: ids::new_id().unwrap(),
        edit,
    }
}

fn edit(f: &Fixture, db: &mut Connection, data: &Data, edit: Edit) -> Result<ResultData, String> {
    commit(
        db,
        &f.project,
        &f.actor,
        &f.primary.document_id,
        request(f, data, edit),
        |_, _, _| Ok(()),
    )
}

fn map(image: Image) -> Edit {
    Edit::CreateMap {
        fields: Details {
            name: "合成港图".into(),
            description: String::new(),
            world_id: None,
            lore_entity_id: None,
        },
        image,
    }
}

#[test]
fn persists_layers_shapes_and_pinned_replacement_as_one_sqlite_transaction() {
    let (f, mut db) = map_fixture();
    let image = asset(&db, &f.project, None);
    let empty = load(&db, &f.project).unwrap();
    let created = edit(&f, &mut db, &empty, map(image.clone())).unwrap();
    let id = &created.receipt.record_id;
    let first = &created.data.layers[0].id;
    let next = edit(
        &f,
        &mut db,
        &created.data,
        Edit::SaveLayer {
            map_id: id.clone(),
            layer_id: None,
            name: "港区".into(),
            visible: false,
        },
    )
    .unwrap();
    let second = &next.receipt.record_id;
    let ordered = edit(
        &f,
        &mut db,
        &next.data,
        Edit::OrderLayers {
            map_id: id.clone(),
            layer_ids: vec![second.clone(), first.clone()],
        },
    )
    .unwrap();
    let layers: Vec<_> = ordered
        .data
        .layers
        .iter()
        .map(|layer| layer.id.clone())
        .collect();
    assert_eq!(layers, [second.clone(), first.clone()]);
    let marker = |kind, vertices| Edit::SaveMarker {
        map_id: id.clone(),
        marker_id: None,
        fields: MarkFields {
            name: "港口".into(),
            note: "灯位".into(),
            layer_id: second.clone(),
            lore_entity_id: None,
            geometry_kind: kind,
            vertices,
        },
    };
    let point = edit(
        &f,
        &mut db,
        &ordered.data,
        marker(Kind::Point, vec![[0.8, 0.8]]),
    )
    .unwrap();
    let line = edit(
        &f,
        &mut db,
        &point.data,
        marker(Kind::Line, vec![[0.2, 0.3], [0.4, 0.6]]),
    )
    .unwrap();
    let polygon = edit(
        &f,
        &mut db,
        &line.data,
        marker(Kind::Area, vec![[0.2, 0.2], [0.8, 0.3], [0.5, 0.8]]),
    )
    .unwrap();
    let bow = marker(
        Kind::Area,
        vec![[0.1, 0.2], [0.9, 0.8], [0.1, 0.8], [0.9, 0.2]],
    );
    assert_eq!(edit(&f, &mut db, &polygon.data, bow).unwrap_err(), INVALID);
    assert_eq!(
        load(&db, &f.project).unwrap().snapshot,
        polygon.data.snapshot
    );
    let edition = asset(&db, &f.project, Some(&image));
    assert_eq!(load(&db, &f.project).unwrap().maps[0].image, image);
    let invalid = Calibration::Anchors {
        old: [[0.1, 0.1], [0.4, 0.1], [0.1, 0.4]],
        new: [[0.7, 0.7], [0.9, 0.7], [0.7, 0.9]],
    };
    let unsuitable = Edit::ReplaceImage {
        map_id: id.clone(),
        image: edition.clone(),
        calibration: invalid,
    };
    assert!(
        edit(&f, &mut db, &polygon.data, unsuitable)
            .unwrap_err()
            .contains("图片范围")
    );
    assert_eq!(
        load(&db, &f.project).unwrap().snapshot,
        polygon.data.snapshot
    );
    let calibration = Calibration::Anchors {
        old: [[0., 0.], [1., 0.], [0., 1.]],
        new: [[0.1, 0.1], [0.8, 0.1], [0.1, 0.8]],
    };
    let forecast = preview(
        &db,
        &f.project,
        PreviewRequest {
            project_id: f.project.clone(),
            map_id: id.clone(),
            snapshot: polygon.data.snapshot.clone(),
            image: edition.clone(),
            calibration: calibration.clone(),
        },
    )
    .unwrap();
    assert_eq!(load(&db, &f.project).unwrap().maps[0].image, image);
    let replacement = request(
        &f,
        &polygon.data,
        Edit::ReplaceImage {
            map_id: id.clone(),
            image: edition.clone(),
            calibration,
        },
    );
    let retry = serde_json::to_vec(&replacement).unwrap();
    let applied = commit(
        &mut db,
        &f.project,
        &f.actor,
        &f.primary.document_id,
        replacement,
        |_, _, _| Ok(()),
    )
    .unwrap();
    assert_eq!(applied.data.maps[0].image, edition);
    assert!(
        applied
            .data
            .markers
            .iter()
            .zip(&forecast)
            .all(|(a, b)| a.fields.vertices == b.fields.vertices)
    );
    let transformed = applied
        .data
        .markers
        .iter()
        .find(|row| row.id == point.receipt.record_id)
        .unwrap()
        .fields
        .vertices[0];
    assert!((transformed[0] - 0.66).abs() < 1e-9 && (transformed[1] - 0.66).abs() < 1e-9);
    drop(db);
    let mut reopened = connect(&f.path);
    let replay = commit(
        &mut reopened,
        &f.project,
        &f.actor,
        &f.primary.document_id,
        serde_json::from_slice(&retry).unwrap(),
        |_, _, _| -> Result<(), String> { panic!("committed replay reopened its image") },
    )
    .unwrap();
    assert_eq!(replay.data.snapshot, applied.data.snapshot);
    assert_eq!(
        reopened
            .query_row("SELECT count(*) FROM image_map_calibrations", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert!(
        reopened
            .execute(
                "UPDATE image_map_calibrations SET calibration_json='{}'",
                []
            )
            .is_err()
    );
}

#[test]
fn rejects_foreign_assets_wrong_document_and_cross_map_layer() {
    let (f, mut db) = map_fixture();
    let outside = ids::new_id().unwrap();
    db.execute(
        "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,'异项目',1,1)",
        [&outside],
    )
    .unwrap();
    let foreign = asset(&db, &outside, None);
    let empty = load(&db, &f.project).unwrap();
    assert!(edit(&f, &mut db, &empty, map(foreign)).is_err());
    let local = asset(&db, &f.project, None);
    let wrong = commit(
        &mut db,
        &f.project,
        &f.actor,
        &f.second.document_id,
        request(&f, &empty, map(local.clone())),
        |_, _, _| Ok(()),
    )
    .unwrap_err();
    assert_eq!(wrong, "COMMAND_PERMISSION_DENIED");
    let a = edit(&f, &mut db, &empty, map(local.clone())).unwrap();
    let b = edit(&f, &mut db, &a.data, map(local)).unwrap();
    let marker = Edit::SaveMarker {
        map_id: b.receipt.record_id,
        marker_id: None,
        fields: MarkFields {
            name: "越界标注".into(),
            note: String::new(),
            layer_id: a.data.layers[0].id.clone(),
            lore_entity_id: None,
            geometry_kind: Kind::Point,
            vertices: vec![[0.1, 0.2]],
        },
    };
    assert_eq!(edit(&f, &mut db, &b.data, marker).unwrap_err(), MISSING);
    assert!(load(&db, &f.project).unwrap().markers.is_empty());
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}

#[test]
fn marker_links_recheck_target_scope_and_retain_evidence_after_retirement() {
    let (mut db, project) = crate::studio_tests::migrated_memory();
    let actor = ids::new_id().unwrap();
    let work = crate::save::create_work(
        &mut db,
        &project,
        &actor,
        "地理核验",
        &ids::new_id().unwrap(),
    )
    .unwrap();
    let image = asset(&db, &project, None);
    let base = load(&db, &project).unwrap();
    let execute = |db: &mut Connection, prior: &Data, edit: Edit, command: &str| {
        commit(
            db,
            &project,
            &actor,
            &work.document_id,
            Request {
                project_id: project.clone(),
                work_id: work.id.clone(),
                command_id: command.into(),
                snapshot: prior.snapshot.clone(),
                edit,
            },
            |_, _, _| Ok(()),
        )
    };
    let saved = execute(&mut db, &base, map(image.clone()), &ids::new_id().unwrap()).unwrap();
    let map_id = saved.receipt.record_id;
    let point = execute(
        &mut db,
        &saved.data,
        Edit::SaveMarker {
            map_id: map_id.clone(),
            marker_id: None,
            fields: MarkFields {
                name: "潮汐站".into(),
                note: String::new(),
                layer_id: saved.data.layers[0].id.clone(),
                lore_entity_id: None,
                geometry_kind: Kind::Point,
                vertices: vec![[0.1, 0.7]],
            },
        },
        &ids::new_id().unwrap(),
    )
    .unwrap();
    let marker = point.receipt.record_id;
    let person = ids::new_id().unwrap();
    let other = ids::new_id().unwrap();
    let foreign = ids::new_id().unwrap();
    db.execute(
        "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,'另一项目',1,1)",
        [&foreign],
    )
    .unwrap();
    db.execute(
        "INSERT INTO characters(id,project_id,name,character_type,created_at,updated_at)
        VALUES(?1,?2,'周渡','调查员',1,1),(?3,?4,'周渡','调查员',1,1)",
        params![person, project, other, foreign],
    )
    .unwrap();
    let link = |id: &str, revision| Edit::LinkMarker {
        map_id: map_id.clone(),
        marker_id: marker.clone(),
        target: links::Target {
            target_type: "character".into(),
            target_id: id.into(),
            target_revision: revision,
            usage_role: "驻地".into(),
        },
    };
    for bad in [link(&other, 1), link(&person, 2)] {
        assert!(execute(&mut db, &point.data, bad, &ids::new_id().unwrap()).is_err());
        assert_eq!(load(&db, &project).unwrap().snapshot, point.data.snapshot);
    }
    let proof = ids::new_id().unwrap();
    db.execute_batch("CREATE TRIGGER stop_commit BEFORE INSERT ON command_receipts WHEN NEW.command_type='map.link_marker'
        BEGIN SELECT RAISE(ABORT,'synthetic'); END;").unwrap();
    assert!(execute(&mut db, &point.data, link(&person, 1), &proof).is_err());
    assert_eq!(load(&db, &project).unwrap().snapshot, point.data.snapshot);
    db.execute_batch("DROP TRIGGER stop_commit").unwrap();
    let added = execute(&mut db, &point.data, link(&person, 1), &proof).unwrap();
    let replay = execute(&mut db, &point.data, link(&person, 1), &proof).unwrap();
    assert_eq!(added.receipt.record_id, replay.receipt.record_id);
    assert_eq!(replay.data.story_links.len(), 1);
    assert!(
        execute(
            &mut db,
            &added.data,
            link(&person, 1),
            &ids::new_id().unwrap()
        )
        .is_err()
    );
    let link_id = added.receipt.record_id;
    assert!(
        db.execute(
            "UPDATE image_marker_character_links SET usage_role='覆盖' WHERE id=?1",
            [&link_id]
        )
        .is_err()
    );
    assert!(
        db.execute(
            "DELETE FROM image_marker_character_links WHERE id=?1",
            [&link_id]
        )
        .is_err()
    );
    let replacement = asset(&db, &project, Some(&image));
    let changed = execute(
        &mut db,
        &added.data,
        Edit::ReplaceImage {
            map_id: map_id.clone(),
            image: replacement,
            calibration: Calibration::Keep,
        },
        &ids::new_id().unwrap(),
    )
    .unwrap();
    assert_eq!(changed.data.story_links[0].id, link_id);
    let archive = |archived| Edit::ArchiveMarker {
        map_id: map_id.clone(),
        marker_id: marker.clone(),
        archived,
    };
    let retired = execute(
        &mut db,
        &changed.data,
        archive(true),
        &ids::new_id().unwrap(),
    )
    .unwrap();
    let unlink = || Edit::UnlinkMarker {
        map_id: map_id.clone(),
        marker_id: marker.clone(),
        link_id: link_id.clone(),
    };
    assert!(execute(&mut db, &retired.data, unlink(), &ids::new_id().unwrap()).is_err());
    let live = execute(
        &mut db,
        &retired.data,
        archive(false),
        &ids::new_id().unwrap(),
    )
    .unwrap();
    db.execute(
        "UPDATE characters SET status='archived',revision=revision+1 WHERE id=?1",
        [&person],
    )
    .unwrap();
    assert_eq!(
        execute(&mut db, &live.data, unlink(), &ids::new_id().unwrap())
            .err()
            .as_deref(),
        Some(CONFLICT)
    );
    let refreshed = load(&db, &project).unwrap();
    let value = json!(&refreshed.story_links[0]);
    assert!(value["targetTitle"].is_null());
    assert_eq!(value["targetId"], person);
    let command = ids::new_id().unwrap();
    let done = execute(&mut db, &refreshed, unlink(), &command).unwrap();
    assert!(done.data.story_links.is_empty());
    assert_ne!(done.data.snapshot, point.data.snapshot);
    assert_eq!(
        execute(&mut db, &refreshed, unlink(), &command)
            .unwrap()
            .receipt
            .record_id,
        link_id
    );
    assert!(
        db.prepare("SELECT 1 FROM image_marker_character_links WHERE deleted_at IS NOT NULL")
            .unwrap()
            .exists([])
            .unwrap()
    );
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}
