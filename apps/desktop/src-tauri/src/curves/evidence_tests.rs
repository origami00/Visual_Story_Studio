use super::*;
use crate::{character_arcs, manuscripts::Work, project::structure, save, studio_tests};

fn id(n: u32) -> String {
    format!("81980833-8284-4331-8777-{n:012}")
}

fn skeleton(db: &Connection, p: &str, actor: &str, w: &Work, action: Value) -> Value {
    let base = json!({"workId":w.id,"documentId":w.document_id});
    let view = structure::test_dispatch(db, p, actor, "structure_read", &base).unwrap();
    structure::test_dispatch(db,p,actor,"structure_edit",&json!({"request":{"workId":w.id,"documentId":w.document_id,"commandId":ids::new_id().unwrap(),"expectedRevision":view["revision"],"action":action}})).unwrap()
}
fn node(
    db: &Connection,
    p: &str,
    a: &str,
    w: &Work,
    level: &Value,
    parent: Option<&str>,
    title: &str,
) -> String {
    skeleton(db,p,a,w,json!({"kind":"create","levelId":level,"parentId":parent,"data":{"title":title,"summary":"","notes":"","attributes":{}}}))["selectedId"].as_str().unwrap().into()
}
fn curve(db: &Connection, p: &str, a: &str, w: &Work, action: Value) -> Value {
    let v = read(db, p, &w.document_id, &w.id).unwrap();
    let r=serde_json::from_value(json!({"projectId":p,"documentId":w.document_id,"workId":w.id,"commandId":ids::new_id().unwrap(),"expectedRevision":v.revision,"expectedStructureRevision":v.structure_revision,"action":action})).unwrap();
    json!(mutate(db, p, a, &r, || Ok(())).unwrap())
}

pub(super) fn seed(db: &mut Connection, p: &str, a: &str, w: &Work) {
    let t = skeleton(
        db,
        p,
        a,
        w,
        json!({"kind":"createTemplate","name":"信号簿结构","description":"","levels":["册","段","场"]}),
    );
    let levels = &t["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == t["templateId"])
        .unwrap()["levels"];
    let root = node(db, p, a, w, &levels[0]["id"], None, "夜航簿");
    let sample = node(db, p, a, w, &levels[1]["id"], Some(&root), "验灯");
    let _gap = node(db, p, a, w, &levels[1]["id"], Some(&root), "空泊");
    let scene = node(db, p, a, w, &levels[2]["id"], Some(&sample), "后桅交接");
    let v = curve(
        db,
        p,
        a,
        w,
        json!({"kind":"createDefinition","data":{"templateId":null,"name":"值更张力","metricType":"自定","description":"","scaleMin":0,"scaleMax":10,"aggregationMethod":"mean","direction":"higher","applicableLevelTypes":["container","terminal"]}}),
    );
    let definition = &v["definitions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "值更张力")
        .unwrap()["id"];
    let v = curve(
        db,
        p,
        a,
        w,
        json!({"kind":"createSeries","parentNodeId":root,"definitionId":definition,"name":"夜航记录"}),
    );
    curve(
        db,
        p,
        a,
        w,
        json!({"kind":"setPoints","seriesId":v["series"][0]["id"],"points":[{"nodeId":sample,"value":4.25,"weight":1,"locked":true,"annotation":"作者实填","isTurningPoint":false}]}),
    );
    let tx = db.transaction().unwrap();
    for (n, name) in [(1, "照看人"), (2, "听铃人"), (3, "照看人")] {
        tx.execute("INSERT INTO characters(id,project_id,name,character_type,created_at,updated_at) VALUES(?,?,?,'记录人',1,1)",params![id(n),p,name]).unwrap();
        tx.execute("INSERT INTO character_work_links(id,project_id,character_id,work_id,usage_role,created_at,updated_at) VALUES(?,?,?,?,'船员',1,1)",params![id(n+10),p,id(n),w.id]).unwrap();
    }
    tx.execute("INSERT INTO story_events(id,project_id,title,event_category,created_at,updated_at) VALUES(?,?,'补录第三盏灯','交接',1,1)",params![id(20),p]).unwrap();
    tx.execute("INSERT INTO event_work_links(id,project_id,event_id,work_id,usage_role,created_at,updated_at) VALUES(?,?,?,?,'referenced',1,1)",params![id(21),p,id(20),w.id]).unwrap();
    for (n, label) in [(22, "值更回读"), (23, "港口复述")] {
        tx.execute("INSERT INTO event_presentations(id,project_id,event_work_link_id,event_id,work_id,node_id,presentation_type,viewpoint_character_id,reveal_order,created_at,updated_at)
            VALUES(?,?,?,?,?,?,?,?,?,1,1)",params![id(n),p,id(21),id(20),w.id,scene,label,id(2),n-21]).unwrap();
    }
    tx.execute("INSERT INTO story_node_character_links(id,project_id,work_id,node_id,character_work_link_id,character_id,description,created_at,updated_at)
        VALUES(?,?,?,?,?,?,'现场签收灯册',1,1)",params![id(25),p,w.id,scene,id(11),id(1)]).unwrap();
    tx.commit().unwrap();
    for (rev,action) in [
        json!({"kind":"putState","state":{"id":id(30),"characterId":id(1),"stateCategory":"职责","stateName":"看灯资格","description":"","valueType":"string"}}),
        json!({"kind":"appendChange","change":{"id":id(31),"characterId":id(1),"stateId":id(30),"eventId":id(20),"beforeValue":"见习","afterValue":"守灯","changeDescription":"由两位值更人联署。","importance":4,"effectiveEventTimeId":null,"transferId":null}}),
        json!({"kind":"putArc","arc":{"id":id(32),"characterId":id(1),"initialState":"替班","coreBelief":"有声为凭","centralConflict":"记录缺页","transformationDirection":"独立值更","finalState":"守灯","arcType":"接任"}})
    ].into_iter().enumerate(){
        let request=serde_json::from_value(json!({"projectId":p,"documentId":w.document_id,"workId":w.id,"expectedRevision":rev,"commandId":ids::new_id().unwrap(),"action":action})).unwrap();
        character_arcs::mutate(db,a,&request).unwrap();
    }
}

#[test]
fn sample_evidence_keeps_source_identity_work_scope_and_missing_scores() {
    let (mut db, p) = studio_tests::migrated_memory();
    let a = ids::new_id().unwrap();
    let w = save::create_work(&mut db, &p, &a, "夜航录", &ids::new_id().unwrap()).unwrap();
    seed(&mut db, &p, &a, &w);
    let other = save::create_work(&mut db, &p, &a, "陆岸", &ids::new_id().unwrap()).unwrap();
    let series = read(&db, &p, &w.document_id, &w.id).unwrap().series[0]
        .id
        .clone();
    let template = skeleton(
        &db,
        &p,
        &a,
        &other,
        json!({"kind":"createTemplate","name":"陆岸结构","description":"","levels":["部","场"]}),
    );
    let levels = &template["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == template["templateId"])
        .unwrap()["levels"];
    let foreign_parent = node(&db, &p, &a, &other, &levels[0]["id"], None, "陆岸卷");
    let foreign_node = node(
        &db,
        &p,
        &a,
        &other,
        &levels[1]["id"],
        Some(&foreign_parent),
        "陆岸办公室",
    );
    let definition = read(&db, &p, &w.document_id, &w.id).unwrap().series[0]
        .definition_id
        .clone();
    let foreign = curve(
        &db,
        &p,
        &a,
        &other,
        json!({"kind":"createSeries","parentNodeId":foreign_parent,"definitionId":definition,"name":"陆岸记录"}),
    );
    db.execute("INSERT INTO event_work_links(id,project_id,event_id,work_id,usage_role,created_at,updated_at) VALUES(?,?,?,?,'adapted',1,1)",params![id(90),p,id(20),other.id]).unwrap();
    db.execute("INSERT INTO event_presentations(id,project_id,event_work_link_id,event_id,work_id,node_id,presentation_type,created_at,updated_at) VALUES(?,?,?,?,?,?,'陆岸改编',1,1)",params![id(91),p,id(90),id(20),other.id,foreign_node]).unwrap();
    db.execute("INSERT INTO character_arcs(id,project_id,work_id,character_id,initial_state,final_state,arc_type,created_at,updated_at) VALUES(?,?,?,?,'陆岸初始','陆岸终局','陆岸改编',1,1)",params![id(92),p,other.id,id(1)]).unwrap();
    let other_view = json!(
        evidence::load(
            &db,
            &p,
            &other.document_id,
            &other.id,
            foreign["series"][0]["id"].as_str().unwrap(),
            Some(&id(1))
        )
        .unwrap()
    );
    let other_items = other_view["samples"][0]["items"].as_array().unwrap();
    assert_eq!(other_items.len(), 2);
    assert!(
        other_items
            .iter()
            .all(|i| i["presentationId"] == id(91) && i["nodeId"] == foreign_node)
    );
    assert_eq!(other_view["arcs"].as_array().unwrap().len(), 1);
    assert_eq!(other_view["arcs"][0]["id"], id(92));
    let get = |person: Option<&str>| {
        json!(evidence::load(&db, &p, &w.document_id, &w.id, &series, person).unwrap())
    };
    let one = get(Some(&id(1)));
    assert_eq!(one["samples"][0]["title"], "验灯");
    let displayed = one["samples"][0]["items"].as_array().unwrap();
    assert_eq!(displayed.len(), 5);
    assert!(displayed.iter().all(|i| i["nodeTitle"] == "后桅交接"));
    assert_eq!(
        displayed
            .iter()
            .filter(|i| i["kind"] == "stateChange")
            .count(),
        2
    );
    assert!(one["samples"][1]["pointId"].is_null());
    assert_eq!(one["samples"][1]["items"], json!([]));
    assert_eq!(one["arcs"][0]["id"], id(32));
    let pov = get(Some(&id(2)));
    assert_eq!(pov["samples"][0]["items"].as_array().unwrap().len(), 2);
    assert_eq!(pov["arcs"], json!([]));
    assert_eq!(get(Some(&id(3)))["samples"][0]["items"], json!([]));
    assert!(evidence::load(&db, &p, &other.document_id, &other.id, &series, None).is_err());
    assert!(evidence::load(&db, &p, &other.document_id, &w.id, &series, None).is_err());
    // Imported/legacy nodes may carry only an archived status. Crossing one must not collect live descendants.
    db.execute(
        "UPDATE story_nodes SET status='archived' WHERE title='验灯'",
        [],
    )
    .unwrap();
    let archived = get(None);
    assert_eq!(archived["samples"].as_array().unwrap().len(), 2);
    assert_eq!(archived["samples"][0]["archived"], true);
    assert_eq!(
        read(&db, &p, &w.document_id, &w.id).unwrap().points[0].value,
        4.25
    );
    assert_eq!(archived["samples"][0]["items"], json!([]));
    db.execute(
        "UPDATE story_nodes SET status='active' WHERE title='验灯'",
        [],
    )
    .unwrap();
    db.execute(
        "UPDATE event_presentations SET deleted_at=updated_at,revision=revision+1 WHERE id=?1",
        [id(22)],
    )
    .unwrap();
    assert_eq!(
        get(None)["samples"][0]["items"].as_array().unwrap().len(),
        3
    );
    assert!(
        db.execute(
            "UPDATE event_work_links SET status='archived' WHERE id=?1",
            [id(21)]
        )
        .is_err()
    );
    db.execute(
        "UPDATE event_presentations SET deleted_at=updated_at,revision=revision+1 WHERE id=?1",
        [id(23)],
    )
    .unwrap();
    db.execute(
        "UPDATE event_work_links SET status='archived' WHERE id=?1",
        [id(21)],
    )
    .unwrap();
    assert_eq!(
        get(None)["samples"][0]["items"].as_array().unwrap().len(),
        1
    );
    assert!(
        db.execute(
            "UPDATE character_work_links SET status='archived' WHERE id=?1",
            [id(11)]
        )
        .is_err()
    );
    db.execute("UPDATE story_node_character_links SET deleted_at=updated_at,revision=revision+1 WHERE id=?1",[id(25)]).unwrap();
    db.execute(
        "UPDATE character_work_links SET status='archived' WHERE id=?1",
        [id(11)],
    )
    .unwrap();
    assert_eq!(get(None)["samples"][0]["items"], json!([]));
    let recorded = read(&db, &p, &w.document_id, &w.id).unwrap();
    assert_eq!(recorded.points.len(), 1);
    assert_eq!(recorded.points[0].value, 4.25);
    assert!(recorded.points[0].locked);
}
#[test]
#[ignore = "stdin/stdout transport for real Chromium"]
fn chromium_transport() {
    studio_tests::serve_seeded(seed)
}
