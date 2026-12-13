use super::*;
use sha2::{Digest, Sha256};

fn selection(scene: &Scene, duplicate_first: bool) -> Request {
    let graph = scene.graph();
    let sources: Vec<_> = graph
        .sources
        .iter()
        .filter(|source| source.board_id == scene.board)
        .collect();
    assert_eq!(sources.len(), 2);
    let cards: Vec<_> = sources
        .iter()
        .enumerate()
        .map(|(index, source)| {
            json!({"cardId":source.item_id,"sourceFingerprint":source.fingerprint,
                "shotId":id(),"allowDuplicate":index==0 && duplicate_first})
        })
        .collect();
    scene.req(
        serde_json::from_value(json!({"kind":"assembleBoardShots","boardId":scene.board,
        "boardRevision":sources[0].board_revision,"cards":cards}))
        .unwrap(),
    )
}

fn effect(scene: &Scene, request: &Request) -> (Value, Value, Value) {
    let (result, forward, inverse): (String, String, String) = scene
        .f
        .db
        .query_row(
            "SELECT r.result_json,o.operation_data_json,o.inverse_data_json
         FROM command_receipts r JOIN edit_operations o ON o.id=r.operation_id
         JOIN edit_sessions s ON s.id=o.session_id AND s.id=r.session_id
         WHERE r.command_id=?1 AND o.operation_type='production_shot.edit'
         AND o.target_type='work' AND o.target_id=?2 AND s.document_id=?3 AND s.status='closed'",
            params![
                request.command_id,
                scene.f.work.id,
                scene.f.work.document_id
            ],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    (
        serde_json::from_str(&result).unwrap(),
        serde_json::from_str(&forward).unwrap(),
        serde_json::from_str(&inverse).unwrap(),
    )
}

#[test]
fn assembly_appends_ordered_drafts_once_and_preserves_review_and_reopen() {
    let mut scene = Scene::new();
    let mut original = scene.shot();
    original.production_status = "filmed".into();
    scene
        .run(&scene.req(Action::Put {
            shot: Box::new(original.clone()),
        }))
        .unwrap();
    let review = scene.req(Action::Review {
        id: original.id.clone(),
        production_status: "approved".into(),
        pin: original.pins.first().cloned(),
    });
    let before = scene.run(&review).unwrap();
    assert!(before.review_evidence[0].applies);
    let duplicate = selection(&scene, false);
    assert_eq!(
        scene.run(&duplicate).unwrap_err(),
        format!("SHOT_ASSEMBLY_DUPLICATE:{}", scene.card)
    );
    assert_eq!(scene.graph(), before);

    let mut request = selection(&scene, true);
    let after = scene.run(&request).unwrap();
    assert_eq!(after.revision, before.revision + 1);
    assert_eq!(after.shots[..1], before.shots);
    assert_eq!(after.review_evidence, before.review_evidence);
    let board_sources: Vec<_> = before
        .sources
        .iter()
        .filter(|source| source.board_id == scene.board)
        .collect();
    let appended = &after.shots[1..];
    assert_eq!(appended.len(), 2);
    for (shot, source) in appended.iter().zip(board_sources) {
        assert_eq!(shot.title, source.title);
        assert_eq!(
            shot.source_item_id.as_deref(),
            Some(source.item_id.as_str())
        );
        assert_eq!(shot.source_board_id.as_deref(), Some(scene.board.as_str()));
        assert_eq!(shot.node_id.as_deref(), Some(scene.f.node.as_str()));
        assert_eq!(shot.brief.visual, source.description);
        assert!(shot.brief.dialogue.is_empty());
        assert_eq!(shot.pins, original.pins);
        assert_eq!(shot.production_status, "draft");
        assert_eq!(shot.duration_ms, None);
    }
    let created: Vec<_> = appended.iter().map(|shot| &shot.id).collect();
    let (receipt, forward, inverse) = effect(&scene, &request);
    assert_eq!(
        receipt,
        json!({"revision":after.revision,"createdShotIds":created})
    );
    assert_eq!(forward["createdShots"], json!(appended));
    assert_eq!(inverse, json!({"createdShotIds":created}));
    assert_eq!(scene.run(&request).unwrap(), after);
    scene.f.reopen();
    assert_eq!(scene.graph(), after);
    assert_eq!(scene.run(&request).unwrap(), after);
    let Action::Assemble {
        ref mut board_revision,
        ..
    } = request.action
    else {
        panic!("assembly action")
    };
    *board_revision += 1;
    assert_eq!(scene.run(&request).unwrap_err(), "IDEMPOTENCY_KEY_REUSED");
    assert_eq!(scene.graph(), after);
    assert!(
        !scene
            .f
            .db
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}

#[test]
fn assembly_rejects_stale_source_and_foreign_scope() {
    let mut scene = Scene::new();
    let request = selection(&scene, false);
    let before = scene.graph();
    let mut forged = selection(&scene, false);
    let Action::Assemble { ref mut cards, .. } = forged.action else {
        panic!("assembly action")
    };
    cards.reverse();
    assert!(
        scene
            .run(&forged)
            .unwrap_err()
            .starts_with("SHOT_ASSEMBLY_SOURCE_CHANGED:")
    );
    let mut foreign = selection(&scene, false);
    foreign.project_id = id();
    assert_eq!(scene.run(&foreign).unwrap_err(), INVALID);

    let mut mismatched_board = selection(&scene, false);
    let Action::Assemble {
        ref mut board_id, ..
    } = mismatched_board.action
    else {
        panic!("assembly action")
    };
    *board_id = id();
    assert!(
        scene
            .run(&mismatched_board)
            .unwrap_err()
            .starts_with("SHOT_ASSEMBLY_SOURCE_CHANGED:")
    );

    // An independent board update does not advance the shot list revision.
    scene
        .f
        .db
        .execute(
            "UPDATE visual_boards SET revision=revision+1 WHERE id=?",
            [&scene.board],
        )
        .unwrap();
    let current = scene.graph();
    assert_eq!(current.revision, before.revision);
    assert!(
        scene
            .run(&request)
            .unwrap_err()
            .starts_with("SHOT_ASSEMBLY_SOURCE_CHANGED:")
    );
    assert_eq!(scene.graph(), current);
    assert!(current.shots.is_empty());
}

#[test]
fn assembly_rolls_back_earlier_inserts_when_a_later_fixed_file_is_missing() {
    let mut scene = Scene::new();
    let first = scene.card.clone();
    let second = scene
        .graph()
        .sources
        .iter()
        .find(|source| source.item_id != first)
        .unwrap()
        .item_id
        .clone();
    let alternate = include_bytes!("../../../../tests/fixtures/shoreline-2.png");
    let hash = format!("{:x}", Sha256::digest(alternate));
    let relative = format!("assets/vss-{hash}.png");
    std::fs::write(scene.f.root.path().join(&relative), alternate).unwrap();
    let asset = id();
    let version = id();
    scene.f.db.execute("INSERT INTO assets(id,project_id,asset_type,file_name,relative_path,mime_type,file_size,hash,availability_status,created_at,updated_at)
        VALUES(?,?,'reference','山路二.png',?,'image/png',?,?,'available',1,1)",params![asset,scene.f.project,relative,alternate.len() as i64,hash]).unwrap();
    scene
        .f
        .db
        .execute(
            "INSERT INTO asset_library_items(asset_id,project_id,title,created_at,updated_at)
        VALUES(?,?,'备用镜头图片',1,1)",
            params![asset, scene.f.project],
        )
        .unwrap();
    scene.f.db.execute("INSERT INTO asset_library_versions(id,asset_id,project_id,file_asset_id,version_no,source_name,width,height,created_at)
        VALUES(?,?,?,?,1,'备用镜头图片.png',48,32,1)",params![version,asset,scene.f.project,asset]).unwrap();
    scene
        .f
        .db
        .execute(
            "UPDATE board_items SET asset_id=?1,asset_version_id=?2 WHERE id=?3",
            params![asset, version, second],
        )
        .unwrap();

    let before = scene.graph();
    let request = selection(&scene, false);
    std::fs::remove_file(scene.f.root.path().join(&relative)).unwrap();
    assert_eq!(
        scene.run(&request).unwrap_err(),
        format!("ASSET_FILE_MISSING:{second}")
    );
    assert_eq!(scene.graph(), before);
    assert_eq!(
        scene
            .f
            .db
            .query_row(
                "SELECT (SELECT count(*) FROM shot_asset_pins)
        +(SELECT count(*) FROM revision_subjects WHERE subject_type='production_shot')
        +(SELECT count(*) FROM command_receipts WHERE command_id=?1)",
                [&request.command_id],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );

    std::fs::write(scene.f.root.path().join(relative), alternate).unwrap();
    let result = scene.run(&request).unwrap();
    assert_eq!(result.revision, before.revision + 1);
    assert_eq!(result.shots.len(), 2);
    assert_eq!(result.shots[1].pins[0].version_id, version);
    assert_eq!(scene.run(&request).unwrap(), result);
}

#[test]
#[ignore = "interactive synthetic transport driven by node tests/studio-shot-assembly.mjs"]
fn chromium_board_assembly_transport() {
    crate::studio_tests::run_chromium_transport(
        crate::asset_library::fixture::Picker::default(),
        |db, project, _, work| {
            let (template, level, node) = (id(), id(), id());
            db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?,?,'合成场次',1,1)",params![template,project]).unwrap();
            db.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,created_at,updated_at) VALUES(?,?,0,'场',1,1)",params![level,template]).unwrap();
            db.execute(
                "UPDATE works SET structure_template_id=?1 WHERE id=?2",
                params![template, work.id],
            )
            .unwrap();
            db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,created_at,updated_at) VALUES(?,?,?,?,'码头会面',1,1)",params![node,work.id,template,level]).unwrap();
        },
        |path, project, _, work| {
            let db = Connection::open(path).unwrap();
            let graph = read(&db, project, &work.id).unwrap();
            assert_eq!(
                graph
                    .shots
                    .iter()
                    .map(|shot| shot.title.as_str())
                    .collect::<Vec<_>>(),
                ["保留的开场镜头", "固定版本分镜", "留白分镜"]
            );
            let receipts:i64 = db.query_row(
                "SELECT count(*) FROM edit_operations o JOIN command_receipts r ON r.operation_id=o.id
                 WHERE o.project_id=?1 AND o.target_id=?2 AND o.target_type='work'
                 AND json_extract(o.operation_data_json,'$.action.kind')='assembleBoardShots'
                 AND json_array_length(r.result_json,'$.createdShotIds')=2",
                params![project,work.id],|row|row.get(0)
            ).unwrap();
            assert_eq!(receipts, 1);
            assert!(
                !db.prepare("PRAGMA foreign_key_check")
                    .unwrap()
                    .exists([])
                    .unwrap()
            );
        },
    );
}
