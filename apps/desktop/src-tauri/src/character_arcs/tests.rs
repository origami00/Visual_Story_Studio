use super::*;

const PROJECT: &str = "11111111-2222-4333-8444-000000001001";
const ACTOR: &str = "11111111-2222-4333-8444-000000001002";
const WORK: &str = "11111111-2222-4333-8444-000000001003";
const DOCUMENT: &str = "11111111-2222-4333-8444-000000001004";
const CHARACTER: &str = "11111111-2222-4333-8444-000000001005";
const OTHER_CHARACTER: &str = "11111111-2222-4333-8444-000000001006";
const EVENT: &str = "11111111-2222-4333-8444-000000001007";
const OTHER_EVENT: &str = "11111111-2222-4333-8444-000000001008";
const FOREIGN: &str = "11111111-2222-4333-8444-000000001009";
const WORK2: &str = "11111111-2222-4333-8444-000000001010";
const DOCUMENT2: &str = "11111111-2222-4333-8444-000000001011";

fn fixture() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;
        CREATE TEMP TABLE vss_migration_context(singleton INTEGER PRIMARY KEY CHECK(singleton=1),environment_id TEXT NOT NULL);
        INSERT INTO vss_migration_context VALUES(1,'development');").unwrap();
    for sql in [
        include_str!(
            "../../../../../crates/migration-runner/database/schema_vss_p0_baseline_retrieved_20261115.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/002_d10_history.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/003_command_receipts.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/004_document_work_scope.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/005_d09_assets.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/006_work_metadata.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/007_story_events.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/008_cast_lore.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/010_worldbook.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/011_timelines.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/014_character_arcs.sql"
        ),
    ] {
        db.execute_batch(sql).unwrap();
    }
    db.execute(
        "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,'合成',1,1),(?2,'隔离',1,1)",
        params![PROJECT, FOREIGN],
    )
    .unwrap();
    db.execute("INSERT INTO works(id,project_id,name,created_at,updated_at) VALUES(?1,?3,'第一部',1,1),(?2,?3,'第二部',1,1)",params![WORK,WORK2,PROJECT]).unwrap();
    db.execute("INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES(?1,?2,'第一份',1,1),(?3,?4,'第二份',1,1)",params![DOCUMENT,WORK,DOCUMENT2,WORK2]).unwrap();
    db.execute(
        "INSERT INTO characters(id,project_id,name,character_type,created_at,updated_at) VALUES
        (?1,?3,'合成角色','fiction',1,1),(?2,?4,'其他项目人物','fiction',1,1)",
        params![CHARACTER, OTHER_CHARACTER, PROJECT, FOREIGN],
    )
    .unwrap();
    db.execute(
        "INSERT INTO story_events(id,project_id,title,event_category,created_at,updated_at) VALUES
        (?1,?3,'渡河','plot',1,1),(?2,?3,'停泊','plot',1,1)",
        params![EVENT, OTHER_EVENT, PROJECT],
    )
    .unwrap();
    db
}

fn id() -> String {
    ids::new_id().unwrap()
}

fn request(revision: i64, work: &str, document: &str, action: Value) -> Request {
    serde_json::from_value(
        json!({"projectId":PROJECT,"workId":work,"documentId":document,
        "expectedRevision":revision,"commandId":id(),"action":action}),
    )
    .unwrap()
}

fn apply(db: &mut Connection, action: Value) -> Result<Graph, String> {
    let revision = read(db, PROJECT, WORK)?.revision;
    mutate(db, ACTOR, &request(revision, WORK, DOCUMENT, action))
}

fn check_error(result: Result<Graph, String>, expected: &str) {
    assert_eq!(result.err().as_deref(), Some(expected));
}

#[test]
fn state_changes_need_exact_character_type_event_and_transfer_authority() {
    let mut db = fixture();
    let state = id();
    let definition = json!({"kind":"putState","state":{"id":state,"characterId":CHARACTER,
        "stateCategory":"信念","stateName":"确信","description":"合成定义","valueType":"boolean"}});
    apply(&mut db, definition.clone()).unwrap();
    let world1 = id();
    let world2 = id();
    let line1 = id();
    let line2 = id();
    let time1 = id();
    let time2 = id();
    let wrong_event = id();
    let transfer = id();
    for (world, line) in [(&world1, &line1), (&world2, &line2)] {
        db.execute("INSERT INTO worlds(id,project_id,name,world_type,created_at,updated_at) VALUES(?1,?2,'合成','custom',1,1)",
            params![world,PROJECT]).unwrap();
        db.execute("INSERT INTO timelines(id,project_id,world_id,name,time_model,created_at,updated_at) VALUES
            (?1,?2,?3,'合成','branching',1,1)",params![line,PROJECT,world]).unwrap();
    }
    for (time, line, event) in [
        (&time1, &line1, EVENT),
        (&time2, &line2, EVENT),
        (&wrong_event, &line2, OTHER_EVENT),
    ] {
        db.execute("INSERT INTO event_times(id,project_id,event_id,timeline_id,time_precision,created_at,updated_at)
            VALUES(?1,?2,?3,?4,'unknown',1,1)",params![time,PROJECT,event,line]).unwrap();
    }
    db.execute("INSERT INTO timeline_transfers(id,project_id,source_world_id,source_timeline_id,target_world_id,
        target_timeline_id,trigger_event_id,transfer_type,source_event_time_id,target_event_time_id,created_at,updated_at)
        VALUES(?1,?2,?3,?4,?5,?6,?7,'穿越',?8,?9,1,1)",params![transfer,PROJECT,world1,line1,world2,line2,EVENT,time1,time2]).unwrap();

    let change_id = id();
    let mut change = json!({"kind":"appendChange","change":{"id":change_id,"eventId":EVENT,"characterId":CHARACTER,
        "stateId":state,"beforeValue":null,"afterValue":true,"changeDescription":"获得确信",
        "importance":5,"effectiveEventTimeId":time2,"transferId":transfer}});
    let mut invalid = change.clone();
    invalid["change"]["characterId"] = json!(OTHER_CHARACTER);
    check_error(apply(&mut db, invalid), SCOPE);
    change["change"]["effectiveEventTimeId"] = json!(wrong_event);
    check_error(apply(&mut db, change.clone()), SCOPE);
    change["change"]["effectiveEventTimeId"] = json!(time1);
    check_error(apply(&mut db, change.clone()), SCOPE);
    change["change"]["effectiveEventTimeId"] = json!(time2);
    change["change"]["afterValue"] = json!("yes");
    check_error(apply(&mut db, change.clone()), VALUE_TYPE);
    change["change"]["afterValue"] = json!(true);
    let valid = request(1, WORK, DOCUMENT, change);
    assert_eq!(mutate(&mut db, ACTOR, &valid).unwrap().changes.len(), 1);
    let replay = mutate(&mut db, ACTOR, &valid).unwrap();
    assert_eq!(replay.changes[0]["afterValue"], json!(true));
    assert_eq!(replay.changes[0]["transferId"], json!(transfer));
    assert!(
        db.execute(
            "UPDATE state_changes SET after_value_json='false' WHERE id=?1",
            [&change_id]
        )
        .is_err()
    );
    assert!(
        db.execute(
            "UPDATE timeline_transfers SET deleted_at=2 WHERE id=?1",
            [&transfer]
        )
        .is_err()
    );
    check_error(
        apply(&mut db, json!({"kind":"removeState","id":state})),
        REFERENCED,
    );
    let mut retype = definition;
    retype["state"]["valueType"] = json!("string");
    check_error(apply(&mut db, retype), REFERENCED);
    assert_eq!(read(&db, PROJECT, WORK).unwrap().revision, 2);
}

fn put_arc(id: &str, ending: &str) -> Value {
    json!({"kind":"putArc","arc":{"id":id,"characterId":CHARACTER,"initialState":"怀疑","coreBelief":"未知",
        "centralConflict":"去与留","transformationDirection":"接受变化","finalState":ending,"arcType":"成长"}})
}

#[test]
fn work_bound_arc_versions_and_receipts_roll_back_and_retry_atomically() {
    let mut db = fixture();
    let arc = id();
    check_error(
        mutate(
            &mut db,
            ACTOR,
            &request(0, WORK2, DOCUMENT, put_arc(&arc, "继续寻找")),
        ),
        SCOPE,
    );
    let first = apply(&mut db, put_arc(&arc, "继续寻找")).unwrap();
    assert_eq!(first.arcs[0]["version"], 1);
    assert_eq!(
        serde_json::to_value(first.arc_history).unwrap()[0]["action"],
        "created"
    );
    let edit = request(1, WORK, DOCUMENT, put_arc(&arc, "返回"));
    db.execute_batch(
        "CREATE TRIGGER synthetic_receipt_failure BEFORE INSERT ON command_receipts
        WHEN NEW.command_type='character_arc.put' BEGIN SELECT RAISE(ABORT,'synthetic'); END;",
    )
    .unwrap();
    assert!(mutate(&mut db, ACTOR, &edit).is_err());
    let rolled_back = read(&db, PROJECT, WORK).unwrap();
    assert_eq!(rolled_back.revision, 1);
    assert_eq!(rolled_back.arcs[0]["finalState"], "继续寻找");
    assert_eq!(rolled_back.arc_history.len(), 1);
    db.execute_batch("DROP TRIGGER synthetic_receipt_failure")
        .unwrap();
    assert_eq!(mutate(&mut db, ACTOR, &edit).unwrap().arc_history.len(), 2);
    assert_eq!(mutate(&mut db, ACTOR, &edit).unwrap().arc_history.len(), 2);
    check_error(apply(&mut db, put_arc(&id(), "同人物重复")), DUPLICATE);
    let other = mutate(
        &mut db,
        ACTOR,
        &request(2, WORK2, DOCUMENT2, put_arc(&id(), "另一作品版本")),
    )
    .unwrap();
    assert_eq!(other.arc_history.len(), 1);
    let final_graph = apply(&mut db, json!({"kind":"removeArc","id":arc})).unwrap();
    assert!(final_graph.arcs.is_empty());
    assert_eq!(final_graph.arc_history.len(), 3);
    assert_eq!(
        serde_json::to_value(final_graph.arc_history).unwrap()[0]["action"],
        "removed"
    );
    assert!(final_graph.changes.is_empty());
    let counts: (i64, i64) = db
        .query_row(
            "SELECT (SELECT count(*) FROM command_receipts),(SELECT count(*) FROM revisions)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(counts, (4, 4));
}

#[test]
fn cross_work_arc_reference_pins_identity_version_fields_and_receipt() {
    let mut db = fixture();
    let source = id();
    let target = id();
    let first = mutate(
        &mut db,
        ACTOR,
        &request(0, WORK2, DOCUMENT2, put_arc(&source, "旧灯塔")),
    )
    .unwrap();
    let history_id = json!(first.arc_history)[0]["id"].clone();
    mutate(
        &mut db,
        ACTOR,
        &request(1, WORK2, DOCUMENT2, put_arc(&source, "新灯塔")),
    )
    .unwrap();
    let mut action = put_arc(&target, "旧灯塔");
    action["arc"]["initialState"] = json!("本作独立起点");
    action["reference"] = json!({"workId":WORK2,"arcId":source,"historyId":history_id,"version":1,"headVersion":2,"fields":["finalState"]});
    for (key, value, code) in [
        ("arcId", json!(id()), "ARC_REFERENCE_CHANGED"),
        ("workId", json!(WORK), SCOPE),
        ("historyId", json!(id()), "ARC_REFERENCE_CHANGED"),
        ("headVersion", json!(1), "ARC_REFERENCE_CHANGED"),
        ("fields", json!(["characterId"]), INVALID),
        ("fields", json!(["finalState", "finalState"]), INVALID),
        ("fields", json!(["initialState"]), "ARC_REFERENCE_CHANGED"),
    ] {
        let mut invalid = action.clone();
        invalid["reference"][key] = value;
        check_error(
            mutate(&mut db, ACTOR, &request(2, WORK, DOCUMENT, invalid)),
            code,
        );
    }
    let mut wrong_person = action.clone();
    wrong_person["arc"]["characterId"] = json!(OTHER_CHARACTER);
    check_error(
        mutate(&mut db, ACTOR, &request(2, WORK, DOCUMENT, wrong_person)),
        "ARC_REFERENCE_CHANGED",
    );
    check_error(
        mutate(&mut db, ACTOR, &request(2, WORK, DOCUMENT2, action.clone())),
        SCOPE,
    );
    let command = request(2, WORK, DOCUMENT, action.clone());
    let out = mutate(&mut db, ACTOR, &command).unwrap();
    assert_eq!(out.arcs[0]["finalState"], "旧灯塔");
    assert_eq!(out.arcs[0]["initialState"], "本作独立起点");
    assert_eq!(json!(out.arc_history)[0]["reference"], action["reference"]);
    assert_eq!(
        read(&db, PROJECT, WORK2).unwrap().arcs[0]["finalState"],
        "新灯塔"
    );
    mutate(
        &mut db,
        ACTOR,
        &request(3, WORK2, DOCUMENT2, json!({"kind":"removeArc","id":source})),
    )
    .unwrap();
    assert_eq!(
        mutate(&mut db, ACTOR, &command).unwrap().arcs[0]["version"],
        1
    );
    check_error(
        mutate(&mut db, ACTOR, &request(4, WORK, DOCUMENT, action)),
        "ARC_REFERENCE_CHANGED",
    );
    let graph = read(&db, PROJECT, WORK).unwrap();
    assert_eq!(graph.arc_history.len(), 1);
    assert!(graph.changes.is_empty());
}
