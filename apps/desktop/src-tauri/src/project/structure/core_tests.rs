//! Real SQLite domain tests. These do not exercise Windows folder handles or IPC.
use super::*;
use tempfile::TempDir;

fn id() -> String {
    ids::new_id().unwrap()
}

struct Fixture {
    _temp: TempDir,
    path: std::path::PathBuf,
    db: Connection,
    project: String,
    actor: String,
    work: Work,
}
impl Fixture {
    fn enable_scenes(&self) {
        self.db.execute_batch(include_str!("../../../../../../crates/migration-runner/database/migrations/009_story_node_relations.sql")).unwrap();
    }
    fn scene(&self, level: &str, change: Value) -> StructureView {
        self.apply(json!({"kind":"scene","sceneLevelId":level,"change":change}))
    }
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("synthetic.sqlite");
        let mut db = Connection::open(&path).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;")
            .unwrap();
        db.execute_batch(include_str!("../../../../../../crates/migration-runner/database/schema_vss_p0_baseline_retrieved_20261115.sql")).unwrap();
        db.execute_batch("CREATE TEMP TABLE vss_migration_context(singleton INTEGER PRIMARY KEY,environment_id TEXT); INSERT INTO vss_migration_context VALUES(1,'development');").unwrap();
        db.execute_batch(include_str!(
            "../../../../../../crates/migration-runner/database/migrations/002_d10_history.sql"
        ))
        .unwrap();
        db.execute_batch(include_str!(
            "../../../../../../crates/migration-runner/database/migrations/003_command_receipts.sql"
        ))
        .unwrap();
        db.execute_batch(include_str!("../../../../../../crates/migration-runner/database/migrations/004_document_work_scope.sql")).unwrap();
        db.execute_batch(include_str!(
            "../../../../../../crates/migration-runner/database/migrations/006_work_metadata.sql"
        ))
        .unwrap();
        let project = id();
        db.execute(
            "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,'合成测试',1,1)",
            [&project],
        )
        .unwrap();
        let actor = id();
        let work = crate::save::create_work(&mut db, &project, &actor, "同名正文", &id()).unwrap();
        Self {
            _temp: temp,
            path,
            db,
            project,
            actor,
            work,
        }
    }
    fn view(&self) -> StructureView {
        current(&self.db, &self.project, &self.work.id).unwrap().1
    }
    fn request(&self, action: Value) -> StructureRequest {
        serde_json::from_value(json!({"workId":self.work.id,"expectedRevision":self.view().revision,"commandId":id(),"action":action})).unwrap()
    }
    fn apply(&self, action: Value) -> StructureView {
        edit(
            &self.db,
            &self.project,
            &self.actor,
            &self.request(action),
            || Ok(()),
        )
        .unwrap()
    }
    fn template(&self) -> StructureView {
        self.apply(json!({"kind":"createTemplate","name":"合成幕场","description":"","levels":["幕","场"]}))
    }
    fn node(&self, level: &str, parent: Option<&str>, title: &str) -> String {
        self.apply(json!({"kind":"create","levelId":level,"parentId":parent,
            "data":{"title":title,"summary":"摘要\n𠮷","notes":"原备注","attributes":{"保留":"<&>"}}})).selected_id.unwrap()
    }
}

#[test]
fn sqlite_scene_details_and_shared_clues_survive_reopen_without_touching_prose() {
    let f = Fixture::new();
    f.enable_scenes();
    let t = f.template();
    let level = &t.template().unwrap().levels[0].id;
    let source = f.node(level, None, "伏笔");
    let target = f.node(level, None, "回收");
    let change = |view: &StructureView, kind: &str| json!({"kind":kind,"nodeId":source,"revision":view.nodes.iter().find(|n|n.id==source).unwrap().revision});
    let mut edit_fields = change(&f.view(), "edit");
    edit_fields["fields"] = json!({"title":"新伏笔","summary":"原样\r\n\n𠮷","status":"planned","goal":"拿到钥匙","conflict":"门锁","outcome":"尚未决定",
        "time":"傍晚","place":"港口","progress":35,"characterIds":[],"eventIds":[],"documentIds":[]});
    let edited = f.scene(level, edit_fields);
    let original_node = edited.nodes.iter().find(|n| n.id == source).unwrap();
    assert_eq!(original_node.data.notes, "原备注");
    assert_eq!(original_node.data.attributes["保留"], "<&>");
    assert_eq!(original_node.status, "planned");
    for note in ["钥匙带着海盐", "照片背面的门牌"] {
        let mut c = change(&f.view(), "addClue");
        c["text"] = json!(note);
        f.scene(level, c);
    }
    let before = f.view();
    let clues = serde_json::to_value(&before.nodes.iter().find(|n| n.id == source).unwrap().scene)
        .unwrap()["clues"]
        .as_array()
        .unwrap()
        .clone();
    for clue in &clues {
        let view = f.view();
        let mut c = change(&view, "resolveClue");
        c["clueId"] = clue["id"].clone();
        c["targetId"] = json!(target);
        c["targetRevision"] = json!(view.nodes.iter().find(|n| n.id == target).unwrap().revision);
        f.scene(level, c);
    }
    assert_eq!(f.view().relations.len(), 1);
    assert_eq!(
        f.view().relations[0].metadata["clueIds"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let mut c = change(&f.view(), "reopenClue");
    c["clueId"] = clues[0]["id"].clone();
    c["targetId"] = json!(target);
    c["targetRevision"] = json!(
        f.view()
            .nodes
            .iter()
            .find(|n| n.id == target)
            .unwrap()
            .revision
    );
    f.scene(level, c);
    assert!(f.view().relations[0].deleted_at.is_none());
    assert_eq!(
        f.view().relations[0].metadata["clueIds"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    f.apply(json!({"kind":"archive","nodeId":target}));
    let archived = f.view();
    let mut c = change(&archived, "reopenClue");
    c["clueId"] = clues[1]["id"].clone();
    c["targetId"] = json!(target);
    c["targetRevision"] = json!(
        archived
            .nodes
            .iter()
            .find(|n| n.id == target)
            .unwrap()
            .revision
    );
    let mut reopened = f.scene(level, c);
    assert!(reopened.relations[0].deleted_at.is_some());
    let db = Connection::open(&f.path).unwrap();
    let (work, view) = current(&db, &f.project, &f.work.id).unwrap();
    assert_eq!(work.chapters, f.work.chapters);
    reopened.selected_id = None;
    assert_eq!(view, reopened);
    assert_eq!(
        view.nodes
            .iter()
            .find(|n| n.id == source)
            .unwrap()
            .data
            .summary,
        "原样\r\n\n𠮷"
    );
    for entry in &view.history {
        assert!(history::preview(&db, &f.project, &view, entry).is_ok());
    }
}

#[test]
fn sqlite_scene_relationship_constraints_and_late_failure_are_atomic() {
    let mut f = Fixture::new();
    f.enable_scenes();
    let t = f.template();
    let level = &t.template().unwrap().levels[0].id;
    let source = f.node(level, None, "源");
    let target = f.node(level, None, "目标");
    let view = f.view();
    let revision = view.nodes.iter().find(|n| n.id == source).unwrap().revision;
    f.scene(
        level,
        json!({"kind":"addClue","nodeId":source,"revision":revision,"text":"单独线索"}),
    );
    let view = f.view();
    let n = view.nodes.iter().find(|n| n.id == source).unwrap();
    let clue = serde_json::to_value(&n.scene).unwrap()["clues"][0]["id"].clone();
    let change = json!({"kind":"resolveClue","nodeId":source,"revision":n.revision,"clueId":clue,"targetId":target,
        "targetRevision":view.nodes.iter().find(|n|n.id==target).unwrap().revision});
    let req = f.request(json!({"kind":"scene","sceneLevelId":level,"change":change}));
    f.db.execute_batch("CREATE TEMP TRIGGER abort_scene AFTER INSERT ON edit_operations WHEN NEW.operation_type='structure.edit' BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    assert_eq!(
        edit(&f.db, &f.project, &f.actor, &req, || Ok(())).unwrap_err(),
        "MIGRATION_SQL_FAILED"
    );
    assert_eq!(f.view(), view);
    assert!(f.view().relations.is_empty());
    f.db.execute_batch("DROP TRIGGER temp.abort_scene").unwrap();
    let mut saved = edit(&f.db, &f.project, &f.actor, &req, || Ok(())).unwrap();
    assert_eq!(
        edit(&f.db, &f.project, &f.actor, &req, || Ok(())).unwrap(),
        saved
    );
    let insert = |db: &Connection, work: &str, a: &str, b: &str| {
        db.execute("INSERT INTO story_node_relations(id,work_id,source_node_id,target_node_id,relation_type,created_at,updated_at) VALUES(?1,?2,?3,?4,'foreshadows',1,1)",params![id(),work,a,b])
    };
    assert!(insert(&f.db, &f.work.id, &source, &source).is_err());
    assert!(insert(&f.db, &f.work.id, &source, &target).is_err());
    let other =
        crate::save::create_work(&mut f.db, &f.project, &f.actor, "另一部作品", &id()).unwrap();
    assert!(insert(&f.db, &other.id, &source, &target).is_err());
    saved.selected_id = None;
    assert_eq!(f.view(), saved);
}

#[test]
fn sqlite_scene_merge_preserves_unknown_metadata_and_historical_seals() {
    let f = Fixture::new();
    f.enable_scenes();
    let template = id();
    let level = id();
    let node = id();
    f.db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?1,?2,'旧模板',1,1)",params![template,f.project]).unwrap();
    f.db.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,node_type,allow_children,created_at,updated_at) VALUES(?1,?2,1,'旧场','terminal',0,1,1)",params![level,template]).unwrap();
    f.db.execute(
        "UPDATE works SET structure_template_id=?1 WHERE id=?2",
        params![template, f.work.id],
    )
    .unwrap();
    let metadata = json!({"schema":"vss.story_node.v1","attributes":{"未知属性":"保留"},"archiveRootId":null,"future":{"nested":[1,"二"]}});
    f.db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,metadata_json,created_at,updated_at) VALUES(?1,?2,?3,?4,'旧场',?5,1,1)",params![node,f.work.id,template,level,metadata.to_string()]).unwrap();
    let view = f.scene(
        &level,
        json!({"kind":"addClue","nodeId":node,"revision":1,"text":"留在节点上"}),
    );
    assert_eq!(
        view.nodes[0].metadata_extensions["future"],
        metadata["future"]
    );
    let persisted: String =
        f.db.query_row(
            "SELECT metadata_json FROM story_nodes WHERE id=?1",
            [&node],
            |r| r.get(0),
        )
        .unwrap();
    let persisted: Value = serde_json::from_str(&persisted).unwrap();
    assert_eq!(persisted["future"], metadata["future"]);
    assert!(history::preview(&f.db, &f.project, &view, &view.history[0]).is_ok());
}

#[test]
fn sqlite_relation_migration_is_atomic_and_keeps_older_structure_history_readable() {
    let mut f = Fixture::new();
    let t = f.template();
    let level = &t.template().unwrap().levels[0].id;
    let source = f.node(level, None, "旧骨架");
    let before = f.view();
    assert!(!before.scene_available);
    {
        let tx = f.db.transaction().unwrap();
        tx.execute_batch(include_str!("../../../../../../crates/migration-runner/database/migrations/009_story_node_relations.sql")).unwrap();
        assert!(scenes::available(&tx).unwrap());
        tx.rollback().unwrap();
    }
    assert!(!scenes::available(&f.db).unwrap());
    assert_eq!(f.view(), before);
    f.enable_scenes();
    let upgraded = f.view();
    assert!(upgraded.scene_available);
    let revision = upgraded
        .nodes
        .iter()
        .find(|n| n.id == source)
        .unwrap()
        .revision;
    let view = f.scene(
        level,
        json!({"kind":"addClue","nodeId":source,"revision":revision,"text":"升级之后"}),
    );
    let old = history::preview(&f.db, &f.project, &view, &before.history[0]).unwrap();
    assert!(!old.scene_available);
    assert!(old.nodes.iter().all(|n| n.scene.is_none()));
    assert_eq!(
        manuscripts::get(&f.db, &f.project, &f.work.document_id)
            .unwrap()
            .chapters,
        f.work.chapters
    );
}

#[test]
fn sqlite_structure_saves_reopens_and_never_changes_independent_prose() {
    let mut f = Fixture::new();
    let prose = "独立正文\r\n\n𠮷字，不需要骨架。";
    crate::save::save(
        &mut f.db,
        &f.project,
        &f.actor,
        crate::save::Edit {
            document: &f.work.document_id,
            chapter: Some(&f.work.chapters[0].id),
            expected: f.work.revision,
            text: prose,
            command: &id(),
        },
    )
    .unwrap();
    assert!(f.view().template_id.is_none());
    let template = f.template();
    let root = f.node(&template.template().unwrap().levels[0].id, None, "开场");
    f.node(
        &template.template().unwrap().levels[1].id,
        Some(&root),
        "同名",
    );
    let before = f.view();
    let reopened = Connection::open(&f.path).unwrap();
    let (work, view) = current(&reopened, &f.project, &f.work.id).unwrap();
    assert_eq!(view, before);
    assert_eq!(work.chapters[0].text, prose);
    assert_eq!(work.revision, 2);
    assert!(
        reopened
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .query([])
            .unwrap()
            .next()
            .unwrap()
            .is_none()
    );
}

#[test]
fn sqlite_retries_and_conflicts_preserve_one_command_and_verified_history() {
    let f = Fixture::new();
    let before = f.view();
    let req =
        f.request(json!({"kind":"createTemplate","name":"合成","description":"","levels":["场"]}));
    let saved = edit(&f.db, &f.project, &f.actor, &req, || Ok(())).unwrap();
    let changes = f.db.total_changes();
    assert_eq!(
        edit(&f.db, &f.project, &f.actor, &req, || Ok(())).unwrap(),
        saved
    );
    assert_eq!(changes, f.db.total_changes());
    let mut reused = f.request(json!({"kind":"selectTemplate","templateId":saved.template_id}));
    reused.command_id = req.command_id.clone();
    assert_eq!(
        edit(&f.db, &f.project, &f.actor, &reused, || Ok(())).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    let mut stale = f.request(json!({"kind":"selectTemplate","templateId":saved.template_id}));
    stale.expected_revision = before.revision;
    assert_eq!(
        edit(&f.db, &f.project, &f.actor, &stale, || Ok(())).unwrap_err(),
        CONFLICT
    );
    assert_eq!(f.view(), saved);
    let entry = &saved.history[0];
    assert_eq!(
        history::preview(&f.db, &f.project, &saved, entry)
            .unwrap()
            .template_id,
        saved.template_id
    );
    let count: i64 =
        f.db.query_row(
            "SELECT count(*) FROM command_receipts WHERE command_type='structure.edit'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn sqlite_link_keeps_prose_writable_and_rejects_foreign_or_broken_references() {
    let mut f = Fixture::new();
    let t = f.template();
    let root = f.node(&t.template().unwrap().levels[0].id, None, "开场");
    let before = manuscripts::get(&f.db, &f.project, &f.work.document_id).unwrap();
    let linked = f.apply(
        json!({"kind":"link","nodeId":root,"documentId":f.work.document_id,
        "chapterId":before.chapters[0].id,"expectedDocumentRevision":before.revision,
        "variantId":null,"createVariant":true}),
    );
    assert_eq!(
        manuscripts::get(&f.db, &f.project, &f.work.document_id)
            .unwrap()
            .chapters,
        before.chapters
    );
    crate::save::save(
        &mut f.db,
        &f.project,
        &f.actor,
        crate::save::Edit {
            document: &f.work.document_id,
            chapter: Some(&before.chapters[0].id),
            expected: before.revision,
            text: "仍可写",
            command: &id(),
        },
    )
    .unwrap();
    let reopened = Connection::open(&f.path).unwrap();
    assert_eq!(
        manuscripts::get(&reopened, &f.project, &f.work.document_id)
            .unwrap()
            .chapters[0]
            .text,
        "仍可写"
    );
    assert!(current(&reopened, &f.project, &f.work.id).is_ok());
    let other =
        crate::save::create_work(&mut f.db, &f.project, &f.actor, "另一部作品", &id()).unwrap();
    assert!(
        f.db.execute(
            "UPDATE document_node_links SET document_id=?1 WHERE id=?2",
            params![other.document_id, linked.links[0].id]
        )
        .is_err()
    );
    f.db.execute(
        "UPDATE document_node_links SET metadata_json='{}' WHERE id=?1",
        [&linked.links[0].id],
    )
    .unwrap();
    assert!(manuscripts::get(&f.db, &f.project, &f.work.document_id).is_err());
}

#[test]
fn sqlite_late_validation_failure_rolls_back_nodes_order_and_receipt() {
    let f = Fixture::new();
    let t = f.template();
    let level = &t.template().unwrap().levels[0].id;
    let first = f.node(level, None, "甲");
    let last = f.node(level, None, "乙");
    let before = f.view();
    let count: i64 =
        f.db.query_row("SELECT count(*) FROM command_receipts", [], |r| r.get(0))
            .unwrap();
    let req = f.request(json!({"kind":"move","nodeId":last,"parentId":null,"index":0}));
    let mut called = 0;
    let guard = std::cell::Cell::new(0);
    assert_eq!(
        edit(&f.db, &f.project, &f.actor, &req, || {
            guard.set(guard.get() + 1);
            if guard.get() > 1 {
                Err("IDENTITY_CHANGED".into())
            } else {
                Ok(())
            }
        })
        .unwrap_err(),
        "IDENTITY_CHANGED"
    );
    called += guard.get();
    assert_eq!(called, 2);
    assert_eq!(f.view(), before);
    assert_eq!(
        f.db.query_row("SELECT count(*) FROM command_receipts", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        count
    );
    let saved = edit(&f.db, &f.project, &f.actor, &req, || Ok(())).unwrap();
    assert_eq!(saved.nodes.iter().find(|n| n.id == last).unwrap().order, 0);
    assert_eq!(saved.nodes.iter().find(|n| n.id == first).unwrap().order, 1);
}
