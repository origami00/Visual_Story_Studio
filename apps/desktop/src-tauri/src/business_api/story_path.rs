//! One disposable project. Drive the desktop from Chromium, close the database,
//! inspect it through the same services as --cli, execute a scoped mutation,
//! then verify the reopened file and a lost-receipt replay. No real user grants.
use super::*;
use crate::{assembly, asset_library::fixture::Picker, manuscripts, screenplay, studio_tests};
use std::path::Path;

#[test]
#[ignore = "interactive synthetic author workflow driven by tests/studio-story-path.mjs"]
fn author_workflow() {
    studio_tests::run_chromium_transport(
        Picker::default(),
        |db, project, actor, first| {
            save::create_work(db, project, actor, "第二部", &ids::new_id().unwrap()).unwrap();
            // The first authored chapter is the most recently edited work.
            save::save(
                db,
                project,
                actor,
                save::Edit {
                    document: &first.document_id,
                    chapter: Some(&first.chapters[0].id),
                    expected: 1,
                    text: "旧站序言。",
                    command: &ids::new_id().unwrap(),
                },
            )
            .unwrap();
        },
        inspect_after_close,
    );
}

fn rows<'a>(view: &'a Value, key: &str) -> &'a [Value] {
    view["collections"][key]["items"].as_array().unwrap()
}

fn inspect_after_close(path: &Path, project: &str, actor: &str, work: &manuscripts::Work) {
    let mut db = studio_tests::connect(path);
    let node: String = db
        .query_row(
            "SELECT id FROM story_nodes WHERE work_id=?1 AND title='雨夜进站'",
            [&work.id],
            |r| r.get(0),
        )
        .unwrap();
    let script:String=db.query_row("SELECT id FROM documents WHERE work_id=?1 AND title='站台改编' AND document_type='screenplay'",[&work.id], |r|r.get(0)).unwrap();
    let graph = inspect::node(&db, project, &work.id, &node, None).unwrap();
    let script_view = inspect::node(&db, project, &work.id, &node, Some(&script)).unwrap();
    assert_eq!(rows(&script_view, "documentLinks").len(), 1);
    assert_eq!(rows(&script_view, "documentLinks")[0]["documentId"], script);
    let title = "站台改编 · 复核稿";
    let original = read_document(&db, project, &script).unwrap();
    let request = Rename::new(
        project.to_owned(),
        script.clone(),
        title.into(),
        original.revision,
        ids::new_id().unwrap(),
    )
    .unwrap();
    let run = |db: &mut Connection, purpose| {
        let observed = read_document(db, project, &script).unwrap();
        let lease = "synthetic-review";
        let approval = approve(lease, actor, purpose, &request, observed, |d| {
            d.id == script && d.work_id == work.id
        })
        .unwrap();
        operate(db, project, lease, actor, purpose, &request, approval)
            .unwrap()
            .unwrap()
    };
    let receipt = run(&mut db, Purpose::Execute);
    assert!(!receipt.replayed);
    drop(db);
    let mut db = studio_tests::connect(path);
    let retry = run(&mut db, Purpose::Recover);
    assert!(retry.replayed);
    assert_eq!(receipt.result_json, retry.result_json);
    let reviewed = read_document(&db, project, &script).unwrap();
    assert_eq!(reviewed.title, title);
    assert_eq!(reviewed.revision, original.revision + 1);
    let after = inspect::node(&db, project, &work.id, &node, None).unwrap();
    assert_ne!(graph["fingerprint"], after["fingerprint"]);
    for key in [
        "variants",
        "presentations",
        "appearances",
        "eventTimes",
        "eventRelations",
        "stateChanges",
        "assetLinks",
        "maps",
        "boardPins",
    ] {
        assert_eq!(rows(&graph, key), rows(&after, key), "{key}");
    }
    assert!(
        rows(&after, "documentLinks")
            .iter()
            .any(|v| v["documentId"] == script && v["documentTitle"] == title)
    );
    assert_eq!(
        screenplay::get(&db, project, &script).unwrap().lines[0].text,
        "站台灯火熄灭。"
    );
    verify_story(&db, project, &work.id, &node, &after);
}

fn verify_story(db: &Connection, project: &str, work: &str, node: &str, graph: &Value) {
    assert_eq!(graph["collections"].as_object().unwrap().len(), 19);
    assert_eq!(rows(graph, "presentations").len(), 1);
    assert_eq!(rows(graph, "eventRelations").len(), 1);
    assert_eq!(rows(graph, "eventTimes").len(), 2);
    assert_eq!(rows(graph, "appearances").len(), 1);
    assert_eq!(rows(graph, "stateChanges").len(), 1);
    let change = &rows(graph, "stateChanges")[0];
    assert_eq!(
        change["characterId"],
        rows(graph, "appearances")[0]["characterId"]
    );
    assert_eq!(
        change["eventId"],
        rows(graph, "presentations")[0]["eventId"]
    );
    assert!(
        rows(graph, "eventTimes")
            .iter()
            .any(|e| e["id"] == change["effectiveEventTimeId"])
    );
    let links = rows(graph, "assetLinks");
    let locations = rows(graph, "maps");
    assert_eq!(links.len(), 5);
    assert_eq!(locations.len(), 3);
    for kind in ["storyNode", "character", "storyEvent"] {
        let link = links.iter().find(|v| v["targetType"] == kind).unwrap();
        let marker = locations.iter().find(|v| v["targetType"] == kind).unwrap();
        assert_eq!(link["targetId"], marker["targetId"]);
        assert_eq!(link["assetVersionId"], marker["assetVersionId"]);
        assert_eq!(link["assetVersion"], 1);
        assert!(marker["markerId"].is_string());
    }
    assert_eq!(rows(graph, "variants").len(), 3);
    let catalog = json!(assembly::list(db, project, work).unwrap());
    let mix = &catalog["documents"][0];
    assert_eq!(mix["title"], "旅程选编");
    let placements = mix["placements"].as_array().unwrap();
    assert_eq!(placements.len(), 2);
    assert_ne!(placements[0]["variantId"], placements[1]["variantId"]);
    for placement in placements {
        assert_eq!(placement["nodeId"], node);
        assert!(
            rows(graph, "documentLinks")
                .iter()
                .any(|v| v["documentId"] == mix["documentId"]
                    && v["variantId"] == placement["variantId"])
        );
    }
    for (sql, count) in [
        ("SELECT count(*) FROM works", 2),
        ("SELECT count(*) FROM worlds", 2),
        ("SELECT count(DISTINCT world_id) FROM timelines", 2),
        (
            "SELECT count(*) FROM setting_rules r JOIN worlds w ON w.id=r.world_id WHERE w.name='北岸' AND r.name='夜间停靠'",
            1,
        ),
        (
            "SELECT count(*) FROM lore_entities WHERE name='北岸旧站'",
            1,
        ),
        ("SELECT count(*) FROM character_arcs", 1),
        (
            "SELECT count(*) FROM curve_points p JOIN story_nodes n ON p.node_id=n.id WHERE n.title='雨夜进站' AND p.value=8.5",
            1,
        ),
        ("SELECT count(*) FROM pragma_foreign_key_check", 0),
    ] {
        assert_eq!(
            db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap(),
            count,
            "{sql}"
        );
    }
    assert_eq!(
        db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
}
