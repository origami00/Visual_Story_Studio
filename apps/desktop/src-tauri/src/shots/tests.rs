mod assembly;

use super::*;
use crate::boards::tests::Fixture;
use serde_json::Value;
use std::io::{self, BufRead, Write};
fn id() -> String {
    ids::new_id().unwrap()
}
struct Scene {
    f: Fixture,
    board: String,
    card: String,
}
impl Scene {
    fn new() -> Self {
        let mut f = Fixture::new();
        let installed = f
            .db
            .prepare("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='production_shots'")
            .unwrap()
            .exists([])
            .unwrap();
        if !installed {
            f.db.execute_batch(include_str!(
                "../../../../../crates/migration-runner/database/migrations/021_shot_production.sql"
            ))
            .unwrap()
        }
        let (board, card) = f.seed_board();
        Self { f, board, card }
    }
    fn shot(&self) -> Shot {
        Shot {
            id: id(),
            title: "山谷回应".into(),
            source_type: "board".into(),
            node_id: Some(self.f.node.clone()),
            source_board_id: Some(self.board.clone()),
            source_item_id: Some(self.card.clone()),
            duration_ms: Some(3456),
            production_status: "planned".into(),
            brief: Brief {
                shot_size: "中景".into(),
                camera_angle: "俯视".into(),
                movement: "推镜".into(),
                lens: "50 mm".into(),
                visual: "脚印在云里消失。".into(),
                dialogue: "甲：等等。\n乙：听。".into(),
                sound: "风从左侧进入".into(),
                notes: "自然光".into(),
            },
            pins: vec![Pin {
                asset_id: self.f.asset.clone(),
                version_id: self.f.version.clone(),
                usage_role: "画面参考".into(),
            }],
        }
    }
    fn graph(&self) -> Graph {
        read(&self.f.db, &self.f.project, &self.f.work.id).unwrap()
    }
    fn req(&self, a: Action) -> Request {
        Request {
            project_id: self.f.project.clone(),
            work_id: self.f.work.id.clone(),
            document_id: self.f.work.document_id.clone(),
            action: a,
            expected_revision: self.graph().revision,
            command_id: id(),
        }
    }
    fn run(&mut self, r: &Request) -> Result<Graph, String> {
        mutate(
            &mut self.f.db,
            &self.f.project,
            &self.f.actor,
            r,
            |tx, a, v| {
                crate::asset_library::fixture::pin_version(
                    tx,
                    self.f.root.path(),
                    &self.f.project,
                    a,
                    v,
                )
            },
        )
    }
}
#[test]
fn production_changes_preserve_sources_versions_order_and_d10_receipts() {
    let mut s = Scene::new();
    let a = s.shot();
    let mut b = a.clone();
    b.id = id();
    b.title = "雨后".into();
    let first = s.req(Action::Put {
        shot: Box::new(a.clone()),
    });
    let stale = s.req(Action::Put {
        shot: Box::new(b.clone()),
    });
    s.run(&first).unwrap();
    assert_eq!(s.run(&stale).unwrap_err(), "REVISION_CONFLICT");
    let second = s.req(Action::Put {
        shot: Box::new(b.clone()),
    });
    s.run(&second).unwrap();
    let mv = s.req(Action::Move {
        id: b.id.clone(),
        before_id: Some(a.id.clone()),
    });
    let state = s.run(&mv).unwrap();
    assert_eq!(state.shots, [b.clone(), a.clone()]);
    assert_eq!(s.run(&first).unwrap(), state);
    s.f.reopen();
    assert_eq!(s.graph(), state);
    let rm = s.req(Action::Remove { id: b.id.clone() });
    assert_eq!(s.run(&rm).unwrap().shots, [a]);
    let count:i64=s.f.db.query_row("SELECT count(*) FROM edit_operations o JOIN command_receipts r ON r.operation_id=o.id AND r.transaction_id=o.transaction_id
        JOIN edit_sessions e ON e.id=r.session_id AND e.id=o.session_id WHERE e.document_id=? AND e.status='closed' AND o.target_type='production_shot' AND r.command_type='production_shot.edit'",
        [&s.f.work.document_id],|r|r.get(0)).unwrap();
    assert_eq!(count, 4);
    assert!(
        !s.f.db
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}

#[test]
fn source_adoption_is_scoped_to_both_snapshots_and_retains_previous_pins() {
    use sha2::{Digest, Sha256};
    let mut scene = Scene::new();
    let shot = scene.shot();
    let initial = scene.req(Action::Put {
        shot: Box::new(shot.clone()),
    });
    let original = scene.run(&initial).unwrap();
    let card_id = scene.card.clone();
    let source = |graph: &Graph| {
        graph
            .sources
            .iter()
            .find(|c| c.item_id == card_id)
            .unwrap()
            .fingerprint
            .clone()
    };
    let initial_fingerprint = source(&original);
    let request = |scene: &Scene, fingerprint: &str, image: bool| {
        scene.req(Action::AdoptSource {
            id: shot.id.clone(),
            source_fingerprint: fingerprint.into(),
            selection: serde_json::from_value(json!({"title":true,"visual":false,"image":image}))
                .unwrap(),
        })
    };
    let stale = request(&scene, &initial_fingerprint, false);
    let bytes = include_bytes!("../../../tests/fixtures/shoreline-2.png");
    let hash = format!("{:x}", Sha256::digest(bytes));
    let relative = format!("assets/vss-{hash}.png");
    let path = scene.f.root.path().join(&relative);
    let file_id = id();
    let version = id();
    scene.f.db.execute("INSERT INTO assets(id,project_id,asset_type,file_name,relative_path,mime_type,file_size,hash,availability_status,created_at,updated_at)
        VALUES(?1,?2,'image','重新排演.png',?3,'image/png',?4,?5,'available',1,1)",
        params![file_id,scene.f.project,relative,bytes.len() as i64,hash]).unwrap();
    scene.f.db.execute("INSERT INTO asset_library_versions(id,asset_id,project_id,file_asset_id,version_no,source_name,created_at)
        VALUES(?1,?2,?3,?4,2,'重新排演.png',1)",params![version,scene.f.asset,scene.f.project,file_id]).unwrap();
    scene.f.db.execute("UPDATE board_items SET asset_version_id=?1,
        display_json=json_set(display_json,'$.title','重新排演','$.description','使用新构图。') WHERE id=?2",
        params![version,scene.card]).unwrap();
    assert_eq!(scene.run(&stale).unwrap_err(), "SHOT_SOURCE_CHANGED");
    assert_eq!(scene.graph().revision, original.revision);
    let fresh_fingerprint = source(&scene.graph());
    let current = request(&scene, &fresh_fingerprint, true);
    assert!(scene.run(&current).is_err());
    assert_eq!(scene.graph().shots[0], shot);
    std::fs::write(path, bytes).unwrap();
    let adopted = scene.run(&current).unwrap();
    assert_eq!(adopted.revision, original.revision + 1);
    assert_eq!(adopted.shots[0].title, "重新排演");
    assert_eq!(adopted.shots[0].brief, shot.brief);
    assert_eq!(adopted.shots[0].production_status, shot.production_status);
    assert_eq!(adopted.shots[0].pins[0], shot.pins[0]);
    assert_eq!(adopted.shots[0].pins[1].version_id, version);
    let proof: (i64, String) = scene.f.db.query_row(
        "SELECT count(*),json_extract(operation_data_json,'$.source.fingerprint') FROM edit_operations
            WHERE command_id=?1 AND target_type='production_shot' AND target_id=?2",
        params![current.command_id,shot.id],|r|Ok((r.get(0)?,r.get(1)?)),
    ).unwrap();
    assert_eq!(proof, (1, fresh_fingerprint.clone()));
    scene
        .f
        .db
        .execute(
            "UPDATE visual_boards SET status='archived' WHERE id=?1",
            [&scene.board],
        )
        .unwrap();
    scene.f.reopen();
    assert_eq!(scene.run(&current).unwrap().shots, adopted.shots);
    let archived = request(&scene, &fresh_fingerprint, false);
    assert_eq!(scene.run(&archived).unwrap_err(), "SHOT_SOURCE_CHANGED");
}
#[test]
fn retains_archived_source_but_denies_foreign_context_new_stale_sources_and_partial_production() {
    let mut s = Scene::new();
    let initial = s.shot();
    let r = s.req(Action::Put {
        shot: Box::new(initial.clone()),
    });
    s.run(&r).unwrap();
    s.f.db
        .execute(
            "UPDATE board_items SET deleted_at=updated_at WHERE id=?",
            [&s.card],
        )
        .unwrap();
    let g = s.graph();
    assert!(
        g.sources
            .iter()
            .any(|c| c.item_id == s.card && !c.active && c.title == "分镜 1")
    );
    let mut old = initial.clone();
    old.brief.dialogue = "更新".into();
    let r = s.req(Action::Put {
        shot: Box::new(old.clone()),
    });
    s.run(&r).unwrap();
    let mut new = old.clone();
    new.id = id();
    let r = s.req(Action::Put {
        shot: Box::new(new),
    });
    assert_eq!(s.run(&r).unwrap_err(), SCOPE);
    let mut no_time = old.clone();
    no_time.duration_ms = None;
    let r = s.req(Action::Put {
        shot: Box::new(no_time),
    });
    assert_eq!(s.run(&r).unwrap_err(), "SHOT_BRIEF_INCOMPLETE");
    let mut broken = old.clone();
    broken.pins[0].version_id = id();
    let r = s.req(Action::Put {
        shot: Box::new(broken),
    });
    assert_eq!(s.run(&r).unwrap_err(), SCOPE);
    let other =
        crate::save::create_work(&mut s.f.db, &s.f.project, &s.f.actor, "作品乙", &id()).unwrap();
    let mut r = s.req(Action::Remove { id: old.id.clone() });
    r.document_id = other.document_id;
    assert_eq!(s.run(&r).unwrap_err(), SCOPE);
    r.work_id = other.id;
    r.expected_revision = 0;
    assert_eq!(s.run(&r).unwrap_err(), SCOPE);
    let before = s.graph();
    let r = s.req(Action::Remove { id: old.id.clone() });
    s.f.db.execute_batch("CREATE TEMP TRIGGER fail_shot BEFORE INSERT ON edit_operations BEGIN SELECT RAISE(ABORT,'synthetic'); END;").unwrap();
    assert!(s.run(&r).is_err());
    assert_eq!(s.graph(), before);
}
#[test]
#[ignore = "test-only stdin transport for shots-flow.mjs"]
fn chromium_transport() {
    let mut s = Scene::new();
    let reply = |v: Value| {
        println!("VSS_TEST {v}");
        io::stdout().flush().unwrap()
    };
    reply(
        json!({"ready":true,"projectId":s.f.project,"workId":s.f.work.id,"documentId":s.f.work.document_id,"initialBoardId":s.board,"initialCardId":s.card}),
    );
    for line in io::stdin().lock().lines() {
        let msg: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let a = &msg["args"];
        let result = match msg["command"].as_str() {
            Some("read_shot_list")
                if a["projectId"] == s.f.project && a["workId"] == s.f.work.id =>
            {
                s.f.reopen();
                Ok(json!(s.graph()))
            }
            Some("mutate_shot_list") => {
                let r: Request = serde_json::from_value(a["request"].clone()).unwrap();
                s.run(&r).map(|g| json!(g))
            }
            Some("preview_asset_image")
                if a["projectId"] == s.f.project
                    && a["assetId"] == s.f.asset
                    && a["versionId"] == s.f.version =>
            {
                crate::asset_library::fixture::image(
                    &s.f.db,
                    s.f.root.path(),
                    &s.f.project,
                    &s.f.asset,
                    Some(&s.f.version),
                )
                .map(|image| json!(image))
            }
            // Linux tests substitute only the native directory picker / guarded
            // Windows file publication with a fixed, private temporary location.
            Some("export_draft") => {
                let dest = s.f.root.path().join("synthetic-delivery.txt");
                std::fs::write(&dest, a["text"].as_str().unwrap()).unwrap();
                assert_eq!(
                    std::fs::read_to_string(&dest).unwrap(),
                    a["text"].as_str().unwrap()
                );
                Ok(json!("synthetic-delivery.txt"))
            }
            _ => Err(SCOPE.into()),
        };
        reply(match result {
            Ok(v) => json!({"id":msg["id"],"value":v}),
            Err(e) => json!({"id":msg["id"],"error":e}),
        });
    }
}

#[test]
fn shot_holds_distinct_new_versions_once_and_preserves_existing_offline_roles() {
    use sha2::{Digest, Sha256};
    let mut scene = Scene::new();
    let bytes = b"synthetic continuity notes";
    let hash = format!("{:x}", Sha256::digest(bytes));
    let rel = format!("assets/vss-{hash}.bin");
    let file = scene.f.root.path().join(&rel);
    let asset = id();
    let version = id();
    scene.f.db.execute("INSERT INTO assets(id,project_id,asset_type,file_name,relative_path,mime_type,file_size,hash,availability_status,created_at,updated_at)
        VALUES(?1,?2,'attachment','notes.bin',?3,'application/octet-stream',?4,?5,'available',1,1)",
        params![asset,scene.f.project,rel,bytes.len() as i64,hash]).unwrap();
    scene.f.db.execute("INSERT INTO asset_library_items(asset_id,project_id,title,created_at,updated_at) VALUES(?1,?2,'合成笔记',1,1)",params![asset,scene.f.project]).unwrap();
    scene.f.db.execute("INSERT INTO asset_library_versions(id,asset_id,project_id,file_asset_id,version_no,source_name,created_at) VALUES(?1,?2,?3,?2,1,'notes.bin',1)",params![version,asset,scene.f.project]).unwrap();
    let mut shot = scene.shot();
    let pin = |role: &str| Pin {
        asset_id: asset.clone(),
        version_id: version.clone(),
        usage_role: role.into(),
    };
    shot.pins = vec![pin("场记"), pin("连续性")];
    let request = scene.req(Action::Put {
        shot: Box::new(shot.clone()),
    });
    assert!(scene.run(&request).is_err());
    assert_eq!(scene.graph().revision, 0);
    std::fs::write(&file, bytes).unwrap();
    let mut reads = 0;
    let result = mutate(
        &mut scene.f.db,
        &scene.f.project,
        &scene.f.actor,
        &request,
        |db, a, v| {
            reads += 1;
            crate::asset_library::fixture::pin_version(
                db,
                scene.f.root.path(),
                &scene.f.project,
                a,
                v,
            )
        },
    )
    .unwrap();
    assert_eq!(reads, 1);
    assert_eq!(result.shots[0].pins.len(), 2);
    std::fs::remove_file(file).unwrap();
    scene.f.reopen();
    assert_eq!(scene.run(&request).unwrap().revision, 1);
    shot.title = "调整场次标题".into();
    scene
        .run(&scene.req(Action::Put {
            shot: Box::new(shot.clone()),
        }))
        .unwrap();
    shot.pins.push(pin("交付副本"));
    assert!(
        scene
            .run(&scene.req(Action::Put {
                shot: Box::new(shot)
            }))
            .is_err()
    );
    assert_eq!(scene.graph().revision, 2);
}

#[test]
fn review_checks_the_exact_pinned_source_before_committing_status() {
    let mut scene = Scene::new();
    let shot = scene.shot();
    let put = scene.req(Action::Put {
        shot: Box::new(shot.clone()),
    });
    let saved = scene.run(&put).unwrap();
    let mut wrong_pin = shot.pins[0].clone();
    wrong_pin.version_id = id();
    let wrong = scene.req(Action::Review {
        id: shot.id.clone(),
        production_status: "approved".into(),
        pin: Some(wrong_pin),
    });
    assert_eq!(scene.run(&wrong).unwrap_err(), SCOPE);
    let review = scene.req(Action::Review {
        id: shot.id.clone(),
        production_status: "approved".into(),
        pin: Some(shot.pins[0].clone()),
    });
    let result = mutate(
        &mut scene.f.db,
        &scene.f.project,
        &scene.f.actor,
        &review,
        |_, asset, version| {
            assert_eq!(asset, shot.pins[0].asset_id);
            assert_eq!(version, shot.pins[0].version_id);
            Err::<(), _>("ASSET_FILE_CHANGED".into())
        },
    );
    assert_eq!(result.unwrap_err(), "ASSET_FILE_CHANGED");
    assert_eq!(scene.graph(), saved);
    let approved = scene.run(&review).unwrap();
    assert_eq!(approved.shots[0].production_status, "approved");
    assert_eq!(approved.shots[0].pins, shot.pins);
    assert_eq!(scene.run(&review).unwrap(), approved);
    let returned = scene.req(Action::Review {
        id: shot.id,
        production_status: "filmed".into(),
        pin: None,
    });
    assert_eq!(
        scene.run(&returned).unwrap().shots[0].production_status,
        "filmed"
    );
}

#[test]
fn manual_status_cannot_create_evidence_and_only_current_sealed_reviews_apply() {
    let mut scene = Scene::new();
    let mut shot = scene.shot();
    shot.production_status = "approved".into();
    let manual = scene.req(Action::Put {
        shot: Box::new(shot.clone()),
    });
    let declared = scene.run(&manual).unwrap();
    assert_eq!(declared.shots[0].production_status, "approved");
    assert!(declared.review_evidence.is_empty());
    let approval = |scene: &Scene, shot: &Shot| {
        scene.req(Action::Review {
            id: shot.id.clone(),
            production_status: "approved".into(),
            pin: Some(shot.pins[0].clone()),
        })
    };
    let review = approval(&scene, &shot);
    let failure = mutate(
        &mut scene.f.db,
        &scene.f.project,
        &scene.f.actor,
        &review,
        |_, _, _| Err::<(), _>("ASSET_FILE_MISSING".into()),
    )
    .unwrap_err();
    assert_eq!(failure, "ASSET_FILE_MISSING");
    assert_eq!(scene.graph(), declared);
    let verified = scene.run(&review).unwrap();
    assert_eq!(
        json!(verified)["reviewEvidence"][0]["pin"]["versionId"],
        scene.f.version
    );
    assert!(verified.review_evidence[0].applies);
    assert_eq!(scene.run(&review).unwrap(), verified);

    shot.duration_ms = Some(5678);
    let changed = scene.req(Action::Put {
        shot: Box::new(shot.clone()),
    });
    assert!(!scene.run(&changed).unwrap().review_evidence[0].applies);
    let rereview = approval(&scene, &shot);
    assert!(scene.run(&rereview).unwrap().review_evidence[0].applies);
    scene.f.reopen();
    assert!(scene.graph().review_evidence[0].applies);

    shot.production_status = "filmed".into();
    let returned = scene.req(Action::Put {
        shot: Box::new(shot.clone()),
    });
    scene.run(&returned).unwrap();
    shot.production_status = "approved".into();
    let declared_again = scene.req(Action::Put {
        shot: Box::new(shot),
    });
    assert!(
        scene
            .run(&declared_again)
            .unwrap()
            .review_evidence
            .is_empty()
    );
}

#[test]
fn reads_all_approved_evidence_in_one_lookup_and_preserves_shot_order() {
    use rusqlite::trace::{TraceEvent, TraceEventCodes};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let mut scene = Scene::new();
    let mut shots = Vec::new();
    for i in 0..6 {
        let mut shot = scene.shot();
        shot.production_status = "approved".into();
        let save = scene.req(Action::Put {
            shot: Box::new(shot.clone()),
        });
        scene.run(&save).unwrap();
        if i != 2 {
            let review = scene.req(Action::Review {
                id: shot.id.clone(),
                production_status: "approved".into(),
                pin: Some(shot.pins[0].clone()),
            });
            scene.run(&review).unwrap();
        }
        shots.push(shot);
    }
    let last = shots.pop().unwrap();
    let move_first = scene.req(Action::Move {
        id: last.id.clone(),
        before_id: Some(shots[0].id.clone()),
    });
    scene.run(&move_first).unwrap();
    scene.f.reopen();

    let reads = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&reads);
    scene
        .f
        .db
        .trace_v2(
            TraceEventCodes::SQLITE_TRACE_STMT,
            Some(move |event: TraceEvent<'_>| {
                if let TraceEvent::Stmt(_, sql) = event
                    && sql.contains("FROM json_each(")
                    && sql.contains("idx_edit_operations_target_created")
                {
                    observed.fetch_add(1, Ordering::Relaxed);
                }
            }),
        )
        .unwrap();
    let graph = scene.graph();
    assert_eq!(reads.load(Ordering::Relaxed), 1);
    let ordered: Vec<_> = [
        last.id.as_str(),
        &shots[0].id,
        &shots[1].id,
        &shots[3].id,
        &shots[4].id,
    ]
    .into();
    assert_eq!(
        graph
            .review_evidence
            .iter()
            .map(|record| record.shot_id.as_str())
            .collect::<Vec<_>>(),
        ordered
    );

    let mut shot = shots[0].clone();
    shot.brief.notes = "批准后的非审片字段编辑".into();
    let edit = scene.req(Action::Put {
        shot: Box::new(shot),
    });
    reads.store(0, Ordering::Relaxed);
    let saved = scene.run(&edit).unwrap();
    assert_eq!(reads.load(Ordering::Relaxed), 1);
    assert_eq!(saved.review_evidence, graph.review_evidence);
}

#[test]
fn edit_exchange_seals_real_saved_shots_and_reports_offline_media() {
    use super::exchange::{self, Rate};
    let mut scene = Scene::new();
    for i in 1..=3 {
        let mut shot = scene.shot();
        shot.title = format!("旧站 · 镜头 {i} 🎬");
        shot.duration_ms = Some(62);
        let request = scene.req(Action::Put {
            shot: Box::new(shot),
        });
        scene.run(&request).unwrap();
    }
    let request = exchange::Request {
        project_id: scene.f.project.clone(),
        work_id: scene.f.work.id.clone(),
        document_id: scene.f.work.document_id.clone(),
        shot_revision: scene.graph().revision,
        rate: Some(Rate {
            numerator: 24,
            denominator: 1,
        }),
        purpose: None,
    };
    let render = |scene: &Scene| {
        exchange::render(&scene.f.db, &scene.f.project, &request, |file, full| {
            crate::asset_library::fixture::inspect_edit_media(scene.f.root.path(), file, full)
        })
    };
    let first = render(&scene).unwrap();
    let seal = first.preview.seal.clone().unwrap();
    let (name, bytes) = first.into_publication(&seal).unwrap();
    assert!(name.starts_with("edit-timeline-") && name.ends_with(".otio"));
    let text = String::from_utf8(bytes).unwrap();
    assert!(!text.contains("target_url"));
    assert!(!text.contains(scene.f.root.path().to_str().unwrap()));
    let value: Value = serde_json::from_str(&text).unwrap();
    let clips = value["tracks"]["children"][0]["children"]
        .as_array()
        .unwrap();
    assert_eq!(
        clips
            .iter()
            .map(|clip| clip["source_range"]["duration"]["value"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [1, 2, 1]
    );
    assert_eq!(clips[0]["name"], "旧站 · 镜头 1 🎬");
    assert_eq!(
        clips[0]["media_references"]["DEFAULT_MEDIA"]["OTIO_SCHEMA"],
        "MissingReference.1"
    );
    assert_eq!(
        clips[0]["metadata"]["vss"]["pinnedMedia"][0]["versionId"],
        scene.f.version
    );
    assert_eq!(
        clips[0]["metadata"]["vss"]["pinnedMedia"][0]["fileState"],
        "hash_verified"
    );
    assert_eq!(
        clips[0]["metadata"]["vss"]["pinnedMedia"][0]["registeredSha256"]
            .as_str()
            .unwrap()
            .len(),
        64
    );
    let relative: String = scene
        .f
        .db
        .query_row(
            "SELECT relative_path FROM assets WHERE id=?1",
            [&scene.f.asset],
            |row| row.get(0),
        )
        .unwrap();
    std::fs::remove_file(scene.f.root.path().join(relative)).unwrap();
    let offline = render(&scene).unwrap();
    assert_ne!(offline.preview.seal.as_deref(), Some(seal.as_str()));
    assert_eq!(
        offline.into_publication(&seal).unwrap_err(),
        "REVISION_CONFLICT"
    );
}

#[test]
fn edit_exchange_blocks_unknown_duration_and_zero_frame_clips() {
    use super::exchange::{self, Rate};
    let mut scene = Scene::new();
    let mut shot = scene.shot();
    shot.duration_ms = None;
    shot.production_status = "draft".into();
    let create = scene.req(Action::Put {
        shot: Box::new(shot.clone()),
    });
    scene.run(&create).unwrap();
    let preview = |scene: &Scene| {
        let request = exchange::Request {
            project_id: scene.f.project.clone(),
            work_id: scene.f.work.id.clone(),
            document_id: scene.f.work.document_id.clone(),
            shot_revision: scene.graph().revision,
            rate: Some(Rate {
                numerator: 24,
                denominator: 1,
            }),
            purpose: None,
        };
        let result =
            exchange::render(&scene.f.db, &scene.f.project, &request, |_, _| Ok(())).unwrap();
        assert!(result.preview.seal.is_none());
        json!(result.preview)
    };
    assert_eq!(preview(&scene)["clips"][0]["issue"], "镜头时长未定。");
    shot.duration_ms = Some(1);
    let shorter = scene.req(Action::Put {
        shot: Box::new(shot),
    });
    scene.run(&shorter).unwrap();
    assert_eq!(
        preview(&scene)["clips"][0]["issue"],
        "在所选帧率下不足一帧。"
    );
}

#[test]
fn production_preflight_checks_all_fixed_media_and_cannot_publish_an_exchange() {
    use super::exchange::{self, Purpose};
    let mut scene = Scene::new();
    let mut first = scene.shot();
    first.duration_ms = Some(1);
    let create = scene.req(Action::Put {
        shot: Box::new(first.clone()),
    });
    scene.run(&create).unwrap();
    let mut second = scene.shot();
    second.production_status = "draft".into();
    second.duration_ms = None;
    second.pins.clear();
    let create = scene.req(Action::Put {
        shot: Box::new(second.clone()),
    });
    let saved = scene.run(&create).unwrap();
    let request = exchange::Request {
        project_id: scene.f.project.clone(),
        work_id: scene.f.work.id.clone(),
        document_id: scene.f.work.document_id.clone(),
        shot_revision: saved.revision,
        rate: None,
        purpose: Some(Purpose::ProductionPreflight),
    };
    let check = |scene: &Scene| {
        exchange::render(&scene.f.db, &scene.f.project, &request, |file, full| {
            crate::asset_library::fixture::inspect_edit_media(scene.f.root.path(), file, full)
        })
    };
    let result = check(&scene).unwrap();
    let preview = json!(result.preview);
    assert_eq!(preview["shotRevision"], saved.revision);
    assert_eq!(preview["clips"][0]["shotId"], first.id);
    assert_eq!(preview["clips"][1]["shotId"], second.id);
    assert!(preview["clips"][0]["issue"].is_null());
    assert_eq!(preview["clips"][1]["issue"], "镜头时长未定。");
    assert_eq!(preview["clips"][0]["offlinePins"], 0);
    assert_eq!(
        result.into_publication(&"a".repeat(64)).unwrap_err(),
        "EDIT_EXCHANGE_BLOCKED"
    );
    let relative: String = scene
        .f
        .db
        .query_row(
            "SELECT relative_path FROM assets WHERE id=?1",
            [&scene.f.asset],
            |row| row.get(0),
        )
        .unwrap();
    std::fs::remove_file(scene.f.root.path().join(relative)).unwrap();
    let preview = json!(check(&scene).unwrap().preview);
    assert_eq!(preview["clips"][0]["offlinePins"], 1);
    assert_eq!(preview["clips"][0]["pinProblems"][0]["state"], "missing");
    assert_eq!(
        preview["clips"][0]["pinProblems"][0]["versionId"],
        scene.f.version
    );
    assert_eq!(scene.graph(), saved);
    let reorder = scene.req(Action::Move {
        id: second.id,
        before_id: Some(first.id),
    });
    scene.run(&reorder).unwrap();
    assert_eq!(check(&scene).err().as_deref(), Some("REVISION_CONFLICT"));
}
