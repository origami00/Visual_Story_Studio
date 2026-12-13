use super::*;

const PROJECT: &str = "11111111-2222-4333-8444-000000000001";
const ACTOR: &str = "11111111-2222-4333-8444-000000000002";
const WORK: &str = "11111111-2222-4333-8444-000000000003";
const DOCUMENT: &str = "11111111-2222-4333-8444-000000000004";
const WORLD: &str = "11111111-2222-4333-8444-000000000005";
const OTHER_WORLD: &str = "11111111-2222-4333-8444-000000000006";
const EVENT: &str = "11111111-2222-4333-8444-000000000007";
const OTHER_EVENT: &str = "11111111-2222-4333-8444-000000000008";
const FOREIGN: &str = "11111111-2222-4333-8444-000000000009";
const FOREIGN_EVENT: &str = "11111111-2222-4333-8444-000000000010";

fn fixture() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;")
        .unwrap();
    for migration in [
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
            "../../../../../crates/migration-runner/database/migrations/010_worldbook.sql"
        ),
        include_str!(
            "../../../../../crates/migration-runner/database/migrations/011_timelines.sql"
        ),
    ] {
        if migration.contains("vss_migration_context") {
            db.execute_batch("CREATE TEMP TABLE vss_migration_context(singleton INTEGER PRIMARY KEY CHECK(singleton=1), environment_id TEXT NOT NULL); INSERT INTO vss_migration_context VALUES(1,'development');").unwrap();
        }
        db.execute_batch(migration).unwrap();
    }
    db.execute("INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,'合成',1,1),(?2,'另一个项目',1,1)", params![PROJECT,FOREIGN]).unwrap();
    db.execute("INSERT INTO works(id,project_id,name,created_at,updated_at) VALUES(?1,?2,'上下文作品',1,1)", params![WORK,PROJECT]).unwrap();
    db.execute("INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES(?1,?2,'上下文正文',1,1)", params![DOCUMENT,WORK]).unwrap();
    db.execute(
        "INSERT INTO worlds(id,project_id,name,world_type,created_at,updated_at) VALUES
        (?1,?3,'主世界','main',1,1),(?2,?3,'另一世界','parallel',1,1)",
        params![WORLD, OTHER_WORLD, PROJECT],
    )
    .unwrap();
    db.execute(
        "INSERT INTO story_events(id,project_id,title,event_category,created_at,updated_at) VALUES
        (?1,?4,'归来','plot',1,1),(?2,?4,'启程','plot',1,1),(?3,?5,'跨项目','plot',1,1)",
        params![EVENT, OTHER_EVENT, FOREIGN_EVENT, PROJECT, FOREIGN],
    )
    .unwrap();
    db
}

fn id() -> String {
    ids::new_id().unwrap()
}

fn request(revision: i64, action: Value) -> Request {
    serde_json::from_value(json!({
        "projectId": PROJECT, "documentId": DOCUMENT, "expectedRevision": revision,
        "commandId": id(), "action": action,
    }))
    .unwrap()
}

fn put_line(id: &str, world: &str, parent: Option<&str>) -> Value {
    json!({"kind":"putTimeline","timeline":{"id":id,"worldId":world,"name":"候鸟航线",
        "description":"","parentTimelineId":parent,"branchEventId":EVENT,"timeModel":"branching"}})
}

fn place(id: &str, event: &str, line: &str, start: Option<i64>, calendar: Option<&str>) -> Value {
    json!({"kind":"putEventTime","eventTime":{"id":id,"eventId":event,"timelineId":line,"calendarId":calendar,
        "localTimeLabel":"入夜时分","precision":if start.is_none() {"unknown"} else {"exact"},"start":start,"end":null}})
}

fn apply(db: &mut Connection, action: Value) -> Result<Graph, String> {
    let revision = read(db, PROJECT)?.revision;
    mutate(db, ACTOR, &request(revision, action))
}

fn assert_error(result: Result<Graph, String>, expected: &str) {
    assert_eq!(result.err().as_deref(), Some(expected));
}

#[test]
fn branches_preserve_ownership_and_confirmed_receipts() {
    let mut db = fixture();
    let root = id();
    let child = id();
    let first = request(0, put_line(&root, WORLD, None));
    assert_eq!(mutate(&mut db, ACTOR, &first).unwrap().revision, 1);
    assert_eq!(mutate(&mut db, ACTOR, &first).unwrap().revision, 1);
    assert_error(
        mutate(
            &mut db,
            ACTOR,
            &request(0, put_line(&child, WORLD, Some(&root))),
        ),
        "REVISION_CONFLICT",
    );
    assert_error(
        apply(&mut db, put_line(&child, OTHER_WORLD, Some(&root))),
        SCOPE,
    );
    assert_eq!(
        apply(&mut db, put_line(&child, WORLD, Some(&root)))
            .unwrap()
            .revision,
        2
    );
    assert_error(apply(&mut db, put_line(&root, WORLD, Some(&child))), SCOPE);
    assert_error(
        apply(&mut db, json!({"kind":"removeTimeline","id":root})),
        REFERENCED,
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM command_receipts", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
    let owner = db
        .query_row(
            "SELECT o.target_type,o.target_id,s.document_id FROM edit_operations o
        JOIN edit_sessions s ON s.id=o.session_id WHERE o.command_id=?1",
            [&first.command_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(owner, ("timeline".into(), root, DOCUMENT.into()));
}

#[test]
fn positions_scope_relations_and_transfers_without_inventing_cross_world_time() {
    let mut db = fixture();
    let line = id();
    let across = id();
    apply(&mut db, put_line(&line, WORLD, None)).unwrap();
    apply(&mut db, put_line(&across, OTHER_WORLD, None)).unwrap();
    let local = id();
    let remote = id();
    let calendar = id();
    db.execute(
        "INSERT INTO calendars(id,project_id,world_id,name,created_at,updated_at)
        VALUES(?1,?2,?3,'两次月升',1,1)",
        params![calendar, PROJECT, WORLD],
    )
    .unwrap();
    assert_error(
        apply(
            &mut db,
            place(&remote, EVENT, &across, Some(4), Some(&calendar)),
        ),
        SCOPE,
    );
    assert_error(
        apply(&mut db, place(&local, FOREIGN_EVENT, &line, None, None)),
        SCOPE,
    );
    apply(
        &mut db,
        place(&local, EVENT, &line, Some(200), Some(&calendar)),
    )
    .unwrap();
    apply(&mut db, place(&remote, EVENT, &across, None, None)).unwrap();
    let path = id();
    let mut transfer = json!({"kind":"putTransfer","transfer":{"id":path,"sourceWorldId":WORLD,
        "sourceTimelineId":line,"targetWorldId":OTHER_WORLD,"targetTimelineId":across,"triggerEventId":EVENT,
        "transferType":"穿越","sourceEventTimeId":local,"targetEventTimeId":local,"description":"原生标签保留"}});
    assert_error(apply(&mut db, transfer.clone()), SCOPE);
    transfer["transfer"]["targetEventTimeId"] = json!(remote);
    apply(&mut db, transfer).unwrap();
    assert_error(
        apply(&mut db, json!({"kind":"removeEventTime","id":local})),
        REFERENCED,
    );
    let relation = id();
    let edge = json!({"kind":"putTimeRelation","relation":{"id":relation,"sourceEventId":EVENT,
        "targetEventId":OTHER_EVENT,"timelineId":line,"relationType":"before","description":""}});
    assert_error(apply(&mut db, edge.clone()), SCOPE);
    apply(
        &mut db,
        place(&id(), OTHER_EVENT, &line, Some(-90), Some(&calendar)),
    )
    .unwrap();
    let graph = apply(&mut db, edge).unwrap();
    assert_eq!(graph.transfers.len(), 1);
    assert_eq!(graph.time_relations.len(), 1);
    let unknown = graph
        .event_times
        .iter()
        .find(|row| row.id == remote)
        .unwrap();
    assert_eq!(unknown.start, None);
    assert_eq!(unknown.local_time_label, "入夜时分");
    assert!(
        db.execute("UPDATE story_events SET deleted_at=2 WHERE id=?1", [EVENT])
            .is_err()
    );
}

#[test]
fn temporal_closure_and_explicit_causal_loop_keep_independent_orders() {
    let mut db = fixture();
    let line = id();
    apply(&mut db, put_line(&line, WORLD, None)).unwrap();
    apply(&mut db, place(&id(), EVENT, &line, Some(20), None)).unwrap();
    apply(&mut db, place(&id(), OTHER_EVENT, &line, Some(10), None)).unwrap();
    for (source, target, kind) in [
        (EVENT, OTHER_EVENT, "before"),
        (OTHER_EVENT, EVENT, "loops_to"),
    ] {
        apply(
            &mut db,
            json!({"kind":"putTimeRelation","relation":{"id":id(),"sourceEventId":source,
            "targetEventId":target,"timelineId":line,"relationType":kind,"description":""}}),
        )
        .unwrap();
    }
    let cycle = id();
    let mut action = json!({"kind":"putLoop","loop":{"id":cycle,"name":"返回舱室","loopType":"bootstrap","description":"",
        "events":[{"eventId":EVENT,"role":"回返"},{"eventId":OTHER_EVENT,"role":"出发"},{"eventId":EVENT,"role":"再次回返"}]}});
    let first = apply(&mut db, action.clone()).unwrap();
    assert_eq!(
        first.loops[0]
            .events
            .iter()
            .map(|r| r.event_id.as_str())
            .collect::<Vec<_>>(),
        [EVENT, OTHER_EVENT, EVENT]
    );
    action["loop"]["events"].as_array_mut().unwrap().swap(0, 1);
    let edited = apply(&mut db, action).unwrap();
    assert_eq!(edited.loops[0].events[0].event_id, OTHER_EVENT);
    assert_eq!(edited.time_relations.len(), 2);
    assert_eq!(
        db.query_row("SELECT count(*) FROM causal_loop_events", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        3
    );
}
