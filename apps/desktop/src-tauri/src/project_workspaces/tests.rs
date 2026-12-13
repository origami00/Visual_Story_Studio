use super::*;
use crate::{manuscripts, save, studio_tests::migrated_memory};
use serde_json::{Value, json};

fn id() -> String {
    ids::new_id().unwrap()
}
fn simple(name: &str) -> Value {
    json!({"name":name,"profile":"adaptive","geometry":{"tree":{"id":"script","kind":"script"}}})
}
fn split() -> Value {
    json!({"id":"x","axis":"x","ratio":0.42,"first":{"id":"ref","kind":"preview"},"second":{"id":"script","kind":"script"}})
}
fn preset() -> Value {
    let mut p = simple("双窗");
    p["geometry"]["tree"] = split();
    p
}
struct Case {
    db: Connection,
    project: String,
    actor: String,
    work: manuscripts::Work,
}
impl Case {
    fn new() -> Self {
        let (mut db, project) = migrated_memory();
        let actor = id();
        let work = save::create_work(&mut db, &project, &actor, "工作空间合成校验", &id()).unwrap();
        Self {
            db,
            project,
            actor,
            work,
        }
    }
    fn directory(&self) -> Directory {
        load(&self.db, &self.project, &self.work.document_id).unwrap()
    }
    fn command(&self, edit: Value) -> Request {
        serde_json::from_value(
            json!({"commandId":id(),"projectId":self.project,"documentId":self.work.document_id,
            "expectedSnapshot":self.directory().snapshot,"edit":edit}),
        )
        .unwrap()
    }
    fn run(&mut self, r: &Request) -> Result<Value, String> {
        commit(&mut self.db, &self.project, &self.actor, r).map(|v| json!(v))
    }
    fn create(&self, name: &str, preset: Value) -> Request {
        self.command(
            json!({"kind":"create","name":name,"description":"安排对照阅读","preset":preset}),
        )
    }
}
#[test]
fn tree_and_slots_reject_missing_editor_duplicates_paths_content_and_unbounded_splits() {
    let accepted =
        |v: Value| serde_json::from_value::<Geometry>(v).is_ok_and(|g| g.checked().is_ok());
    assert!(accepted(json!({"tree":split()})));
    assert!(!accepted(json!({"tree":{"kind":"preview","id":"ref"}})));
    assert!(!accepted(json!({"tree":split(),"slots":[],"text":"body"})));
    assert!(!accepted(
        json!({"tree":split(),"slots":[{"role":"reference","target":{
        "workId":id(),"documentId":id(),"chapterId":id()},"placement":{"x":120}}]})
    ));
    for change in [
        json!({"id":"ref","kind":"script"}),
        json!({"id":"file/path","kind":"history"}),
        json!({"id":"script","kind":"script"}),
        json!({"id":"x","kind":"properties"}),
        json!({"id":"r","kind":"plugin"}),
        json!({"id":"w","kind":"tree","text":"private"}),
    ] {
        let mut tree = split();
        tree["first"] = change;
        assert!(!accepted(json!({"tree":tree})));
    }
    for ratio in [0., 1., -0.1, 2.] {
        let mut tree = split();
        tree["ratio"] = json!(ratio);
        assert!(!accepted(json!({"tree":tree})));
    }
    let mut tree = split();
    for n in 0..23 {
        tree = json!({"id":format!("s-{n}"),"axis":"y","ratio":0.3,"first":tree,
        "second":{"id":format!("l-{n}"),"kind":"properties"}})
    }
    assert!(!accepted(json!({"tree":tree})));
}

#[test]
fn defaults_layout_versions_archive_and_late_receipts_are_serialized() {
    let mut f = Case::new();
    let creation = f.create("写作", simple("单窗"));
    let other = f.create("审阅", preset());
    let first = f.run(&creation).unwrap();
    let key = first["id"].as_str().unwrap();
    assert_eq!(f.run(&other).unwrap_err(), STALE);
    assert!(commit(&mut f.db, &f.project, &id(), &creation).is_err());
    let add = f.command(json!({"kind":"add","id":key,"preset":preset()}));
    let second = f.run(&add).unwrap();
    let second_id = second["layoutId"].as_str().unwrap();
    let choose = f.command(json!({"kind":"select","id":key,"layout":second_id}));
    f.db.execute_batch("CREATE TEMP TRIGGER fail_switch BEFORE UPDATE ON workspace_layouts WHEN NEW.is_active=1 BEGIN SELECT RAISE(ABORT,'late error'); END;").unwrap();
    assert!(f.run(&choose).is_err());
    assert_eq!(f.directory().spaces[0].layouts[0].id, first["layoutId"]);
    f.db.execute_batch("DROP TRIGGER fail_switch;").unwrap();
    f.run(&choose).unwrap();
    let data = f.directory();
    assert_eq!(
        data.spaces[0].layouts.iter().filter(|l| l.active).count(),
        1
    );
    assert_eq!(data.spaces[0].layouts[0].id, second_id);
    let prefer = f.command(json!({"kind":"prefer","id":key}));
    f.run(&prefer).unwrap();
    let create2 = f.create("审阅", preset());
    let other = f.run(&create2).unwrap();
    let another = f.command(json!({"kind":"prefer","id":other["id"]}));
    f.run(&another).unwrap();
    assert!(!f.directory().space(key).unwrap().primary);
    let archive = f.command(json!({"kind":"archive","id":key}));
    f.run(&archive).unwrap();
    assert!(f.directory().space(key).unwrap().archived);
    let restore = f.command(json!({"kind":"restore","id":key}));
    f.run(&restore).unwrap();
    for r in [&creation, &archive, &add, &choose, &prefer] {
        let replay = f.run(r).unwrap();
        assert_eq!(replay["replayed"], true);
        assert_eq!(replay["id"], key);
        let data = f.directory();
        assert!(!data.space(key).unwrap().archived);
        assert_eq!(data.spaces[0].id, other["id"]);
        assert!(data.spaces[0].primary);
        assert_eq!(data.space(key).unwrap().layouts.len(), 2);
    }
    assert_eq!(
        manuscripts::get(&f.db, &f.project, &f.work.document_id)
            .unwrap()
            .revision,
        f.work.revision
    );
}
#[test]
fn slot_target_identity_and_unknown_schema_are_checked_without_erasing_known_layouts() {
    let mut f = Case::new();
    let mut plan = preset();
    let second = save::create_work(&mut f.db, &f.project, &f.actor, "第二部", &id()).unwrap();
    plan["geometry"]["slots"] = json!([{"role":"navigator","target":{"workId":f.work.id,"documentId":second.document_id,
       "chapterId":second.chapters[0].id}}]);
    let forged = f.create("错误上下文", plan.clone());
    assert_eq!(f.run(&forged).unwrap_err(), BLOCKED);
    assert!(f.directory().spaces.is_empty());
    plan["geometry"]["slots"][0]["target"]["workId"] = json!(second.id);
    let create = f.create("精读", plan);
    let saved = f.run(&create).unwrap();
    let key = saved["id"].as_str().unwrap();
    assert!(f.directory().space(key).unwrap().layouts[0].available);
    let activate = f.command(json!({"kind":"prefer","id":key}));
    f.db.execute(
        "UPDATE works SET archived_at=updated_at WHERE id=?1",
        [&second.id],
    )
    .unwrap();
    assert_eq!(f.run(&activate).unwrap_err(), STALE);
    assert!(!f.directory().space(key).unwrap().layouts[0].available);
    let future = id();
    f.db.execute("INSERT INTO workspace_layouts(id,workspace_id,layout_name,layout_json,layout_schema_version,screen_profile,is_active,created_at,updated_at)
        VALUES(?1,?2,'未来','{\"private\":\"future-data\"}',7,'adaptive',0,1,1)",params![future,key]).unwrap();
    let data = f.directory();
    assert_eq!(data.space(key).unwrap().layouts.len(), 2);
    assert!(
        data.space(key)
            .unwrap()
            .layout(&future)
            .unwrap()
            .geometry
            .is_none()
    );
    assert!(
        !serde_json::to_string(&data)
            .unwrap()
            .contains("future-data")
    );
    let choice = f.command(json!({"kind":"select","id":key,"layout":future}));
    assert_eq!(f.run(&choice).unwrap_err(), BLOCKED);
    assert_eq!(
        f.db.query_row(
            "SELECT layout_schema_version FROM workspace_layouts WHERE id=?1",
            [&future],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        7
    );
}
