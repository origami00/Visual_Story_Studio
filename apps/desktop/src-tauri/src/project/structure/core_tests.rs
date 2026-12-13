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
