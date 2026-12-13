use super::*;
use crate::{screenplay, screenplay_history, variants};

fn id() -> String {
    ids::new_id().unwrap()
}
struct Fixture {
    db: Connection,
    project: String,
    actor: String,
    source: variants::Variant,
}
impl Fixture {
    fn new() -> Self {
        let (mut db, project) = crate::studio_tests::migrated_memory();
        let actor = id();
        let work = crate::save::create_work(&mut db, &project, &actor, "合成作品", &id()).unwrap();
        let (template, level, node) = (id(), id(), id());
        db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?1,?2,'合成模板',1,1)",params![template,project]).unwrap();
        db.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,node_type,allow_children,created_at,updated_at) VALUES(?1,?2,1,'章','terminal',0,1,1)",params![level,template]).unwrap();
        db.execute(
            "UPDATE works SET structure_template_id=?1 WHERE id=?2",
            params![template, work.id],
        )
        .unwrap();
        db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at) VALUES(?1,?2,?3,?4,'江边',0,1,1)",params![node,work.id,template,level]).unwrap();
        let base = variants::create(
            &mut db,
            &project,
            &actor,
            &variants::Create {
                project_id: project.clone(),
                work_id: work.id.clone(),
                node_id: node.clone(),
                expected_node_revision: 1,
                name: "小说原版".into(),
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
                work_id: work.id,
                node_id: node,
                variant_id: base.id,
                expected_revision: base.revision,
                expected_block_revision: base.block_revision,
                text: "原作\r\n沿江的路。\r\n\r\n⚓".into(),
                copy_on_write: false,
                restore_revision_id: None,
                command_id: id(),
            },
        )
        .unwrap();
        Self {
            db,
            project,
            actor,
            source,
        }
    }
    fn request(&self) -> Create {
        let v = &self.source;
        Create {
            project_id: self.project.clone(),
            work_id: v.work_id.clone(),
            node_id: v.node_id.clone(),
            source_variant_id: v.id.clone(),
            expected_node_revision: v.node_revision,
            expected_source_revision: v.revision,
            expected_block_revision: v.block_revision,
            title: "改编一稿".into(),
            seed_from_text: true,
            command_id: id(),
        }
    }
    fn run(&mut self, r: &Create) -> Result<Snapshot, String> {
        create(&mut self.db, &self.project, &self.actor, r)
    }
    fn history(&self, s: &Snapshot) -> Result<Vec<screenplay_history::Version>, String> {
        screenplay_history::list(&self.db, &self.project, &s.work_id, &s.document_id)
    }
}
fn edit(s: &Snapshot) -> Request {
    let mut lines = s.lines.clone();
    lines[0].text = "远方汽笛鸣响。".into();
    let mut next = lines[0].clone();
    next.key = id();
    next.kind = "dialogue".into();
    next.text = "等我！".into();
    next.source_keys = Some(vec![lines[0].key.clone()]);
    lines.push(next);
    Request {
        project_id: s.project_id.clone(),
        work_id: s.work_id.clone(),
        kind: "screenplay".into(),
        document_id: s.document_id.clone(),
        expected_revision: s.revision,
        command_id: id(),
        lines,
    }
}
#[test]
fn screenplay_owns_lines_replays_and_restores_without_touching_novel() {
    let mut f = Fixture::new();
    let creation = f.request();
    let s = f.run(&creation).unwrap();
    assert_eq!(s.lines[0].text, f.source.text);
    let owner = link(&f.db, &s.document_id).unwrap();
    assert_eq!(owner.relation_type, "derived_from");
    let c = variants::list(&f.db, &f.project, &s.work_id).unwrap();
    assert_eq!(c.nodes[0].variants.len(), 1);
    assert_eq!(c.nodes[0].screenplays[0].document_id, s.document_id);
    assert!(variants::get(&f.db, &f.project, &s.work_id, &owner.variant_id).is_err());
    let initial = f.history(&s).unwrap().pop().unwrap();
    let r = edit(&s);
    let saved = screenplay::save(&mut f.db, &f.project, &f.actor, &r).unwrap();
    assert_eq!(saved.revision, 2);
    screenplay::save(&mut f.db, &f.project, &f.actor, &r).unwrap();
    assert_eq!(f.run(&creation).unwrap().lines, r.lines);
    assert_eq!(f.history(&s).unwrap().len(), 2);
    let restored = screenplay_history::restore(
        &mut f.db,
        &f.project,
        &f.actor,
        &screenplay_history::Restore {
            project_id: f.project.clone(),
            work_id: s.work_id.clone(),
            document_id: s.document_id.clone(),
            expected_revision: 2,
            version_id: initial.id,
            command_id: id(),
        },
    )
    .unwrap();
    assert_eq!(restored.lines, s.lines);
    assert_eq!(restored.revision, 3);
    assert_eq!(f.history(&s).unwrap().len(), 4);
    let current = variants::get(&f.db, &f.project, &s.work_id, &f.source.id).unwrap();
    assert_eq!(current.text, f.source.text);
    assert_eq!(current.block_revision, f.source.block_revision);
    let count:i64=f.db.query_row("SELECT count(*) FROM edit_operations WHERE target_type='content_variant' AND target_id=?1 AND command_id IS NULL",[&owner.variant_id],|r|r.get(0)).unwrap();
    assert_eq!(count, 3);
    assert_eq!(
        f.db.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
            .get::<_, i64>(
            0
        ))
        .unwrap(),
        0
    );
    let assembly = crate::assembly::list(&f.db, &f.project, &s.work_id).unwrap();
    assert_eq!(json!(assembly)["sources"].as_array().unwrap().len(), 1);
}

#[test]
fn refuses_stale_and_foreign_sources_and_rolls_back_receipt_and_child_failures() {
    let mut f = Fixture::new();
    let r = f.request();
    let mut stale = r.clone();
    stale.expected_block_revision += 1;
    assert_eq!(f.run(&stale).unwrap_err(), "REVISION_CONFLICT");
    let mut wrong = r.clone();
    wrong.project_id = id();
    assert_eq!(f.run(&wrong).unwrap_err(), "COMMAND_PERMISSION_DENIED");
    wrong = r.clone();
    wrong.work_id = id();
    assert!(f.run(&wrong).is_err());
    f.db.execute_batch("CREATE TEMP TRIGGER refuse_secondary BEFORE INSERT ON edit_operations
      WHEN NEW.operation_type='screenplay.variant_content' BEGIN SELECT RAISE(ABORT,'synthetic');END;").unwrap();
    assert!(f.run(&r).is_err());
    assert_eq!(
        f.db.query_row(
            "SELECT count(*) FROM command_receipts WHERE command_id=?1",
            [&r.command_id],
            |row| row.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    assert_eq!(
        f.db.query_row(
            "SELECT count(*) FROM content_variants WHERE variant_type='screenplay'",
            [],
            |row| row.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    f.db.execute_batch("DROP TRIGGER refuse_secondary").unwrap();
    let mut blank = r.clone();
    blank.seed_from_text = false;
    let s = f.run(&blank).unwrap();
    assert!(s.lines[0].text.is_empty());
    assert!(f.run(&r).is_err());
    let r = edit(&s);
    f.db.execute_batch(
        "CREATE TEMP TRIGGER refuse_second_line BEFORE INSERT ON document_items
        WHEN NEW.sort_order=1 BEGIN SELECT RAISE(ABORT,'synthetic');END;",
    )
    .unwrap();
    assert!(screenplay::save(&mut f.db, &f.project, &f.actor, &r).is_err());
    let current = screenplay::get(&f.db, &f.project, &s.document_id).unwrap();
    assert_eq!(current.lines, s.lines);
    assert_eq!(current.revision, s.revision);
    assert_eq!(f.history(&s).unwrap().len(), 1);
}

#[test]
fn never_accepts_broken_variant_or_historical_provenance_as_standalone() {
    let mut f = Fixture::new();
    let s = f.run(&f.request()).unwrap();
    let r = edit(&s);
    screenplay::save(&mut f.db, &f.project, &f.actor, &r).unwrap();
    let changed =
        f.db.execute(
            "UPDATE content_blocks SET content_json=json_set(content_json,'$.text','旧稿已改变')
        WHERE id IN (SELECT target_block_id FROM content_block_relations WHERE source_block_id=?1)",
            [&f.source.block_id],
        )
        .unwrap();
    assert_eq!(changed, 1);
    assert_eq!(f.history(&s).unwrap_err(), "HISTORY_INVALID");
    f.db.execute(
        "UPDATE document_node_links SET metadata_json='{}' WHERE document_id=?1",
        [&s.document_id],
    )
    .unwrap();
    assert!(screenplay::get(&f.db, &f.project, &s.document_id).is_err());
    assert!(variants::list(&f.db, &f.project, &s.work_id).is_err());
}

pub(crate) fn cli_fixture() -> (Connection, String, String, Snapshot, Create) {
    let mut f = Fixture::new();
    let creation = f.request();
    let script = f.run(&creation).unwrap();
    (f.db, f.project, f.actor, script, creation)
}

#[test]
fn shared_prose_can_fork_and_change_without_rewriting_the_original_screenplay() {
    let mut f = Fixture::new();
    let original = f.source.clone();
    let mut reference = variants::Create {
        project_id: f.project.clone(),
        work_id: original.work_id.clone(),
        node_id: original.node_id.clone(),
        expected_node_revision: original.node_revision,
        name: "参考稿".into(),
        mode: "reference".into(),
        source_variant_id: Some(original.id.clone()),
        expected_source_revision: Some(original.revision),
        expected_source_block_revision: Some(original.block_revision),
        relation_type: Some("references".into()),
        command_id: id(),
    };
    f.source = variants::create(&mut f.db, &f.project, &f.actor, &reference).unwrap();
    let creation = f.request();
    let s = f.run(&creation).unwrap();
    let owner = link(&f.db, &s.document_id).unwrap();
    assert_eq!(owner.source_variant_id, f.source.id);
    assert_eq!(owner.source_block_id, original.block_id);
    let initial = f.history(&s).unwrap().pop().unwrap();
    for v in [&f.source, &original] {
        let request = variants::Edit {
            project_id: f.project.clone(),
            work_id: v.work_id.clone(),
            node_id: v.node_id.clone(),
            variant_id: v.id.clone(),
            expected_revision: v.revision,
            expected_block_revision: v.block_revision,
            text: if v.reference {
                "已独立改写参考稿"
            } else {
                "后来改写的原版"
            }
            .into(),
            copy_on_write: v.reference,
            restore_revision_id: None,
            command_id: id(),
        };
        let new = variants::save(&mut f.db, &f.project, &f.actor, &request).unwrap();
        assert_eq!(new.block_id != original.block_id, v.reference);
    }
    let reopened = screenplay::get(&f.db, &f.project, &s.document_id).unwrap();
    assert_eq!(reopened.lines, s.lines);
    assert_eq!(f.run(&creation).unwrap().lines, s.lines);
    screenplay::save(&mut f.db, &f.project, &f.actor, &edit(&reopened)).unwrap();
    let restored = screenplay_history::restore(
        &mut f.db,
        &f.project,
        &f.actor,
        &screenplay_history::Restore {
            project_id: f.project.clone(),
            work_id: s.work_id.clone(),
            document_id: s.document_id.clone(),
            expected_revision: 2,
            version_id: initial.id,
            command_id: id(),
        },
    )
    .unwrap();
    assert_eq!(restored.lines[0].text, original.text);
    assert_eq!(link(&f.db, &s.document_id).unwrap(), owner);
    // A different valid prose block in the same Work is not the recorded origin.
    reference.expected_node_revision = variants::get(&f.db, &f.project, &s.work_id, &original.id)
        .unwrap()
        .node_revision;
    reference.mode = "blank".into();
    reference.source_variant_id = None;
    reference.expected_source_revision = None;
    reference.expected_source_block_revision = None;
    reference.relation_type = None;
    reference.command_id = id();
    let unrelated = variants::create(&mut f.db, &f.project, &f.actor, &reference).unwrap();
    f.db.execute("UPDATE document_node_links SET metadata_json=json_set(metadata_json,'$.sourceBlockId',?1,'$.sourceBlockRevision',1) WHERE id=?2",
        params![unrelated.block_id,owner.link_id]).unwrap();
    assert_eq!(
        screenplay::get(&f.db, &f.project, &s.document_id).unwrap_err(),
        LINKED
    );
}
