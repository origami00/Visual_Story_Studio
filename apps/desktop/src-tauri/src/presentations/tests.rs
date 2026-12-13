//! Real temporary SQLite projects and native domain commands, no mocked host.
use super::*;
use crate::{bootstrap, manuscripts::Work, save};
use std::{cell::Cell, path::PathBuf};
use tempfile::TempDir;
const DDL: &str = include_str!(
    "../../../../../crates/migration-runner/database/migrations/019_event_presentations.sql"
);
// One test needs the precise pre-019 shape to exercise DDL rollback. Build
// that historical fixture from the frozen inputs on top of bootstrap 004.
// Every other case goes through the full current desktop runner.
fn historical_schema(path: &std::path::Path) -> Connection {
    let mut db = Connection::open(path).unwrap();
    db.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON; PRAGMA trusted_schema=OFF;",
    )
    .unwrap();
    macro_rules! migration {
        ($name:literal) => {
            include_str!(concat!(
                "../../../../../crates/migration-runner/database/migrations/",
                $name
            ))
        };
    }
    let tx = db.transaction().unwrap();
    for sql in [
        migration!("005_d09_assets.sql"),
        migration!("006_work_metadata.sql"),
        migration!("007_story_events.sql"),
        migration!("008_cast_lore.sql"),
        migration!("009_story_node_relations.sql"),
        migration!("010_worldbook.sql"),
        migration!("011_timelines.sql"),
        migration!("012_setting_rules.sql"),
        migration!("013_annotations.sql"),
        migration!("014_character_arcs.sql"),
        migration!("015_story_curves.sql"),
        migration!("016_asset_library.sql"),
        migration!("017_image_maps.sql"),
        migration!("018_visual_boards.sql"),
    ] {
        tx.execute_batch(sql).unwrap();
    }
    tx.commit().unwrap();
    db
}

fn id() -> String {
    ids::new_id().unwrap()
}
struct Fixture {
    _root: TempDir,
    path: PathBuf,
    db: Connection,
    project: String,
    actor: String,
    work: Work,
    second: Work,
    node: String,
    other_node: String,
    event: String,
    person: String,
    link: String,
    cast: String,
}
impl Fixture {
    fn new(enabled: bool) -> Self {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("synthetic.sqlite");
        let project = id();
        let actor = id();
        bootstrap::initialize(root.path(), &path, &project, "合成叙事呈现").unwrap();
        let mut db = if enabled {
            crate::studio_tests::migrate_and_connect(root.path(), &path, &project)
        } else {
            historical_schema(&path)
        };
        let work = save::create_work(&mut db, &project, &actor, "长篇", &id()).unwrap();
        let second = save::create_work(&mut db, &project, &actor, "剧本", &id()).unwrap();
        let mut f = Self {
            _root: root,
            path,
            db,
            project,
            actor,
            work,
            second,
            node: String::new(),
            other_node: String::new(),
            event: id(),
            person: id(),
            link: id(),
            cast: id(),
        };
        for work in [&f.work.id.clone(), &f.second.id.clone()] {
            f.structure(
                work,
                json!({"kind":"createTemplate","name":"合成场序","description":"","levels":["场"]}),
            );
            let v = f.structure_view(work);
            let level = v["templates"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["id"] == v["templateId"])
                .unwrap()["levels"][0]["id"]
                .clone();
            let created=f.structure(work,json!({"kind":"create","levelId":level,"parentId":null,"data":{"title":"港口","summary":"草稿","notes":"保留","attributes":{}}}));
            if work == &f.work.id {
                f.node = created["selectedId"].as_str().unwrap().into()
            } else {
                f.other_node = created["selectedId"].as_str().unwrap().into()
            }
        }
        // Seed canonical identities; all new operations below use domain commands.
        f.db.execute("INSERT INTO story_events(id,project_id,title,event_category,created_at,updated_at) VALUES(?1,?2,'来信','发现',1,1)",params![f.event,f.project]).unwrap();
        f.db.execute("INSERT INTO characters(id,project_id,name,character_type,created_at,updated_at) VALUES(?1,?2,'阿宁','人物',1,1)",params![f.person,f.project]).unwrap();
        f.db.execute("INSERT INTO event_work_links(id,project_id,event_id,work_id,usage_role,created_at,updated_at) VALUES(?1,?2,?3,?4,'adapted',1,1)",params![f.link,f.project,f.event,f.work.id]).unwrap();
        f.db.execute("INSERT INTO character_work_links(id,project_id,character_id,work_id,usage_role,created_at,updated_at) VALUES(?1,?2,?3,?4,'主角',1,1)",params![f.cast,f.project,f.person,f.work.id]).unwrap();
        assert_eq!(available(&f.db).unwrap(), enabled);
        f
    }
    fn structure_view(&self, work: &str) -> Value {
        crate::project::structure::test_dispatch(
            &self.db,
            &self.project,
            &self.actor,
            "structure_read",
            &json!({"workId":work}),
        )
        .unwrap()
    }
    fn structure(&self, work: &str, action: Value) -> Value {
        let view = self.structure_view(work);
        crate::project::structure::test_dispatch(&self.db,&self.project,&self.actor,"structure_edit",&json!({"request":{"workId":work,"expectedRevision":view["revision"],"commandId":id(),"action":action}})).unwrap()
    }
    fn catalog(&self) -> Catalog {
        load(&self.db, &self.project, &self.work.document_id).unwrap()
    }
    fn request(&self, action: Value) -> Request {
        serde_json::from_value(json!({"projectId":self.project,"documentId":self.work.document_id,"expectedSnapshot":self.catalog().snapshot,"commandId":id(),"action":action})).unwrap()
    }
    fn run(&self, r: &Request) -> Result<CommitResult, String> {
        mutate(&self.db, &self.project, &self.actor, r, || Ok(()))
    }
    fn apply(&self, action: Value) -> CommitResult {
        self.run(&self.request(action)).unwrap()
    }
    fn fields(&self) -> Value {
        json!({"presentationType":"闪回","viewpointCharacterId":self.person,"revealOrder":2,"isPrimary":false,"description":"甲\r\n乙𠮷"})
    }
    fn create(&self) -> Value {
        json!({"kind":"createPresentation","eventWorkLinkId":self.link,"nodeId":self.node,"fields":self.fields()})
    }
    fn incident(&self) -> Value {
        json!({"kind":"saveIncident","eventId":self.event,"expectedRevision":null,"fields":{"protagonistId":self.person,"initialEquilibrium":"渡口值班","disruption":"匿名信","newDesire":"找到写信人","dramaticQuestion":"能否抵达北岸？","initialObstacle":"渡船停航","lifeChangeDescription":"第一行\r\n第二行🌊"}})
    }
    fn count(&self, table: &str) -> i64 {
        self.db
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }
}
#[test]
fn multiple_presentations_survive_reopen_and_scene_save_without_becoming_node_snapshot_data() {
    let f = Fixture::new(true);
    let prose = crate::manuscripts::get(&f.db, &f.project, &f.work.document_id).unwrap();
    let old = f.structure_view(&f.work.id);
    let history = old["history"][0]["id"].clone();
    let a = f.apply(f.create());
    let b = f.apply(f.create());
    assert_ne!(a.record_id, b.record_id);
    assert_eq!(b.catalog.presentations.len(), 2);
    let c=f.apply(json!({"kind":"addCharacter","characterWorkLinkId":f.cast,"nodeId":f.node,"description":"见证人"}));
    assert_eq!(c.catalog.scene_characters.len(), 1);
    let view = f.structure_view(&f.work.id);
    let node = view["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == f.node)
        .unwrap();
    let next=f.structure(&f.work.id,json!({"kind":"scene","sceneLevelId":node["levelId"],"change":{"kind":"edit","nodeId":f.node,"revision":node["revision"],"fields":{"title":"港口重逢","summary":"保存正文外的场卡","status":"planned","goal":"找人","conflict":"停航","outcome":"未定","time":"夜","place":"码头","progress":20,"characterIds":[f.person],"eventIds":[f.event],"documentIds":[]}}}));
    assert_eq!(f.catalog().presentations.len(), 2);
    assert_eq!(f.catalog().scene_characters.len(), 1);
    assert!(!next.to_string().contains("eventWorkLinks"));
    assert!(!next.to_string().contains("presentations"));
    crate::project::structure::test_dispatch(
        &f.db,
        &f.project,
        &f.actor,
        "structure_history",
        &json!({"workId":f.work.id,"id":history}),
    )
    .unwrap();
    let saved = f.catalog();
    drop(f.db);
    let db = crate::characters::tests::connect(&f.path);
    assert_eq!(load(&db, &f.project, &f.work.document_id).unwrap(), saved);
    let reopened = crate::manuscripts::get(&db, &f.project, &f.work.document_id).unwrap();
    assert_eq!(reopened.chapters, prose.chapters);
}
#[test]
fn incident_is_project_scoped_preserves_extensions_and_records_actual_target() {
    let f = Fixture::new(true);
    f.db.execute(
        "UPDATE character_work_links SET status='archived' WHERE id=?1",
        [&f.cast],
    )
    .unwrap();
    let saved = f.apply(f.incident());
    assert_eq!(saved.record_id, f.event);
    assert_eq!(
        saved.catalog.incident_profiles[0]
            .fields
            .life_change_description,
        "第一行\r\n第二行🌊"
    );
    f.db.execute("UPDATE inciting_incident_profiles SET metadata_json='{\"future\":{\"keep\":true}}' WHERE event_id=?1",[&f.event]).unwrap();
    let mut action = f.incident();
    action["expectedRevision"] = json!(1);
    action["fields"]["disruption"] = json!("换了一封信");
    let out = f.apply(action);
    assert_eq!(
        out.catalog.incident_profiles[0].metadata,
        json!({"future":{"keep":true}})
    );
    let (target,tid,doc):(String,String,String)=f.db.query_row("SELECT e.target_type,e.target_id,s.document_id FROM edit_operations e JOIN edit_sessions s ON s.id=e.session_id WHERE e.operation_type='story_usage.edit' ORDER BY e.rowid DESC LIMIT 1",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
    assert_eq!(
        (target, tid, doc),
        (
            "inciting_incident_profile".into(),
            f.event.clone(),
            f.work.document_id.clone()
        )
    );
    let archive = f.apply(json!({"kind":"archiveIncident","eventId":f.event,"revision":2}));
    assert!(archive.catalog.incident_profiles[0].archived);
    let restored = f.apply(json!({"kind":"restoreIncident","eventId":f.event,"revision":3}));
    assert_eq!(restored.catalog.incident_profiles[0].revision, 4);
}
#[test]
fn immutable_bindings_and_cross_work_or_project_identity_are_rejected() {
    let f = Fixture::new(true);
    let count = f.count("command_receipts");
    let mut wrong = f.create();
    wrong["nodeId"] = json!(f.other_node);
    assert_eq!(f.run(&f.request(wrong)).err().unwrap(), MISSING);
    let foreign = id();
    let project = id();
    f.db.execute(
        "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,'外部',1,1)",
        [&project],
    )
    .unwrap();
    f.db.execute("INSERT INTO characters(id,project_id,name,character_type,created_at,updated_at) VALUES(?1,?2,'外人','人物',1,1)",params![foreign,project]).unwrap();
    let mut bad = f.create();
    bad["fields"]["viewpointCharacterId"] = json!(foreign);
    assert_eq!(f.run(&f.request(bad)).err().unwrap(), MISSING);
    let mut bad = f.incident();
    bad["fields"]["protagonistId"] = json!(foreign);
    assert_eq!(f.run(&f.request(bad)).err().unwrap(), MISSING);
    assert_eq!(f.count("command_receipts"), count);
    let out = f.apply(f.create());
    assert!(
        f.db.execute(
            "UPDATE event_presentations SET node_id=?1 WHERE id=?2",
            params![f.other_node, out.record_id]
        )
        .is_err()
    );
    assert!(serde_json::from_value::<Request>(json!({"projectId":f.project,"documentId":f.work.document_id,"commandId":id(),"expectedSnapshot":f.catalog().snapshot,"action":{"kind":"editPresentation","id":out.record_id,"revision":1,"nodeId":f.other_node,"fields":f.fields()}})).is_err());
    f.db.execute(
        "UPDATE character_work_links SET status='archived' WHERE id=?1",
        [&f.cast],
    )
    .unwrap_err(); // active viewpoint is an explicit dependency
}
#[test]
fn dependency_checks_require_explicit_termination_and_never_delete_presentations() {
    let mut f = Fixture::new(true);
    let p = f.apply(f.create());
    let c=f.apply(json!({"kind":"addCharacter","characterWorkLinkId":f.cast,"nodeId":f.node,"description":"在场"}));
    assert!(require_event_link_detachable(&f.db, &f.project, &f.event, &f.work.id).is_err());
    assert!(
        require_character_link_detachable(&f.db, &f.project, &f.cast, &f.person, &f.work.id)
            .is_err()
    );
    let graph = serde_json::to_value(crate::events::read(&f.db, &f.project).unwrap()).unwrap();
    let request:crate::events::Request=serde_json::from_value(json!({"projectId":f.project,"documentId":f.work.document_id,"commandId":id(),"expectedRevision":graph["revision"],"action":{"kind":"removeWorkLink","eventId":f.event,"workId":f.work.id}})).unwrap();
    assert!(
        crate::events::mutate(&mut f.db, &f.project, &f.actor, &request)
            .unwrap_err()
            .contains("呈现")
    );
    assert_eq!(f.catalog().presentations.len(), 1);
    let directory =
        serde_json::to_value(crate::characters::load(&f.db, &f.project).unwrap()).unwrap();
    let person = directory["characters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == f.person)
        .unwrap();
    let leave = || {
        serde_json::from_value(json!({"projectId":f.project,"commandId":id(),"expectedSnapshot":directory["snapshot"],"revisions":[{"characterId":f.person,"revision":person["revision"]}],"edit":{"kind":"leaveWork","characterId":f.person,"linkId":f.cast}})).unwrap()
    };
    let denied = crate::characters::commit(
        &mut f.db,
        &f.project,
        &f.actor,
        &f.work.document_id,
        leave(),
    )
    .err()
    .unwrap();
    assert!(denied.contains("依赖"));
    f.apply(json!({"kind":"archivePresentation","id":p.record_id,"revision":1}));
    f.apply(json!({"kind":"archiveCharacterLink","id":c.record_id,"revision":1}));
    require_character_link_detachable(&f.db, &f.project, &f.cast, &f.person, &f.work.id).unwrap();
    crate::events::mutate(&mut f.db, &f.project, &f.actor, &request).unwrap();
    assert_eq!(f.catalog().presentations.len(), 1);
    assert!(f.catalog().presentations[0].archived);
    assert!(
        f.run(&f.request(json!({"kind":"restorePresentation","id":p.record_id,"revision":2})))
            .is_err()
    );
}
#[test]
fn receipts_replay_without_duplicate_rows_and_stale_writes_conflict() {
    let f = Fixture::new(true);
    let r = f.request(f.create());
    let first = f.run(&r).unwrap();
    let stale = f.request(f.create());
    f.apply(f.incident());
    let now = f.catalog();
    let replay = f.run(&r).unwrap();
    assert_eq!(replay.record_id, first.record_id);
    assert_eq!(replay.catalog, now);
    assert_eq!(f.count("event_presentations"), 1);
    assert_eq!(f.run(&stale).err().unwrap(), CONFLICT);
    let mut mismatch = f.request(f.create());
    mismatch.command_id = r.command_id.clone();
    assert!(f.run(&mismatch).is_err());
    assert_eq!(
        f.run(&f.request(
            json!({"kind":"editPresentation","id":first.record_id,"revision":2,"fields":f.fields()})
        ))
        .err()
        .unwrap(),
        CONFLICT
    );
    f.db.execute_batch("DROP TRIGGER trg_revision_immutable_update")
        .unwrap(); // Synthetic corruption bypasses the immutable D10 guard.
    f.db.execute("UPDATE revisions SET snapshot_hash=printf('%064d',0) WHERE transaction_id=(SELECT transaction_id FROM command_receipts WHERE command_id=?1)",[&r.command_id]).unwrap();
    assert_eq!(f.run(&r).err().unwrap(), "HISTORY_INVALID");
}
#[test]
fn late_identity_or_d10_failure_rolls_back_all_effects() {
    let f = Fixture::new(true);
    let before = f.catalog();
    let receipts = f.count("command_receipts");
    let revisions = f.count("revisions");
    let r = f.request(f.create());
    let calls = Cell::new(0);
    let error = mutate(&f.db, &f.project, &f.actor, &r, || {
        calls.set(calls.get() + 1);
        if calls.get() == 2 {
            Err("identity changed".into())
        } else {
            Ok(())
        }
    })
    .err()
    .unwrap();
    assert_eq!(error, "identity changed");
    assert_eq!(f.catalog(), before);
    assert_eq!(f.count("command_receipts"), receipts);
    assert_eq!(f.count("revisions"), revisions);
    f.db.execute_batch("CREATE TEMP TRIGGER fail_history BEFORE INSERT ON revisions BEGIN SELECT RAISE(ABORT,'injected D10 failure'); END;").unwrap();
    assert!(f.run(&r).is_err());
    assert_eq!(f.catalog(), before);
    assert_eq!(f.count("event_presentations"), 0);
}
#[test]
fn node_archive_keeps_records_and_cleanup_is_possible_without_reassignment() {
    let f = Fixture::new(true);
    let p = f.apply(f.create());
    f.structure(&f.work.id, json!({"kind":"archive","nodeId":f.node}));
    assert!(!f.catalog().presentations[0].archived);
    f.apply(json!({"kind":"archivePresentation","id":p.record_id,"revision":1}));
    assert!(
        f.run(&f.request(json!({"kind":"restorePresentation","id":p.record_id,"revision":2})))
            .is_err()
    );
    assert_eq!(f.count("event_presentations"), 1);
}
#[test]
fn pre_migration_structure_and_atomic_ddl_remain_reopenable() {
    let f = Fixture::new(false);
    let before = f.structure_view(&f.work.id);
    let history = before["history"][0]["id"].clone();
    assert!(!f.catalog().available);
    f.db.execute_batch("BEGIN IMMEDIATE").unwrap();
    f.db.execute_batch(DDL).unwrap();
    f.db.execute_batch("ROLLBACK").unwrap();
    assert!(!available(&f.db).unwrap());
    assert_eq!(f.structure_view(&f.work.id), before);
    f.db.execute_batch(DDL).unwrap();
    f.apply(f.create());
    f.db.execute(
        "UPDATE story_events SET title='新事实名',revision=revision+1 WHERE id=?1",
        [&f.event],
    )
    .unwrap();
    let preview = crate::project::structure::test_dispatch(
        &f.db,
        &f.project,
        &f.actor,
        "structure_history",
        &json!({"workId":f.work.id,"id":history}),
    )
    .unwrap();
    assert!(!preview.to_string().contains("新事实名"));
    assert!(!preview.to_string().contains("presentations"));
    assert!(
        !f.db
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}

/// Fixed synthetic command whitelist: never accepts database paths or SQL.
#[test]
#[ignore = "interactive synthetic transport driven by node tests/presentations-flow.mjs"]
fn chromium_transport() {
    use std::io::{self, BufRead, Write};
    let mut f = Fixture::new(true);
    let reply = |v: Value| {
        println!("VSS_USAGE {v}");
        io::stdout().flush().unwrap();
    };
    reply(json!({"ready":true}));
    for input in io::stdin().lock().lines() {
        let msg: Value = serde_json::from_str(&input.unwrap()).unwrap();
        let args = &msg["args"];
        let command = msg["command"].as_str().unwrap();
        let result: Result<Value, String> = (|| match command {
            "story_fixture" => Ok(
                json!({"project":{"id":f.project,"title":"合成叙事关联","path":"synthetic-only","works":[crate::manuscripts::get(&f.db,&f.project,&f.work.document_id)?,crate::manuscripts::get(&f.db,&f.project,&f.second.document_id)?]},"nodeId":f.node,"eventId":f.event}),
            ),
            "read_story_usage" => {
                if args["projectId"] != f.project {
                    return Err(INVALID.into());
                }
                Ok(json!(load(
                    &f.db,
                    &f.project,
                    args["documentId"].as_str().ok_or(INVALID)?
                )?))
            }
            "mutate_story_usage" => {
                let r: Request =
                    serde_json::from_value(args["request"].clone()).map_err(|_| INVALID)?;
                Ok(json!(f.run(&r)?))
            }
            "structure_read" | "structure_history" | "structure_edit" => {
                crate::project::structure::test_dispatch(&f.db, &f.project, &f.actor, command, args)
            }
            "read_event_graph" => Ok(json!(crate::events::read(&f.db, &f.project)?)),
            "mutate_event_graph" => {
                let r = serde_json::from_value(args["request"].clone()).map_err(|_| INVALID)?;
                Ok(json!(crate::events::mutate(
                    &mut f.db, &f.project, &f.actor, &r
                )?))
            }
            "fixture_reopen" => {
                let next = crate::characters::tests::connect(&f.path);
                assert!(
                    !next
                        .prepare("PRAGMA foreign_key_check")
                        .unwrap()
                        .exists([])
                        .unwrap()
                );
                f.db = next;
                Ok(Value::Null)
            }
            _ => Err("UNSUPPORTED_TEST_COMMAND".into()),
        })();
        let mut result = match result {
            Ok(v) => json!({"value":v}),
            Err(e) => json!({"error":e}),
        };
        result["id"] = msg["id"].clone();
        reply(result);
    }
    assert!(
        !f.db
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
    assert_eq!(
        f.db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
}
