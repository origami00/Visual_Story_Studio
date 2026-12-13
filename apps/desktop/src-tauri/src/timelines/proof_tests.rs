use super::*;
use crate::{ids, manuscripts::Work};

fn id(n: usize) -> String {
    format!("71839901-1221-4500-8899-{n:012}")
}
fn seed(db: &mut Connection, p: &str, actor: &str, first: &Work) {
    let second = save::create_work(db, p, actor, "潮汐手记", &ids::new_id().unwrap()).unwrap();
    let tx = db.transaction().unwrap();
    for (n, name) in [(1, "北堤"), (2, "镜海")] {
        tx.execute("INSERT INTO worlds(id,project_id,name,world_type,created_at,updated_at) VALUES(?,?,?,'parallel',1,1)",params![id(n),p,name]).unwrap();
        tx.execute("INSERT INTO timelines(id,project_id,world_id,name,time_model,created_at,updated_at) VALUES(?,?,?,?,'linear',1,1)",
            params![id(n+2),p,id(n),if n==1{"港钟线"}else{"回声线"}]).unwrap();
    }
    for (n, title) in [
        (11, "接到潮票"),
        (12, "寄回潮票"),
        (13, "白钟响起"),
        (14, "灰钟响起"),
        (15, "黑钟响起"),
        (16, "旧历残页"),
    ] {
        tx.execute("INSERT INTO story_events(id,project_id,title,event_category,created_at,updated_at) VALUES(?,?,?,'潮汐',1,1)",params![id(n),p,title]).unwrap();
        let tick = if n == 16 {
            json!({"schemaVersion":2,"tick":"旧历三候"})
        } else {
            json!({"schemaVersion":1,"tick":10*(n-10)})
        };
        tx.execute("INSERT INTO event_times(id,project_id,event_id,timeline_id,start_value_json,time_precision,local_time_label,created_at,updated_at)
          VALUES(?,?,?,?,?,'exact','港钟记录',1,1)",params![id(n+10),p,id(n),id(3),tick.to_string()]).unwrap();
    }
    tx.execute("INSERT INTO event_times(id,project_id,event_id,timeline_id,start_value_json,time_precision,local_time_label,created_at,updated_at)
        VALUES(?,?,?,?,'{\"schemaVersion\":1,\"tick\":2}','exact','镜海清晨',1,1)",params![id(27),p,id(12),id(4)]).unwrap();
    for (n, from, to) in [(31, 11, 12), (32, 13, 14), (33, 14, 15), (34, 15, 13)] {
        tx.execute("INSERT INTO time_relations(id,project_id,source_event_id,target_event_id,timeline_id,relation_type,created_at,updated_at)
          VALUES(?,?,?,?,?,'before',1,1)",params![id(n),p,id(from),id(to),id(3)]).unwrap();
    }
    for (n, from, to, canonical) in [(35, 11, 12, 1), (36, 12, 11, 0)] {
        tx.execute("INSERT INTO event_relations(id,project_id,source_event_id,target_event_id,relation_type,is_canonical,created_at,updated_at)
         VALUES(?,?,?,?,'促成',?,1,1)",params![id(n),p,id(from),id(to),canonical]).unwrap();
    }
    tx.execute("INSERT INTO timeline_transfers(id,project_id,source_world_id,target_world_id,source_timeline_id,target_timeline_id,trigger_event_id,
       transfer_type,source_event_time_id,target_event_time_id,created_at,updated_at) VALUES(?,?,?,?,?,?,?,'渡回',?,?,1,1)",
       params![id(37),p,id(1),id(2),id(3),id(4),id(12),id(22),id(27)]).unwrap();
    tx.execute("INSERT INTO causal_loops(id,project_id,name,loop_type,description,consistency_status,origin_status,created_at,updated_at)
       VALUES(?,?,'邮票闭环','self_consistent','同一张票','consistent','unresolved',1,1)",params![id(38),p]).unwrap();
    for (n, event) in [(39, 11), (40, 12)] {
        tx.execute("INSERT INTO causal_loop_events(id,loop_id,project_id,event_id,sequence_order,loop_role,created_at,updated_at) VALUES(?,?,?,?,?,'传递',1,1)",params![id(n),id(38),p,id(event),(n-38) as i64]).unwrap();
    }
    tx.execute("INSERT INTO temporal_rules(id,project_id,rule_scope,timeline_id,name,status,created_at,updated_at)
       VALUES(?,?,'timeline',?,'钟线计时约定','active',1,1)",params![id(41),p,id(3)]).unwrap();
    for (idx, work) in [first, &second].iter().enumerate() {
        let offset = 100 * idx;
        tx.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?,?,'潮票结构',1,1)",params![id(50+offset),p]).unwrap();
        tx.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,node_type,allow_children,created_at,updated_at)
            VALUES(?,?,1,'章','terminal',0,1,1)",params![id(51+offset),id(50+offset)]).unwrap();
        tx.execute(
            "UPDATE works SET structure_template_id=? WHERE id=?",
            params![id(50 + offset), work.id],
        )
        .unwrap();
        for (i, event) in [11, 12].into_iter().enumerate() {
            let node = id(53 + offset + i);
            tx.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at) VALUES(?,?,?,?,?,?,1,1)",
                params![node,work.id,id(50+offset),id(51+offset),if i==0{"堤岸邮局"}else{"镜海码头"},i as i64]).unwrap();
            tx.execute("INSERT INTO event_work_links(id,project_id,event_id,work_id,usage_role,created_at,updated_at) VALUES(?,?,?,?,'primary',1,1)",
                params![id(55+offset+i),p,id(event),work.id]).unwrap();
            tx.execute("INSERT INTO event_presentations(id,project_id,event_work_link_id,event_id,work_id,node_id,presentation_type,reveal_order,created_at,updated_at)
                VALUES(?,?,?,?,?,?,'书信',?,1,1)",params![id(57+offset+i),p,id(55+offset+i),id(event),work.id,node,(if idx==0{2-i}else{i+1}) as i64]).unwrap();
        }
    }
    tx.commit().unwrap();
}

#[test]
fn proof_preserves_independent_clocks_orders_scopes_and_opaque_coordinates() {
    let (mut db, p) = crate::studio_tests::migrated_memory();
    let actor = ids::new_id().unwrap();
    let work = save::create_work(&mut db, &p, &actor, "远山", &ids::new_id().unwrap()).unwrap();
    seed(&mut db, &p, &actor, &work);
    let proof = json!(proof::read(&db, &p, &work.document_id).unwrap());
    assert_eq!(proof["presentations"].as_array().unwrap().len(), 4);
    assert_eq!(proof["causalEdges"].as_array().unwrap().len(), 2);
    assert_eq!(proof["graph"]["transfers"][0]["sourceEventTimeId"], id(22));
    assert_eq!(proof["graph"]["loops"][0]["originStatus"], "unresolved");
    assert_eq!(proof["graph"]["rules"][0]["lineId"], id(3));
    let time = proof["graph"]["eventTimes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == id(26))
        .unwrap();
    assert_eq!(time["coordinateReadOnly"], true);
    assert!(time["start"].is_null());
    let mut altered = time.clone();
    altered["coordinateReadOnly"] = json!(false);
    altered["start"] = json!(8);
    let request=serde_json::from_value(json!({"projectId":p,"documentId":work.document_id,"expectedRevision":0,"commandId":ids::new_id().unwrap(),
        "action":{"kind":"putEventTime","eventTime":altered}})).unwrap();
    assert!(mutate(&mut db, &actor, &request).is_err());
    let removal=serde_json::from_value(json!({"projectId":p,"documentId":work.document_id,"expectedRevision":0,"commandId":ids::new_id().unwrap(),
        "action":{"kind":"removeEventTime","id":id(26)}})).unwrap();
    assert!(mutate(&mut db, &actor, &removal).is_err());
    assert_eq!(
        db.query_row(
            "SELECT json_extract(start_value_json,'$.tick') FROM event_times WHERE id=?",
            [id(26)],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        "旧历三候"
    );
    let rule_id = id(41);
    let mut rule = proof["graph"]["rules"][0].clone();
    rule["name"] = json!("潮钟校准");
    let original = r#"{ "保留":90071992547409930012345, "单位":"潮" }"#;
    rule["conditions"] = json!(original);
    let edit:Request=serde_json::from_value(json!({"projectId":p,"documentId":work.document_id,"expectedRevision":0,"commandId":ids::new_id().unwrap(),
        "action":{"kind":"putTemporalRule","rule":rule}})).unwrap();
    assert_eq!(mutate(&mut db, &actor, &edit).unwrap().revision, 1);
    assert_eq!(mutate(&mut db, &actor, &edit).unwrap().revision, 1);
    assert_eq!(
        db.query_row(
            "SELECT conditions_json FROM temporal_rules WHERE id=?",
            [&rule_id],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        original
    );
    for (field, value) in [
        ("lineId", json!(id(909))),
        ("conditions", json!("[]")),
        ("consequences", json!("{")),
        ("schemaVersion", json!(2)),
    ] {
        let mut input = rule.clone();
        input[field] = value;
        let invalid=serde_json::from_value(json!({"projectId":p,"documentId":work.document_id,"expectedRevision":1,"commandId":ids::new_id().unwrap(),"action":{"kind":"putTemporalRule","rule":input}})).unwrap();
        assert!(mutate(&mut db, &actor, &invalid).is_err());
    }
    let mut legacy = proof["graph"]["loops"][0].clone();
    legacy.as_object_mut().unwrap().remove("consistencyStatus");
    legacy.as_object_mut().unwrap().remove("originStatus");
    legacy["description"] = json!("作者补充内容");
    let loop_edit=serde_json::from_value(json!({"projectId":p,"documentId":work.document_id,"expectedRevision":1,"commandId":ids::new_id().unwrap(),"action":{"kind":"putLoop","loop":legacy}})).unwrap();
    let saved = json!(mutate(&mut db, &actor, &loop_edit).unwrap());
    assert_eq!(saved["loops"][0]["consistencyStatus"], "consistent");
    assert_eq!(saved["loops"][0]["originStatus"], "unresolved");
    db.execute(
        "UPDATE temporal_rules SET schema_version=2 WHERE id=?",
        [&rule_id],
    )
    .unwrap();
    let removal=serde_json::from_value(json!({"projectId":p,"documentId":work.document_id,"expectedRevision":2,"commandId":ids::new_id().unwrap(),"action":{"kind":"removeTemporalRule","id":rule_id}})).unwrap();
    assert!(mutate(&mut db, &actor, &removal).is_err());
    assert_eq!(read(&db, &p).unwrap().revision, 2);
    assert!(proof::read(&db, &ids::new_id().unwrap(), &work.document_id).is_err());
}

#[test]
#[ignore = "Chromium exercises real SQLite temporal evidence and source navigation"]
fn chromium_transport() {
    crate::studio_tests::serve_seeded(seed);
}

#[test]
fn calendar_definitions_preserve_referenced_meaning_and_ambiguous_rules() {
    let (mut db, p) = crate::studio_tests::migrated_memory();
    let actor = ids::new_id().unwrap();
    let work = save::create_work(&mut db, &p, &actor, "录时簿", &ids::new_id().unwrap()).unwrap();
    seed(&mut db, &p, &actor, &work);
    let command = |rev: i64, action: Value| -> Request {
        serde_json::from_value(json!({"projectId":p,"documentId":work.document_id,"commandId":ids::new_id().unwrap(),"expectedRevision":rev,"action":action})).unwrap()
    };
    let cal = id(300);
    let conversion = r#"{ "两种候选":[{"刻":12},{"刻":14}],"原刻":900719925474099312345 }"#;
    let definition = json!({"id":cal,"name":"潮汐历","worldId":null,"epoch":"{\"元年\":\"回潮\"}","units":"{\"单位\":\"候\"}","conversion":conversion,"status":"active","schemaVersion":1});
    let create = command(0, json!({"kind":"putCalendar","calendar":definition}));
    let first = json!(mutate(&mut db, &actor, &create).unwrap());
    assert_eq!(first["revision"], 1);
    assert_eq!(mutate(&mut db, &actor, &create).unwrap().revision, 1);
    let worldbook = json!(crate::worldbook::load(&db, &p).unwrap());
    assert_eq!(worldbook["calendars"][0]["conversion"], conversion);
    let edit_time = |time: Value| json!({"kind":"putEventTime","eventTime":time});
    let mut position = first["eventTimes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == id(21))
        .unwrap()
        .clone();
    position["calendarId"] = json!(&cal);
    mutate(&mut db, &actor, &command(1, edit_time(position.clone()))).unwrap();
    db.execute("UPDATE calendars SET schema_version=2 WHERE id=?", [&cal])
        .unwrap();
    let unknown = json!(read(&db, &p).unwrap());
    let opaque = unknown["eventTimes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == id(21))
        .unwrap();
    assert_eq!(opaque["coordinateReadOnly"], true);
    assert!(opaque["start"].is_null());
    db.execute("UPDATE calendars SET schema_version=1 WHERE id=?", [&cal])
        .unwrap();
    let mut new_meaning = definition.clone();
    new_meaning["epoch"] = json!("{\"元年\":\"另一次回潮\"}");
    assert_eq!(
        mutate(
            &mut db,
            &actor,
            &command(2, json!({"kind":"putCalendar","calendar":new_meaning}))
        )
        .err()
        .unwrap(),
        "CALENDAR_DEFINITION_IN_USE"
    );
    let mut bad_scope = definition.clone();
    bad_scope["worldId"] = json!(id(2));
    assert_eq!(
        mutate(
            &mut db,
            &actor,
            &command(2, json!({"kind":"putCalendar","calendar":bad_scope}))
        )
        .err()
        .unwrap(),
        REFERENCED
    );
    let mut renamed = definition.clone();
    renamed["worldId"] = json!(id(1));
    renamed["name"] = json!("北堤潮汐历");
    mutate(
        &mut db,
        &actor,
        &command(2, json!({"kind":"putCalendar","calendar":renamed})),
    )
    .unwrap();
    let archive = command(3, json!({"kind":"archiveCalendar","id":cal}));
    mutate(&mut db, &actor, &archive).unwrap();
    assert_eq!(mutate(&mut db, &actor, &archive).unwrap().revision, 4);
    position["localTimeLabel"] = json!("潮水初起");
    mutate(&mut db, &actor, &command(4, edit_time(position.clone()))).unwrap();
    let mut additional = position.clone();
    additional["id"] = json!(id(301));
    assert!(mutate(&mut db, &actor, &command(5, edit_time(additional))).is_err());
    // Historical positions still hold their calendar even when their live
    // occurrence is no longer listed. Reinterpretation must continue to fail.
    db.execute(
        "UPDATE event_times SET deleted_at=updated_at WHERE id=?",
        [id(21)],
    )
    .unwrap();
    assert_eq!(
        mutate(
            &mut db,
            &actor,
            &command(5, json!({"kind":"putCalendar","calendar":new_meaning}))
        )
        .err()
        .unwrap(),
        "CALENDAR_DEFINITION_IN_USE"
    );
    let raw: String = db
        .query_row(
            "SELECT conversion_rules_json FROM calendars WHERE id=?",
            [&cal],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(raw, conversion);
    let mut duplicate = new_meaning;
    duplicate["id"] = json!(id(302));
    duplicate["name"] = json!("后期潮汐历");
    duplicate["conversion"] = json!("{}");
    let final_graph = json!(
        mutate(
            &mut db,
            &actor,
            &command(5, json!({"kind":"putCalendar","calendar":duplicate}))
        )
        .unwrap()
    );
    assert_eq!(final_graph["calendars"].as_array().unwrap().len(), 2);
    assert_eq!(
        db.query_row(
            "SELECT calendar_id FROM event_times WHERE id=?",
            [id(21)],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        cal
    );
}

#[test]
fn scale_validation_is_transactional_and_bound_to_saved_time_coordinates() {
    let (mut db, p) = crate::studio_tests::migrated_memory();
    let actor = ids::new_id().unwrap();
    let work = save::create_work(&mut db, &p, &actor, "历法核查", &ids::new_id().unwrap()).unwrap();
    seed(&mut db, &p, &actor, &work);
    let request = |revision: i64, action: Value| -> Request {
        serde_json::from_value(
            json!({"projectId":p,"documentId":work.document_id,"commandId":ids::new_id().unwrap(),
            "expectedRevision":revision,"action":action}),
        )
        .unwrap()
    };
    let conversion = |step: &str| {
        json!({
        "format":"vss.calendar.scale.v1","axisId":id(404),"axisName":"港钟日",
        "localAnchor":"10","axisAnchor":"-5","localTicks":step,"axisTicks":"1","description":"三声一日"
    }).to_string()
    };
    let calendar = |n: usize, step: &str| {
        json!({"kind":"putCalendar","calendar":{
            "id":id(n),"name":"潮历","worldId":id(1),"schemaVersion":1,"status":"active",
            "epoch":"{}","units":"{}","conversion":conversion(step)
        }})
    };
    let mut command = request(0, calendar(402, "0"));
    assert_eq!(mutate(&mut db, &actor, &command).err().unwrap(), INVALID);
    let failed = json!(proof::read(&db, &p, &work.document_id).unwrap());
    assert_eq!(failed["graph"]["revision"], 0);
    assert_eq!(failed["graph"]["calendars"], json!([]));
    // A rejected command must not reserve its ID or consume a revision.
    command.action = serde_json::from_value(calendar(402, "3")).unwrap();
    let first = json!(mutate(&mut db, &actor, &command).unwrap());
    assert_eq!(first["revision"], 1);
    assert_eq!(mutate(&mut db, &actor, &command).unwrap().revision, 1);
    mutate(&mut db, &actor, &request(1, calendar(403, "4"))).unwrap();
    let mut time = first["eventTimes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == id(21))
        .unwrap()
        .clone();
    time["calendarId"] = json!(id(402));
    mutate(
        &mut db,
        &actor,
        &request(2, json!({"kind":"putEventTime","eventTime":time})),
    )
    .unwrap();
    assert_eq!(
        mutate(&mut db, &actor, &request(3, calendar(402, "4")))
            .err()
            .unwrap(),
        "CALENDAR_DEFINITION_IN_USE"
    );
    let saved = json!(proof::read(&db, &p, &work.document_id).unwrap());
    assert_eq!(saved["graph"]["revision"], 3);
    assert_eq!(
        saved["graph"]["calendars"][0]["conversion"],
        conversion("3")
    );
    assert_eq!(
        saved["graph"]["calendars"][1]["conversion"],
        conversion("4")
    );
}
