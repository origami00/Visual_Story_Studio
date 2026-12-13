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
        current(&self.db, &self.project, &self.work.id, None)
            .unwrap()
            .1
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
    let (work, view) = current(&db, &f.project, &f.work.id, None).unwrap();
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
    let (work, view) = current(&reopened, &f.project, &f.work.id, None).unwrap();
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
    assert!(current(&reopened, &f.project, &f.work.id, None).is_ok());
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

#[test]
fn multi_document_routing_preserves_legacy_history_and_variant_references() {
    use crate::{chapters, save, screenplay, variants};

    let mut f = Fixture::new();
    // Write a genuine v1 aggregate and command receipt in the same schema the
    // earlier desktop used. The newer application must never rewrite it.
    let before = f.view();
    let legacy_payload =
        json!({"kind":"createTemplate","name":"旧骨架","description":"","levels":["场"]});
    let request = f.request(legacy_payload);
    let command = Command::new(&f.project, &f.actor, &request.command_id, "structure.edit",
        json!({"work_id":request.work_id,"expected_revision":request.expected_revision,"action":request.action})).unwrap();
    let tx = f.db.unchecked_transaction().unwrap();
    let now = ids::now_ms();
    let old_view = store::apply(&tx, &f.project, &f.work, &before, &request.action, now).unwrap();
    let effect =
        history::write_legacy_fixture(&tx, &f.project, &before, &old_view, &command, now).unwrap();
    let legacy_id = effect.result["snapshot_id"].as_str().unwrap().to_owned();
    command.start(&tx, &f.work, now).unwrap();
    command.record(&tx, &f.work, now, effect).unwrap();
    tx.commit().unwrap();
    let snapshot_bytes = |db: &Connection| -> String {
        db.query_row(
            "SELECT snapshot_json FROM revisions WHERE id=?1",
            [&legacy_id],
            |r| r.get(0),
        )
        .unwrap()
    };
    let frozen = snapshot_bytes(&f.db);

    // Imported projects can already contain multiple independent novel
    // documents. Seed one using the same frozen placement shape.
    let second_doc = id();
    let item = id();
    let block = id();
    f.db.execute(
        "INSERT INTO documents(id,work_id,title,created_at,updated_at)
        VALUES(?1,?2,'乙稿',1,1)",
        params![second_doc, f.work.id],
    )
    .unwrap();
    f.db.execute("INSERT INTO content_blocks(id,origin_document_id,owner_document_id,block_type,content_json,created_at,updated_at)
        VALUES(?1,?2,?2,'vss.plain_text.v1',?3,1,1)", params![block,second_doc,json!({"text":"乙稿正文。"}).to_string()]).unwrap();
    f.db.execute("INSERT INTO document_items(id,document_id,item_type,standalone_content_block_id,created_at,updated_at)
        VALUES(?1,?2,'standalone_content',?3,1,1)", params![item,second_doc,block]).unwrap();
    let script = screenplay::create(
        &mut f.db,
        &f.project,
        &f.actor,
        &f.work.id,
        "合成剧本",
        &id(),
    )
    .unwrap();
    assert!(current(&f.db, &f.project, &f.work.id, None).is_err());
    assert!(current(&f.db, &f.project, &f.work.id, Some(&script.document_id)).is_err());
    let another = save::create_work(&mut f.db, &f.project, &f.actor, "另一部作品", &id()).unwrap();
    assert!(current(&f.db, &f.project, &f.work.id, Some(&another.document_id)).is_err());

    let routed = |db: &Connection, document: &str| {
        current(db, &f.project, &f.work.id, Some(document))
            .unwrap()
            .1
    };
    let request_at = |view: &StructureView, action: Value| -> StructureRequest {
        serde_json::from_value(json!({"workId":f.work.id,"documentId":view.document_id,
            "expectedRevision":view.revision,"commandId":id(),"action":action}))
        .unwrap()
    };
    let apply_at = |db: &Connection, view: &StructureView, action: Value| {
        edit(db, &f.project, &f.actor, &request_at(view, action), || {
            Ok(())
        })
    };

    let sibling = routed(&f.db, &second_doc);
    assert_eq!(sibling.history[0].id, legacy_id);
    assert_eq!(
        history::preview(&f.db, &f.project, &sibling, &sibling.history[0])
            .unwrap()
            .document_id,
        f.work.document_id
    );
    let level = &sibling.template().unwrap().levels[0].id;
    let stale = request_at(
        &sibling,
        json!({"kind":"create","parentId":null,"levelId":level,
        "data":{"title":"陈旧请求","summary":"","notes":"","attributes":{}}}),
    );
    let create = json!({"kind":"create","parentId":null,"levelId":level,
        "data":{"title":"跨文稿场景","summary":"","notes":"","attributes":{}}});
    let request = request_at(&sibling, create.clone());
    let created = edit(&f.db, &f.project, &f.actor, &request, || Ok(())).unwrap();
    assert_eq!(
        edit(&f.db, &f.project, &f.actor, &request, || Ok(())).unwrap(),
        created
    );
    let mut wrong_context = request_at(&routed(&f.db, &f.work.document_id), create);
    wrong_context.command_id = request.command_id;
    assert_eq!(
        edit(&f.db, &f.project, &f.actor, &wrong_context, || Ok(())).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    assert_eq!(
        edit(&f.db, &f.project, &f.actor, &stale, || Ok(())).unwrap_err(),
        CONFLICT
    );
    let node_id = created.selected_id.clone().unwrap();

    let first = routed(&f.db, &f.work.document_id);
    assert_eq!(first.nodes, created.nodes);
    assert!(
        apply_at(
            &f.db,
            &first,
            json!({"kind":"link","nodeId":node_id,"documentId":second_doc,"chapterId":item,
        "expectedDocumentRevision":1,"variantId":null,"createVariant":true})
        )
        .is_err()
    );
    let linked = apply_at(
        &f.db,
        &first,
        json!({"kind":"link","nodeId":node_id,"documentId":f.work.document_id,
        "chapterId":f.work.chapters[0].id,"expectedDocumentRevision":first.document_revision,
        "variantId":null,"createVariant":true}),
    )
    .unwrap();
    let primary =
        variants::get(&f.db, &f.project, &f.work.id, &linked.links[0].variant_id).unwrap();
    assert!(primary.text.is_empty());
    assert_ne!(&primary.block_id, &f.work.chapters[0].block_id);
    let first_link = linked.links[0].id.clone();

    let branch = variants::create(
        &mut f.db,
        &f.project,
        &f.actor,
        &variants::Create {
            project_id: f.project.clone(),
            work_id: f.work.id.clone(),
            node_id: node_id.clone(),
            expected_node_revision: primary.node_revision,
            name: "分支草稿".into(),
            mode: "blank".into(),
            source_variant_id: None,
            expected_source_revision: None,
            expected_source_block_revision: None,
            relation_type: None,
            command_id: id(),
        },
    )
    .unwrap();
    let sibling = routed(&f.db, &second_doc);
    let linked_sibling = apply_at(
        &f.db,
        &sibling,
        json!({"kind":"link","nodeId":node_id,"documentId":second_doc,"chapterId":item,
        "expectedDocumentRevision":1,"variantId":branch.id,"createVariant":false}),
    )
    .unwrap();
    assert_eq!(linked_sibling.links.len(), 2);
    assert!(
        apply_at(
            &f.db,
            &linked_sibling,
            json!({"kind":"unlink","linkId":first_link})
        )
        .is_err()
    );
    let branch = variants::get(&f.db, &f.project, &f.work.id, &branch.id).unwrap();
    let promoted = variants::primary(
        &mut f.db,
        &f.project,
        &f.actor,
        &variants::Primary {
            project_id: f.project.clone(),
            work_id: f.work.id.clone(),
            node_id: node_id.clone(),
            variant_id: branch.id,
            expected_revision: branch.revision,
            expected_node_revision: branch.node_revision,
            previous_primary_id: Some(primary.id.clone()),
            expected_previous_revision: Some(primary.revision),
            command_id: id(),
        },
    )
    .unwrap();
    let after_promotion = routed(&f.db, &second_doc);
    assert_eq!(
        after_promotion.nodes[0].primary_variant_id.as_ref(),
        Some(&promoted.id)
    );
    assert_eq!(
        after_promotion
            .links
            .iter()
            .find(|link| link.id == first_link)
            .unwrap()
            .variant_id,
        primary.id
    );

    let first = manuscripts::get(&f.db, &f.project, &f.work.document_id).unwrap();
    let new_chapter = chapters::edit(
        &mut f.db,
        &f.project,
        &f.actor,
        chapters::Request {
            document: &first.document_id,
            expected: first.revision,
            id: &first.chapters[0].id,
            action: &chapters::ChapterAction::Create {
                title: "另一章".into(),
            },
            command: &id(),
        },
    )
    .unwrap();
    chapters::edit(
        &mut f.db,
        &f.project,
        &f.actor,
        chapters::Request {
            document: &first.document_id,
            expected: new_chapter.work.revision,
            id: &first.chapters[0].id,
            action: &chapters::ChapterAction::Archive,
            command: &id(),
        },
    )
    .unwrap();
    let reopened = Connection::open(&f.path).unwrap();
    let view = routed(&reopened, &second_doc);
    assert!(
        view.links
            .iter()
            .find(|link| link.id == first_link)
            .unwrap()
            .chapter_archived
    );
    assert_eq!(view.history.last().unwrap().id, legacy_id);
    assert_eq!(snapshot_bytes(&reopened), frozen);
    let outline =
        history::preview(&reopened, &f.project, &view, view.history.last().unwrap()).unwrap();
    assert_eq!(outline.document_id, f.work.document_id);
    assert_eq!(
        manuscripts::get(&reopened, &f.project, &second_doc)
            .unwrap()
            .chapters[0]
            .text,
        "乙稿正文。"
    );
    assert_eq!(
        screenplay::get(&reopened, &f.project, &script.document_id)
            .unwrap()
            .revision,
        script.revision
    );
    reopened
        .execute(
            "UPDATE documents SET deleted_at=?2 WHERE id=?1",
            params![second_doc, ids::now_ms()],
        )
        .unwrap();
    assert!(current(&reopened, &f.project, &f.work.id, Some(&second_doc)).is_err());
    let retained = routed(&reopened, &f.work.document_id);
    assert!(
        retained
            .links
            .iter()
            .any(|link| link.document_id == second_doc && link.chapter_archived)
    );
    assert_eq!(retained.history.last().unwrap().id, legacy_id);
    assert!(
        !reopened
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}
