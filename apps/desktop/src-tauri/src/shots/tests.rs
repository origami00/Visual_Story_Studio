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
        mutate(&mut self.f.db, &self.f.project, &self.f.actor, r)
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
                Ok(
                    json!({"assetId":s.f.asset,"versionId":s.f.version,"mimeType":"image/png","width":1,"height":1,
                    "bytesBase64":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII="}),
                )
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
