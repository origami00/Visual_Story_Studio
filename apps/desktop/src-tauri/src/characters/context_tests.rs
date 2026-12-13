use super::context::load;
use crate::{ids, manuscripts::Work, save};
use rusqlite::{Connection, params};
use serde_json::json;

fn id(n: usize) -> String {
    format!("00110011-2222-4333-8444-{n:012}")
}
fn seed(db: &mut Connection, p: &str, actor: &str, first: &Work) {
    let second = save::create_work(db, p, actor, "雾港", &ids::new_id().unwrap()).unwrap();
    let tx = db.transaction().unwrap();
    for (n, name) in [(1, "林渡"), (2, "林渡"), (3, "罗岑")] {
        tx.execute("INSERT INTO characters(id,project_id,name,character_type,description,created_at,updated_at)
            VALUES(?,?,?,'虚构',?,1,1)",params![id(n),p,name,format!("档案 {n}")]).unwrap();
    }
    for (n, c, work, alias) in [
        (4, 1, &first.id, "北港守渡人"),
        (5, 1, &second.id, "南线领航员"),
        (6, 2, &first.id, "同名商人"),
    ] {
        tx.execute("INSERT INTO character_work_links(id,project_id,character_id,work_id,usage_role,display_name,created_at,updated_at)
            VALUES(?,?,?,?,'配角',?,1,1)",params![id(n),p,id(c),work,alias]).unwrap();
    }
    for (n, name) in [
        (11, "交接钥匙"),
        (12, "潮线转移"),
        (13, "约定结束"),
        (14, "商船抵达"),
        (15, "节点中的别事"),
    ] {
        tx.execute(
            "INSERT INTO story_events(id,project_id,title,event_category,created_at,updated_at)
            VALUES(?,?,?,'情节',1,1)",
            params![id(n), p, name],
        )
        .unwrap();
    }
    for (n, e, w) in [
        (21, 11, &first.id),
        (22, 12, &first.id),
        (23, 13, &first.id),
        (24, 12, &second.id),
        (25, 14, &first.id),
        (26, 15, &first.id),
    ] {
        tx.execute("INSERT INTO event_work_links(id,project_id,event_id,work_id,usage_role,created_at,updated_at)
            VALUES(?,?,?,?,'primary',1,1)",params![id(n),p,id(e),w]).unwrap();
    }
    for (n, l, world, line) in [(31, 33, "北岸", "旧港线"), (32, 34, "南岛", "镜像线")] {
        tx.execute("INSERT INTO worlds(id,project_id,name,world_type,created_at,updated_at) VALUES(?,?,?,'parallel',1,1)",params![id(n),p,world]).unwrap();
        tx.execute("INSERT INTO timelines(id,project_id,world_id,name,time_model,created_at,updated_at) VALUES(?,?,?,?,'linear',1,1)",params![id(l),p,id(n),line]).unwrap();
    }
    for (n, e, l, tick, stamp) in [
        (41, 11, 33, 10, "晨汐"),
        (42, 12, 33, 20, "北岸正午"),
        (43, 13, 33, 30, "晚汐"),
        (44, 12, 34, 2, "南岛黎明"),
        (45, 14, 34, 8, "商人时刻"),
    ] {
        tx.execute("INSERT INTO event_times(id,project_id,event_id,timeline_id,start_value_json,time_precision,local_time_label,created_at,updated_at)
          VALUES(?,?,?,?,?,'exact',?,1,1)",params![id(n),p,id(e),id(l),json!({"schemaVersion":1,"tick":tick}).to_string(),stamp]).unwrap();
    }
    for (n, e, sl, tl, st, tt) in [(46, 12, 33, 34, 42, 44), (47, 12, 34, 33, 44, 42)] {
        tx.execute("INSERT INTO timeline_transfers(id,project_id,source_world_id,target_world_id,source_timeline_id,target_timeline_id,trigger_event_id,
          transfer_type,source_event_time_id,target_event_time_id,created_at,updated_at) VALUES(?,?,?,?,?,?,?,'渡海',?,?,1,1)",
          params![id(n),p,id(if sl==33{31}else{32}),id(if tl==34{32}else{31}),id(sl),id(tl),id(e),id(st),id(tt)]).unwrap();
    }
    for (n, c, name) in [(51, 1, "职责"), (52, 2, "商号"), (53, 1, "念头")] {
        tx.execute("INSERT INTO character_states(id,project_id,character_id,state_category,state_name,value_type,created_at,updated_at)
          VALUES(?,?,?,'身份',?,'string',1,1)",params![id(n),p,id(c),name]).unwrap();
    }
    for (n, c, d, e, t, l, tr, value) in [
        (61, 1, 51, 11, Some(41), Some(33), None, "守渡"),
        (62, 1, 51, 12, Some(44), Some(34), Some(46), "领航"),
        (63, 2, 52, 14, Some(45), Some(34), None, "南岛商号"),
        (64, 1, 53, 12, None, None, None, "犹疑"),
    ] {
        tx.execute("INSERT INTO state_changes(id,project_id,character_id,state_id,event_id,effective_event_time_id,effective_timeline_id,transfer_id,
            before_value_json,after_value_json,importance,created_at) VALUES(?,?,?,?,?,?,?,?,'null',?,3,1)",
            params![id(n),p,id(c),id(d),id(e),t.map(id),l.map(id),tr.map(id),json!(value).to_string()]).unwrap();
    }
    tx.execute("INSERT INTO character_relations(id,project_id,source_character_id,target_character_id,relation_type,
        valid_from_event_id,valid_to_event_id,status,created_at,updated_at) VALUES(?,?,?,?,'领航约定',?,?,'ended',1,1)",
        params![id(71),p,id(1),id(3),id(11),id(13)]).unwrap();
    tx.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?,?,'合成结构',1,1)",params![id(81),p]).unwrap();
    tx.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,node_type,allow_children,created_at,updated_at) VALUES(?,?,1,'章','terminal',0,1,1)",params![id(82),id(81)]).unwrap();
    tx.execute(
        "UPDATE works SET structure_template_id=? WHERE id=?",
        params![id(81), first.id],
    )
    .unwrap();
    tx.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,created_at,updated_at) VALUES(?,?,?,?,'堤岸站台',1,1)",params![id(83),first.id,id(81),id(82)]).unwrap();
    tx.execute("INSERT INTO story_node_character_links(id,project_id,work_id,node_id,character_work_link_id,character_id,description,created_at,updated_at)
        VALUES(?,?,?,?,?,?,'站台上有明确出场',1,1)",params![id(84),p,first.id,id(83),id(4),id(1)]).unwrap();
    for (n, e, l, c) in [(85, 12, 22, Some(1)), (86, 15, 26, None)] {
        tx.execute("INSERT INTO event_presentations(id,project_id,event_work_link_id,event_id,work_id,node_id,presentation_type,viewpoint_character_id,
          reveal_order,created_at,updated_at) VALUES(?,?,?,?,?,?,'scene',?,7,1,1)", params![id(n),p,id(l),id(e),first.id,id(83),c.map(id)]).unwrap();
    }
    tx.execute("INSERT INTO inciting_incident_profiles(event_id,project_id,protagonist_id,created_at,updated_at) VALUES(?,?,?,1,1)",params![id(11),p,id(1)]).unwrap();
    tx.commit().unwrap();
    let tree = crate::project::structure::test_dispatch(
        db,
        p,
        actor,
        "structure_read",
        &json!({"workId":first.id,"documentId":first.document_id}),
    )
    .unwrap();
    assert_eq!(tree["nodes"][0]["id"], id(83));
}

#[test]
fn canonical_person_context_separates_names_works_frames_and_narrative_sources() {
    let (mut db, p) = crate::studio_tests::migrated_memory();
    let actor = ids::new_id().unwrap();
    let work = save::create_work(&mut db, &p, &actor, "远山", &ids::new_id().unwrap()).unwrap();
    seed(&mut db, &p, &actor, &work);
    let data = json!(load(&db, &p, &id(1)).unwrap());
    assert_eq!(data["cards"].as_array().unwrap().len(), 2);
    assert_eq!(data["times"].as_array().unwrap().len(), 4);
    assert_eq!(data["events"].as_array().unwrap().len(), 3);
    assert_eq!(data["changes"].as_array().unwrap().len(), 3);
    assert_eq!(data["transfers"].as_array().unwrap().len(), 1);
    assert_eq!(data["transfers"][0]["id"], id(46));
    assert_eq!(data["appearances"][0]["id"], id(84));
    assert_eq!(data["viewpoints"][0]["id"], id(85));
    assert_eq!(data["protagonists"][0]["eventId"], id(11));
    assert_eq!(data["relations"][0]["endEvent"], id(13));
    let other = json!(load(&db, &p, &id(2)).unwrap());
    assert_eq!(other["changes"].as_array().unwrap().len(), 1);
    assert_eq!(other["changes"][0]["state"], "商号");
    assert!(other["transfers"].as_array().unwrap().is_empty());
    assert!(load(&db, &ids::new_id().unwrap(), &id(1)).is_err());

    db.execute("INSERT INTO event_times(id,project_id,event_id,timeline_id,time_precision,local_time_label,created_at,updated_at)
        VALUES(?,?,?,?,'relative','节点旁证',1,1)",params![id(94),p,id(15),id(33)]).unwrap();
    for (edge, from, to) in [(95, 11, 12), (96, 12, 15), (97, 15, 11)] {
        db.execute("INSERT INTO time_relations(id,project_id,source_event_id,target_event_id,timeline_id,relation_type,created_at,updated_at)
            VALUES(?,?,?,?,?,'before',1,1)",params![id(edge),p,id(from),id(to),id(33)]).unwrap();
        let track = json!(load(&db, &p, &id(1)).unwrap());
        assert_eq!(
            track["cyclicOrderLines"],
            if edge == 97 {
                json!([id(33)])
            } else {
                json!([])
            }
        );
        assert_eq!(track["events"].as_array().unwrap().len(), 3);
        assert_eq!(track["timeRelations"].as_array().unwrap().len(), 1);
    }
}

#[test]
#[ignore = "private Chromium + SQLite fixture for the character context workspace"]
fn chromium_transport() {
    crate::studio_tests::serve_seeded(seed);
}
