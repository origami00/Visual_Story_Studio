//! Only synthetic databases. The runner has separate upgrade, rollback and
//! fingerprint tests. Here we exercise the application against the real DDL.
use super::*;
use crate::{bootstrap, manuscripts::Work, save};
use rusqlite::OpenFlags;
use tempfile::TempDir;

fn id() -> String {
    ids::new_id().unwrap()
}

struct Fixture {
    db: Connection,
    root: TempDir,
    project: String,
    actor: String,
    work: Work,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("synthetic.sqlite");
        let project = id();
        let actor = id();
        bootstrap::initialize(root.path(), &path, &project, "合成事件").unwrap();
        let mut db = crate::studio_tests::migrate_and_connect(root.path(), &path, &project);
        let work = save::create_work(&mut db, &project, &actor, "第一部", &id()).unwrap();
        Self {
            db,
            root,
            project,
            actor,
            work,
        }
    }

    fn request(&self, action: Value) -> Request {
        serde_json::from_value(
            json!({"projectId":self.project,"documentId":self.work.document_id,
            "commandId":id(),"expectedRevision":self.graph().revision,"action":action}),
        )
        .unwrap()
    }
    fn graph(&self) -> Graph {
        read(&self.db, &self.project).unwrap()
    }
    fn run(&mut self, request: &Request) -> Result<Graph, String> {
        mutate(&mut self.db, &self.project, &self.actor, request)
    }
    fn apply(&mut self, action: Value) -> Graph {
        let request = self.request(action);
        self.run(&request).unwrap()
    }
    fn count(&self) -> i64 {
        self.db
            .query_row(
                "SELECT count(*) FROM command_receipts WHERE command_type='event_graph.edit'",
                [],
                |r| r.get(0),
            )
            .unwrap()
    }
}

fn event(id: &str, title: &str) -> Value {
    json!({"kind":"putEvent","event":{"id":id,"title":title,"description":"甲\r\n乙🌊",
        "eventCategory":"发现","importance":3,"narrativeFunctions":["转折","伏笔"]}})
}
fn relation(id: &str, source: &str, target: &str) -> Value {
    json!({"kind":"putRelation","relation":{"id":id,"sourceEventId":source,"targetEventId":target,
        "relationType":"causes","isCanonical":false,"description":"可能的起因"}})
}
fn link(event: &str, work: &str) -> Value {
    json!({"kind":"putWorkLink","link":{"eventId":event,"workId":work,"usageRole":"adapted","adaptationNote":"相同事实，不同视角"}})
}

#[test]
fn saves_a_cycle_and_independent_work_usage_without_rewriting_prose() {
    let mut f = Fixture::new();
    let second = save::create_work(&mut f.db, &f.project, &f.actor, "第二部", &id()).unwrap();
    let a = id();
    let b = id();
    let ab = id();
    f.apply(event(&a, "收到匿名来信"));
    f.apply(event(&b, "寄出匿名来信"));
    f.apply(relation(&ab, &a, &b));
    let cycle = f.apply(relation(&id(), &b, &a));
    assert_eq!(cycle.relations.len(), 2);
    assert!(!cycle.relations[0].is_canonical);
    f.apply(link(&a, &f.work.id.clone()));
    assert_eq!(f.apply(link(&a, &second.id)).work_links.len(), 2);
    let old_link: String =
        f.db.query_row(
            "SELECT id FROM event_work_links WHERE event_id=?1 AND work_id=?2",
            params![a, second.id],
            |r| r.get(0),
        )
        .unwrap();
    let state = f.apply(json!({"kind":"removeWorkLink","eventId":a,"workId":second.id}));
    assert_eq!(state.events.len(), 2);
    assert_eq!(state.work_links.len(), 1);
    f.apply(link(&a, &second.id));
    assert!(
        f.db.query_row(
            "SELECT status='active' FROM event_work_links WHERE id=?1",
            [old_link],
            |r| r.get::<_, bool>(0)
        )
        .unwrap()
    );
    let state = f.apply(json!({"kind":"removeRelation","id":ab}));
    assert_eq!(state.relations.len(), 1);
    assert_eq!(state.revision, 9);
    assert_eq!(f.count(), 9);
    let source = crate::manuscripts::get(&f.db, &f.project, &f.work.document_id).unwrap();
    assert_eq!(
        (source.revision, source.chapters),
        (f.work.revision, f.work.chapters)
    );
    drop(f.db);
    let db = Connection::open_with_flags(
        f.root.path().join("synthetic.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    assert_eq!(read(&db, &f.project).unwrap(), state);
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
    let count:i64=db.query_row("SELECT count(*) FROM edit_operations o JOIN command_receipts r ON r.operation_id=o.id
        JOIN edit_sessions s ON s.id=o.session_id AND s.id=r.session_id
        WHERE s.status='closed' AND s.document_id=?1 AND o.target_type<>'document' AND r.command_type='event_graph.edit'
        AND r.transaction_id=o.transaction_id AND o.operation_group_id=r.operation_group_id",
        [f.work.document_id],|r| r.get(0)).unwrap();
    assert_eq!(count, 9);
}

#[test]
fn receipts_replay_without_duplicating_or_masking_newer_edits() {
    let mut f = Fixture::new();
    let e = id();
    let mut request = f.request(event(&e, "第一稿"));
    let stale = f.request(event(&e, "迟到的改动"));
    let first = f.run(&request).unwrap();
    assert_eq!(f.run(&request).unwrap(), first);
    assert_eq!(f.run(&stale).unwrap_err(), CONFLICT);
    let edited = f.apply(event(&e, "已改稿"));
    assert_eq!(f.run(&request).unwrap(), edited);
    request.action = stale.action;
    assert_eq!(f.run(&request).unwrap_err(), "IDEMPOTENCY_KEY_REUSED");
    assert_eq!(f.count(), 2);
    assert_eq!(f.graph().events[0].title, "已改稿");
    assert_eq!(
        f.db.query_row(
            "SELECT json_extract(inverse_data_json,'$.event.title') FROM edit_operations
        WHERE target_id=?1 AND json_extract(operation_data_json,'$.revision')=2",
            [e],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        "第一稿"
    );
}

#[test]
fn refuses_stale_identity_invalid_lists_self_edges_and_foreign_references() {
    let mut f = Fixture::new();
    let e = id();
    let saved = f.apply(event(&e, "大雨"));
    let mut invalid = event(&id(), "错误");
    invalid["event"]["narrativeFunctions"] = json!(["重复", " 重复 "]);
    for (action, expected) in [
        (invalid, INVALID),
        (event(&id(), "  "), INVALID),
        (relation(&id(), &e, &e), INVALID),
        (relation(&id(), &e, &id()), MISSING),
        (link(&e, &id()), MISSING),
        (json!({"kind":"removeRelation","id":id()}), MISSING),
    ] {
        let request = f.request(action);
        assert_eq!(f.run(&request).unwrap_err(), expected);
    }
    let mut bad = f.request(event(&id(), "不应持久化"));
    bad.document_id = id();
    assert_eq!(f.run(&bad).unwrap_err(), MISSING);
    bad.project_id = id();
    assert_eq!(f.run(&bad).unwrap_err(), INVALID);
    assert_eq!(f.graph(), saved);
    assert_eq!(f.count(), 1);
    assert_eq!(
        f.db.query_row(
            "SELECT count(*) FROM revision_subjects WHERE subject_type='story_event'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
}

#[test]
fn sqlite_denies_cross_project_edges_and_rolls_back_on_missing_primary_operation() {
    let mut f = Fixture::new();
    let e = id();
    let foreign = id();
    let other = id();
    let saved = f.apply(event(&e, "本项目"));
    f.db.execute(
        "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,'外部',1,1)",
        [&foreign],
    )
    .unwrap();
    f.db.execute(
        "INSERT INTO story_events(id,project_id,title,event_category,created_at,updated_at)
        VALUES(?1,?2,'外部事件','行动',1,1)",
        params![other, foreign],
    )
    .unwrap();
    assert!(f.db.execute("INSERT INTO event_relations(id,project_id,source_event_id,target_event_id,relation_type,is_canonical,created_at,updated_at)
        VALUES(?1,?2,?3,?4,'causes',1,1,1)",params![id(),f.project,e,other]).is_err());
    let foreign_edit = f.request(event(&other, "不可覆盖"));
    assert!(f.run(&foreign_edit).is_err());
    f.db.execute_batch("CREATE TEMP TRIGGER fail_operation BEFORE INSERT ON edit_operations BEGIN SELECT RAISE(ABORT,'synthetic fault'); END;").unwrap();
    let retry = f.request(event(&e, "雨停"));
    assert!(f.run(&retry).is_err());
    assert_eq!(f.graph(), saved);
    assert_eq!(f.count(), 1);
    f.db.execute_batch("DROP TRIGGER fail_operation").unwrap();
    assert_eq!(f.run(&retry).unwrap().revision, 2);
}

#[test]
fn detects_invalid_stored_functions_instead_of_substituting_an_empty_graph() {
    let mut f = Fixture::new();
    f.apply(event(&id(), "真实记录"));
    f.db.execute(
        "UPDATE story_events SET narrative_functions_json='[42]'",
        [],
    )
    .unwrap();
    assert_eq!(read(&f.db, &f.project).unwrap_err(), CORRUPT);
}

#[test]
fn archived_endpoints_keep_the_original_links_and_cannot_be_retargeted_blindly() {
    let mut f = Fixture::new();
    let a = id();
    let b = id();
    let c = id();
    let ab = id();
    for item in [&a, &b, &c] {
        f.apply(event(item, "同行者"));
    }
    f.apply(relation(&ab, &a, &b));
    f.apply(link(&a, &f.work.id.clone()));
    let initial = f.graph();
    f.db.execute(
        "UPDATE story_events SET status='archived' WHERE id=?1",
        [&a],
    )
    .unwrap();
    let projected = f.graph();
    assert_eq!(projected.events.len(), 2);
    assert!(projected.work_links.is_empty());
    assert!(projected.relations.is_empty());
    let attempt = f.request(relation(&ab, &b, &c));
    assert!(f.run(&attempt).is_err());
    f.db.execute("UPDATE story_events SET status='active' WHERE id=?1", [&a])
        .unwrap();
    assert_eq!(f.graph(), initial);
}

#[test]
fn work_visibility_and_the_event_read_token_commit_or_rollback_together() {
    let mut f = Fixture::new();
    let a = id();
    f.apply(event(&a, "转折"));
    let w = save::create_work(&mut f.db, &f.project, &f.actor, "作品乙", &id()).unwrap();
    let initial = f.apply(link(&a, &w.id));
    let stale = f.request(event(&a, "错误地沿用初始版本"));
    for commit in [false, true] {
        let tx = f.db.transaction().unwrap();
        tx.execute(
            "UPDATE works SET archived_at=updated_at WHERE id=?1",
            [&w.id],
        )
        .unwrap();
        work_visibility_changed(&tx, &f.project, &w.id).unwrap();
        let after = store::load(&tx, &f.project).unwrap();
        assert_eq!(after.revision, initial.revision + 1);
        assert!(after.work_links.is_empty());
        if commit {
            tx.commit().unwrap()
        } else {
            tx.rollback().unwrap();
            assert_eq!(f.graph(), initial);
        }
    }
    assert_eq!(f.run(&stale).unwrap_err(), CONFLICT);
    let tx = f.db.transaction().unwrap();
    tx.execute("UPDATE works SET archived_at=NULL WHERE id=?1", [&w.id])
        .unwrap();
    work_visibility_changed(&tx, &f.project, &w.id).unwrap();
    tx.commit().unwrap();
    let reopened = f.graph();
    assert_eq!(reopened.revision, initial.revision + 2);
    assert_eq!(reopened.work_links, initial.work_links);
}
