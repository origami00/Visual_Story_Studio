use super::*;
use crate::{events, ids, manuscripts::Work, save, studio_tests, worldbook};
use rusqlite::params;
use serde_json::json;

fn write(db: &mut Connection, project: &str, actor: &str, doc: &str, edit: Value) -> String {
    let snapshot = worldbook::load(db, project).unwrap().snapshot;
    let request=serde_json::from_value(json!({"projectId":project,"commandId":ids::new_id().unwrap(),"snapshot":snapshot,"edit":edit})).unwrap();
    worldbook::commit(db, project, actor, doc, request)
        .unwrap()
        .receipt
        .record_id
}
fn seed(db: &mut Connection, p: &str, a: &str, work: &Work) {
    let d = &work.document_id;
    let wf = json!({"name":"回铃湾","description":"初录时只有半圈灯标。","worldType":"main","parentWorldId":null});
    let world = write(
        db,
        p,
        a,
        d,
        json!({"kind":"saveWorld","worldId":null,"revision":null,"fields":wf}),
    );
    let mut wf2 = wf;
    wf2["description"] = json!("校勘后已有两圈灯标。");
    write(
        db,
        p,
        a,
        d,
        json!({"kind":"saveWorld","worldId":world,"revision":1,"fields":wf2}),
    );
    let rf = json!({"ruleScope":"world","worldId":world,"timelineId":null,"ruleSetId":"回声","name":"回铃条例","description":"收到三响才登记。","conditionValues":{"响":3},"consequenceValues":{"登记":true},"inheritanceMode":"inherit","supersedesRuleId":null,"priority":1});
    let rule = write(
        db,
        p,
        a,
        d,
        json!({"kind":"saveRule","ruleId":null,"revision":null,"fields":rf}),
    );
    let mut rf2 = rf;
    rf2["description"] = json!("驻站记录员核对三响。");
    write(
        db,
        p,
        a,
        d,
        json!({"kind":"saveRule","ruleId":rule,"revision":1,"fields":rf2}),
    );
    let fields = json!({"name":"逆响簿","description":"首批记录只抄录西湾。","entityType":"信物","worldId":world,"attributes":[],"sources":["值更底本"]});
    let prop = write(
        db,
        p,
        a,
        d,
        json!({"kind":"propose","entityId":null,"baseRevision":null,"fields":fields}),
    );
    write(
        db,
        p,
        a,
        d,
        json!({"kind":"requestReview","proposalId":prop,"revision":1,"entityId":null,"baseRevision":null}),
    );
    let entity = write(
        db,
        p,
        a,
        d,
        json!({"kind":"confirm","proposalId":prop,"revision":2,"entityId":null,"baseRevision":null}),
    );
    let mut second = fields.clone();
    second["description"] = json!("两湾采用分栏登记。");
    let amendment = write(
        db,
        p,
        a,
        d,
        json!({"kind":"propose","entityId":entity,"baseRevision":1,"fields":second}),
    );
    write(
        db,
        p,
        a,
        d,
        json!({"kind":"requestReview","proposalId":amendment,"revision":1,"entityId":entity,"baseRevision":1}),
    );
    write(
        db,
        p,
        a,
        d,
        json!({"kind":"confirm","proposalId":amendment,"revision":2,"entityId":entity,"baseRevision":1}),
    );
    let mut other = fields;
    other["description"] = json!("未经证实的北湾附录。");
    let rejected = write(
        db,
        p,
        a,
        d,
        json!({"kind":"propose","entityId":entity,"baseRevision":2,"fields":other}),
    );
    write(
        db,
        p,
        a,
        d,
        json!({"kind":"reject","proposalId":rejected,"revision":1,"entityId":entity,"baseRevision":2}),
    );
    let event = ids::new_id().unwrap();
    let fact = json!({"id":event,"title":"交接逆响簿","description":"第一个保管人签收。","eventCategory":"交接","narrativeFunctions":["伏笔"],"importance":3});
    for (expected, description) in [(0, "第一个保管人签收。"), (1, "双岸保管人共同签收。")]
    {
        let mut next = fact.clone();
        next["description"] = json!(description);
        let request=serde_json::from_value(json!({"projectId":p,"documentId":d,"commandId":ids::new_id().unwrap(),"expectedRevision":expected,"action":{"kind":"putEvent","event":next}})).unwrap();
        events::mutate(db, p, a, &request).unwrap();
    }
    write(
        db,
        p,
        a,
        d,
        json!({"kind":"use","entityId":entity,"revision":2,"targetType":"storyEvent","targetId":event,"usageRole":"交接凭据","alias":"","contextNote":"签收时对照底本。"}),
    );
    write(
        db,
        p,
        a,
        d,
        json!({"kind":"use","entityId":entity,"revision":2,"targetType":"document","targetId":d,"usageRole":"底本","alias":"","contextNote":"在正文中记载。"}),
    );
    // Same spelling and current contents never supply a relationship or historic evidence.
    db.execute("INSERT INTO story_events(id,project_id,title,description,event_category,created_at,updated_at) VALUES(?1,?2,'交接逆响簿','另一份交接记录。','独立',1,1)",params![ids::new_id().unwrap(),p]).unwrap();
}

#[test]
fn receipts_sealed_versions_archived_documents_and_same_name_identity() {
    let (mut db, p) = studio_tests::migrated_memory();
    let a = ids::new_id().unwrap();
    let w = save::create_work(&mut db, &p, &a, "灯标底本", &ids::new_id().unwrap()).unwrap();
    seed(&mut db, &p, &a, &w);
    let second = save::create_work(&mut db, &p, &a, "附录", &ids::new_id().unwrap()).unwrap();
    db.execute(
        "UPDATE works SET archived_at=updated_at WHERE id=?1",
        [&w.id],
    )
    .unwrap();
    let read = |kind, id: Option<&str>| {
        serde_json::to_value(load(&db, &p, &a, &second.document_id, kind, id).unwrap()).unwrap()
    };
    for kind in [Kind::World, Kind::Rule] {
        let trace = read(kind, None);
        let v = trace["versions"].as_array().unwrap();
        assert_eq!(v.len(), 2);
        assert!(v.iter().all(|v| v["verified"] == true));
        assert_eq!(v[0]["revision"], 1);
        assert_eq!(v[1]["revision"], 2);
    }
    let entity = read(Kind::Entity, None);
    assert_eq!(entity["versions"].as_array().unwrap().len(), 2);
    assert_ne!(
        entity["versions"][0]["proposalId"],
        entity["versions"][1]["proposalId"]
    );
    let sealed = &entity["versions"][0];
    assert_eq!(sealed["source"], "sealed");
    assert_eq!(sealed["verified"], true);
    let prop = read(Kind::Proposal, Some(sealed["proposalId"].as_str().unwrap()));
    assert!(
        prop["versions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v["verified"] == true)
    );
    assert_eq!(prop["versions"].as_array().unwrap().len(), 3);
    assert_eq!(
        serde_json::from_str::<Value>(prop["current"].as_str().unwrap()).unwrap()["stage"],
        "confirmed"
    );
    let links = entity["links"].as_array().unwrap();
    assert!(
        links
            .iter()
            .any(|l| l["targetKind"] == "document" && l["archived"] == true)
    );
    let used = links.iter().find(|l| l["targetKind"] == "event").unwrap()["targetId"]
        .as_str()
        .unwrap();
    let event = read(Kind::Event, Some(used));
    assert_eq!(event["versions"][1]["verified"], true);
    assert!(
        event["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["targetId"] == entity["selectedId"])
    );
    let duplicate = event["choices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] != used)
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let legacy = read(Kind::Event, Some(duplicate));
    assert_eq!(legacy["versions"], json!([]));
    assert_eq!(legacy["links"], json!([]));
    assert!(load(&db, &p, &a, &w.document_id, Kind::World, None).is_err());
    assert!(load(&db, &p, &a, &second.document_id, Kind::World, Some(used)).is_err());
    let wrong_actor = serde_json::to_value(
        load(
            &db,
            &p,
            &ids::new_id().unwrap(),
            &second.document_id,
            Kind::World,
            None,
        )
        .unwrap(),
    )
    .unwrap();
    assert!(
        wrong_actor["versions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v["verified"] == false && v["fields"].is_null())
    );
}
#[test]
#[ignore = "stdin/stdout transport for real Chromium"]
fn chromium_transport() {
    studio_tests::serve_seeded(seed)
}
