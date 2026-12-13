use super::*;
use crate::{bootstrap, save, screenplay_history, variants};
use std::path::PathBuf;
use tempfile::TempDir;
fn id() -> String {
    ids::new_id().unwrap()
}
struct Fixture {
    _root: TempDir,
    path: PathBuf,
    db: Connection,
    project: String,
    actor: String,
    source: variants::Variant,
    script: Snapshot,
    creation: super::super::Create,
}
impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("node-script.sqlite");
        let project = id();
        let actor = id();
        bootstrap::initialize(root.path(), &path, &project, "归档合成项目").unwrap();
        let mut db = crate::studio_tests::migrate_and_connect(root.path(), &path, &project);
        let work = save::create_work(&mut db, &project, &actor, "合成作品", &id()).unwrap();
        let (template, level, node) = (id(), id(), id());
        db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?1,?2,'单场',1,1)",params![template,project]).unwrap();
        db.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,node_type,allow_children,created_at,updated_at) VALUES(?1,?2,1,'场','terminal',0,1,1)",params![level,template]).unwrap();
        db.execute(
            "UPDATE works SET structure_template_id=?1 WHERE id=?2",
            params![template, work.id],
        )
        .unwrap();
        db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at) VALUES(?1,?2,?3,?4,'江畔',0,1,1)",params![node,work.id,template,level]).unwrap();
        let v = variants::create(
            &mut db,
            &project,
            &actor,
            &variants::Create {
                project_id: project.clone(),
                work_id: work.id.clone(),
                node_id: node.clone(),
                expected_node_revision: 1,
                name: "原作".into(),
                mode: "blank".into(),
                source_variant_id: None,
                expected_source_revision: None,
                expected_source_block_revision: None,
                relation_type: None,
                command_id: id(),
            },
        )
        .unwrap();
        let source = variants::save(
            &mut db,
            &project,
            &actor,
            &variants::Edit {
                project_id: project.clone(),
                work_id: work.id.clone(),
                node_id: node.clone(),
                variant_id: v.id,
                expected_revision: v.revision,
                expected_block_revision: v.block_revision,
                text: "原作\r\n\r\n海风𠮷。".into(),
                copy_on_write: false,
                restore_revision_id: None,
                command_id: id(),
            },
        )
        .unwrap();
        let creation = super::super::Create {
            project_id: project.clone(),
            work_id: work.id,
            node_id: node,
            source_variant_id: source.id.clone(),
            expected_node_revision: source.node_revision,
            expected_source_revision: source.revision,
            expected_block_revision: source.block_revision,
            title: "江畔改编".into(),
            seed_from_text: true,
            command_id: id(),
        };
        let script = super::super::create(&mut db, &project, &actor, &creation).unwrap();
        Self {
            _root: root,
            path,
            db,
            project,
            actor,
            source,
            script,
            creation,
        }
    }
    fn request(&self, action: Action) -> Request {
        let e = list(&self.db, &self.project, &self.script.work_id)
            .unwrap()
            .entries
            .remove(0);
        Request {
            project_id: self.project.clone(),
            work_id: self.script.work_id.clone(),
            document_id: e.document_id,
            node_id: e.node_id,
            variant_id: e.variant_id,
            expected_document_revision: e.document_revision,
            expected_variant_revision: e.variant_revision,
            expected_node_revision: e.node_revision,
            action,
            command_id: id(),
        }
    }
    fn run(&mut self, r: &Request) -> Result<Outcome, String> {
        mutate(&mut self.db, &self.project, &self.actor, r)
    }
    fn preserved(&self) -> Value {
        let mut all = serde_json::Map::new();
        for table in [
            "content_blocks",
            "content_variant_items",
            "document_items",
            "document_node_links",
            "variant_relations",
            "content_block_relations",
            "revisions",
        ] {
            let mut q = self
                .db
                .prepare(&format!("SELECT * FROM {table} ORDER BY rowid"))
                .unwrap();
            let columns = q.column_count();
            let mut rows = q.query([]).unwrap();
            let mut data = vec![];
            while let Some(row) = rows.next().unwrap() {
                data.push(
                    (0..columns)
                        .map(|i| format!("{:?}", row.get_ref(i).unwrap()))
                        .collect::<Vec<_>>(),
                )
            }
            all.insert(table.into(), json!(data));
        }
        Value::Object(all)
    }
    fn node(&self, action: &str) -> Result<Value, String> {
        let view = crate::project::structure::test_dispatch(
            &self.db,
            &self.project,
            &self.actor,
            "structure_read",
            &json!({"workId":self.script.work_id,"documentId":self.source_document()}),
        )?;
        crate::project::structure::test_dispatch(
            &self.db,
            &self.project,
            &self.actor,
            "structure_edit",
            &json!({"request":{"workId":self.script.work_id,"documentId":self.source_document(),"expectedRevision":view["revision"],"commandId":id(),"action":{"kind":action,"nodeId":self.source.node_id}}}),
        )
    }
    fn source_document(&self) -> String {
        self.db
            .query_row(
                "SELECT id FROM documents WHERE work_id=?1 AND editor_type='novel'",
                [&self.script.work_id],
                |r| r.get(0),
            )
            .unwrap()
    }
}
#[test]
fn archive_reopen_restore_keeps_every_body_identity_and_history_and_replays_current_state() {
    let mut f = Fixture::new();
    let immutable = f.preserved();
    let source = f.source.clone();
    let archive = f.request(Action::Archive);
    let first = f.run(&archive).unwrap();
    assert!(first.catalog.entries[0].archived);
    assert!(!first.replayed);
    assert_eq!(f.preserved(), immutable);
    assert!(get(&f.db, &f.project, &f.script.document_id).is_err());
    assert!(super::super::create(&mut f.db, &f.project, &f.actor, &f.creation).is_err());
    assert!(
        variants::list(&f.db, &f.project, &f.script.work_id)
            .unwrap()
            .nodes[0]
            .screenplays
            .is_empty()
    );
    let count = f.db.total_changes();
    assert!(f.run(&archive).unwrap().replayed);
    assert_eq!(f.db.total_changes(), count);
    f.db = Connection::open(&f.path).unwrap();
    f.db.execute_batch(
        "PRAGMA foreign_keys=ON;PRAGMA recursive_triggers=ON;PRAGMA trusted_schema=OFF;",
    )
    .unwrap();
    assert!(list(&f.db, &f.project, &f.script.work_id).unwrap().entries[0].archived);
    let restore = f.request(Action::Restore);
    let restored = f.run(&restore).unwrap();
    assert!(!restored.catalog.entries[0].archived);
    assert_eq!(f.preserved(), immutable);
    let current = get(&f.db, &f.project, &f.script.document_id).unwrap();
    assert_eq!(current.lines, f.script.lines);
    assert_eq!(current.revision, 3);
    assert_eq!(
        screenplay_history::list(&f.db, &f.project, &f.script.work_id, &f.script.document_id)
            .unwrap()
            .len(),
        1
    );
    let original = variants::get(&f.db, &f.project, &source.work_id, &source.id).unwrap();
    assert_eq!(original.text, source.text);
    assert_eq!(original.revision, source.revision);
    assert_eq!(original.block_revision, source.block_revision);
    let before = f.db.total_changes();
    let delayed = f.run(&archive).unwrap();
    assert!(delayed.replayed);
    assert!(delayed.receipt.archived);
    assert!(!delayed.catalog.entries[0].archived);
    assert_eq!(f.db.total_changes(), before);
    let operations:i64=f.db.query_row("SELECT count(*) FROM edit_operations WHERE operation_type='screenplay.variant_lifecycle'",[],|r|r.get(0)).unwrap();
    assert_eq!(operations, 2);
    assert_eq!(
        f.db.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
            .get::<_, i64>(
            0
        ))
        .unwrap(),
        0
    );
}
#[test]
fn dependencies_require_explicit_script_then_node_actions_and_never_restore_a_node_implicitly() {
    let mut f = Fixture::new();
    assert!(f.node("archive").unwrap_err().contains("节点剧本管理"));
    let r = f.request(Action::Archive);
    f.run(&r).unwrap();
    f.node("archive").unwrap();
    let e = &list(&f.db, &f.project, &f.script.work_id).unwrap().entries[0];
    assert!(e.node_archived);
    let restore = f.request(Action::Restore);
    let changes = f.db.total_changes();
    assert_eq!(f.run(&restore).err().unwrap(), UNAVAILABLE);
    assert_eq!(f.db.total_changes(), changes);
    f.node("restore").unwrap();
    let r = f.request(Action::Restore);
    f.run(&r).unwrap();
    assert!(get(&f.db, &f.project, &f.script.document_id).is_ok());
    assert!(f.node("archive").is_err());
}
#[test]
fn rejects_stale_scope_drafts_and_reused_keys_and_rolls_back_a_late_secondary_failure() {
    let mut f = Fixture::new();
    let other = save::create_work(&mut f.db, &f.project, &f.actor, "另一个作用域", &id()).unwrap();
    let r = f.request(Action::Archive);
    let mut wrong = r.clone();
    wrong.expected_variant_revision += 1;
    let old = f.preserved();
    assert_eq!(f.run(&wrong).err().unwrap(), "REVISION_CONFLICT");
    assert_eq!(f.preserved(), old);
    wrong = r.clone();
    wrong.work_id = other.id;
    assert_eq!(f.run(&wrong).err().unwrap(), "COMMAND_PERMISSION_DENIED");
    assert_eq!(f.preserved(), old);
    wrong = r.clone();
    wrong.project_id = id();
    assert_eq!(f.run(&wrong).err().unwrap(), "COMMAND_PERMISSION_DENIED");
    f.db.execute_batch("CREATE TEMP TRIGGER refuse_lifecycle BEFORE INSERT ON edit_operations WHEN NEW.operation_type='screenplay.variant_lifecycle' BEGIN SELECT RAISE(ABORT,'synthetic');END;").unwrap();
    assert!(f.run(&r).is_err());
    assert_eq!(f.preserved(), old);
    assert!(!list(&f.db, &f.project, &f.script.work_id).unwrap().entries[0].archived);
    assert_eq!(
        f.db.query_row(
            "SELECT count(*) FROM command_receipts WHERE command_id=?1",
            [&r.command_id],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    f.db.execute_batch("DROP TRIGGER refuse_lifecycle").unwrap();
    f.run(&r).unwrap();
    wrong = r.clone();
    wrong.action = Action::Restore;
    assert_eq!(f.run(&wrong).err().unwrap(), "IDEMPOTENCY_KEY_REUSED");
}

#[test]
fn available_script_recovery_is_kept_and_blocks_archival_before_any_visibility_change() {
    let mut f = Fixture::new();
    let mut lines = f.script.lines.clone();
    lines[0].text = "未提交稿𠮷".into();
    let stage=serde_json::from_value(json!({"projectId":f.project,"body":{"kind":"screenplay","workId":f.script.work_id,"documentId":f.script.document_id,"expectedRevision":f.script.revision,"lines":lines},"commandId":id()})).unwrap();
    crate::creative_recovery::stage(&mut f.db, &f.project, &f.actor, &stage).unwrap();
    let before = list(&f.db, &f.project, &f.script.work_id)
        .unwrap()
        .entries
        .remove(0);
    assert!(before.pending_draft);
    let r = f.request(Action::Archive);
    let immutable = f.preserved();
    assert_eq!(f.run(&r).err().unwrap(), "RECOVERY_PENDING");
    assert_eq!(f.preserved(), immutable);
    assert_eq!(
        list(&f.db, &f.project, &f.script.work_id).unwrap().entries[0],
        before
    );
    assert_eq!(f.db.query_row("SELECT count(*) FROM save_checkpoints WHERE entity_type='document' AND entity_id=?1 AND status='available'",[&f.script.document_id],|r|r.get::<_,i64>(0)).unwrap(),1);
    assert_eq!(
        f.db.query_row(
            "SELECT count(*) FROM command_receipts WHERE command_id=?1",
            [&r.command_id],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}
#[test]
fn invalid_retained_history_cannot_be_reenabled_and_all_archive_state_rolls_back() {
    let mut f = Fixture::new();
    let r = f.request(Action::Archive);
    f.run(&r).unwrap();
    let before = list(&f.db, &f.project, &f.script.work_id)
        .unwrap()
        .entries
        .remove(0);
    f.db.execute("UPDATE content_blocks SET content_json=json_set(content_json,'$.text','合成损坏') WHERE owner_variant_id=?1",[&before.variant_id]).unwrap();
    let poisoned = f.preserved();
    let restore = f.request(Action::Restore);
    assert_eq!(f.run(&restore).err().unwrap(), "HISTORY_INVALID");
    assert_eq!(f.preserved(), poisoned);
    assert_eq!(
        list(&f.db, &f.project, &f.script.work_id).unwrap().entries[0],
        before
    );
    assert_eq!(
        f.db.query_row(
            "SELECT count(*) FROM command_receipts WHERE command_id=?1",
            [&restore.command_id],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}

#[test]
fn a_late_counter_change_cannot_publish_a_receipt_for_a_different_node_state() {
    let mut f = Fixture::new();
    let r = f.request(Action::Archive);
    let before = list(&f.db, &f.project, &f.script.work_id)
        .unwrap()
        .entries
        .remove(0);
    let immutable = f.preserved();
    f.db.execute_batch("CREATE TEMP TRIGGER shift_counter BEFORE INSERT ON edit_operations WHEN NEW.operation_type='screenplay.node_archive' BEGIN UPDATE story_nodes SET revision=revision+1 WHERE id IN(SELECT node_id FROM document_node_links WHERE document_id=NEW.target_id);END;").unwrap();
    assert!(f.run(&r).is_err());
    assert_eq!(f.preserved(), immutable);
    assert_eq!(
        list(&f.db, &f.project, &f.script.work_id).unwrap().entries[0],
        before
    );
    assert_eq!(
        f.db.query_row(
            "SELECT count(*) FROM command_receipts WHERE command_id=?1",
            [&r.command_id],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}

#[test]
fn an_unconfirmed_receipt_never_acknowledges_an_owner_counter_that_went_backwards() {
    let mut f = Fixture::new();
    let r = f.request(Action::Archive);
    let result = f.run(&r).unwrap();
    f.db.execute(
        "UPDATE content_variants SET revision=revision-1 WHERE id=?1",
        [&result.receipt.variant_id],
    )
    .unwrap();
    let changed = f.db.total_changes();
    assert_eq!(f.run(&r).err().unwrap(), "HISTORY_INVALID");
    assert_eq!(f.db.total_changes(), changed);
}
