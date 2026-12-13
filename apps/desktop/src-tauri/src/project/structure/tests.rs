//! These fixtures use only temporary Development packages and the real schema.
use super::*;
use crate::{chapters::ChapterAction, folder::FolderGuard};
use std::fs;
use tempfile::TempDir;

fn id() -> String {
    ids::new_id().unwrap()
}

fn fixture() -> (TempDir, Project, Work) {
    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("bindings");
    let root = temp.path().join("试写");
    fs::create_dir(&profile).unwrap();
    fs::create_dir(&root).unwrap();
    let mut project =
        Project::create(&profile, FolderGuard::open(&root).unwrap(), "合成项目").unwrap();
    let work = project.create_work("木棉", &id()).unwrap();
    (temp, project, work)
}

fn request(view: &StructureView, action: Value) -> StructureRequest {
    serde_json::from_value(json!({
        "workId":view.work_id,"expectedRevision":view.revision,"commandId":id(),"action":action
    }))
    .unwrap()
}

fn apply(p: &mut Project, view: &mut StructureView, action: Value) -> Option<String> {
    let expected = view.revision + 1;
    *view = p.structure_edit(&request(view, action)).unwrap();
    assert_eq!(view.revision, expected);
    assert_eq!(view.history[0].revision, expected);
    view.selected_id.clone()
}

fn template(p: &mut Project, work: &Work) -> StructureView {
    let mut view = p.structure_read(&work.id, None).unwrap();
    apply(
        p,
        &mut view,
        json!({"kind":"createTemplate","name":"长篇","description":"自定层级",
        "levels":["卷","幕","片刻"]}),
    );
    view
}

fn data(title: &str) -> Value {
    json!({"title":title,"summary":"节奏\n🌊","notes":"草图\r\n甲",
        "attributes":{"视角":"阿宁","线索":"门牌 <&>"}})
}

fn create(
    p: &mut Project,
    view: &mut StructureView,
    level: usize,
    parent: Option<&str>,
    title: &str,
) -> String {
    let level_id = view.template().unwrap().levels[level].id.clone();
    apply(
        p,
        view,
        json!({"kind":"create","levelId":level_id,"parentId":parent,
        "data":data(title)}),
    )
    .unwrap()
}

fn node<'a>(view: &'a StructureView, id: &str) -> &'a Node {
    view.nodes.iter().find(|n| n.id == id).unwrap()
}

fn rejected(p: &mut Project, view: &StructureView, action: Value) {
    let before = p.structure_read(&view.work_id, None).unwrap();
    let count = p.db.total_changes();
    assert!(p.structure_edit(&request(view, action)).is_err());
    assert_eq!(p.structure_read(&view.work_id, None).unwrap(), before);
    assert_eq!(p.db.total_changes(), count);
}

#[test]
fn templates_are_versioned_scoped_and_never_required_for_writing() {
    let (_temp, mut p, work) = fixture();
    let note = "只写正文，不建骨架。\n";
    p.save_text(&work.document_id, work.revision, note, &id())
        .unwrap();
    let empty = p.structure_read(&work.id, None).unwrap();
    assert!(empty.template_id.is_none() && empty.nodes.is_empty() && empty.links.is_empty());
    rejected(
        &mut p,
        &empty,
        json!({"kind":"createTemplate","name":"重复","description":"","levels":["卷"," 卷 "]}),
    );
    let mut a = template(&mut p, &work);
    let first = a.template().unwrap().clone();
    assert_eq!(first.levels[0].index, 1);
    assert_eq!(first.levels[2].kind, "terminal");
    let other = p.create_work("其他作品", &id()).unwrap();
    let mut b = p.structure_read(&other.id, None).unwrap();
    apply(
        &mut p,
        &mut b,
        json!({"kind":"createTemplate","name":"长篇","description":"",
        "levels":["场","镜头"]}),
    );
    assert_eq!(b.template().unwrap().version, 2);
    let second = b.template_id.clone();
    apply(
        &mut p,
        &mut b,
        json!({"kind":"selectTemplate","templateId":first.id}),
    );
    let foreign = create(&mut p, &mut b, 0, None, "同名");
    let root = create(&mut p, &mut a, 0, None, "同名");
    assert_eq!(a.template().unwrap(), &first);
    rejected(
        &mut p,
        &a,
        json!({"kind":"create","parentId":foreign,"levelId":first.levels[1].id,"data":data("错")}),
    );
    rejected(
        &mut p,
        &a,
        json!({"kind":"create","parentId":root,"levelId":first.levels[2].id,"data":data("隔层")}),
    );
    rejected(
        &mut p,
        &a,
        json!({"kind":"update","nodeId":foreign,"data":data("拒绝")}),
    );
    rejected(
        &mut p,
        &a,
        json!({"kind":"selectTemplate","templateId":second}),
    );
    apply(&mut p, &mut a, json!({"kind":"archive","nodeId":root}));
    rejected(
        &mut p,
        &a,
        json!({"kind":"createTemplate","name":"替换","description":"","levels":["章"]}),
    );
    assert_eq!(
        p.current_work(&work.document_id).unwrap().chapters[0].text,
        note
    );
    assert!(
        p.history_list(&work.document_id, &work.chapters[0].id)
            .is_ok()
    );
}

#[test]
fn moves_copy_an_independent_tree_and_restore_only_the_requested_archive() {
    let (_temp, mut p, work) = fixture();
    let mut view = template(&mut p, &work);
    let a = create(&mut p, &mut view, 0, None, "甲");
    let b = create(&mut p, &mut view, 0, None, "乙");
    let x = create(&mut p, &mut view, 1, Some(&a), "重名");
    let y = create(&mut p, &mut view, 1, Some(&a), "重名");
    let z = create(&mut p, &mut view, 2, Some(&x), "细节");
    let prior = create(&mut p, &mut view, 2, Some(&x), "先归档");
    let level = view.template().unwrap().levels[2].id.clone();
    rejected(
        &mut p,
        &view,
        json!({"kind":"create","parentId":z,"levelId":level,"data":data("再下级")}),
    );
    for parent in [&a, &x, &z] {
        rejected(
            &mut p,
            &view,
            json!({"kind":"move","nodeId":a,"parentId":parent,"index":0}),
        );
    }
    rejected(
        &mut p,
        &view,
        json!({"kind":"move","nodeId":x,"parentId":b,"index":2}),
    );
    apply(
        &mut p,
        &mut view,
        json!({"kind":"move","nodeId":b,"parentId":null,"index":0}),
    );
    assert_eq!(node(&view, &a).order, 1);
    apply(
        &mut p,
        &mut view,
        json!({"kind":"move","nodeId":x,"parentId":b,"index":0}),
    );
    assert_eq!(node(&view, &y).order, 0);
    assert_eq!(node(&view, &x).parent_id.as_ref(), Some(&b));
    assert_eq!(node(&view, &z).parent_id.as_ref(), Some(&x));
    apply(&mut p, &mut view, json!({"kind":"archive","nodeId":prior}));
    let copy = apply(
        &mut p,
        &mut view,
        json!({"kind":"copy","nodeId":x,"parentId":a,"index":0}),
    )
    .unwrap();
    assert_ne!(copy, x);
    assert_eq!(node(&view, &copy).data, node(&view, &x).data);
    assert_eq!(node(&view, &y).order, 1);
    let copied: Vec<_> = view
        .nodes
        .iter()
        .filter(|n| n.parent_id.as_ref() == Some(&copy))
        .collect();
    assert_eq!(copied.len(), 1);
    assert_ne!(copied[0].id, z);
    apply(&mut p, &mut view, json!({"kind":"archive","nodeId":b}));
    assert_eq!(node(&view, &z).archive_root_id.as_ref(), Some(&b));
    assert_eq!(node(&view, &a).order, 0);
    rejected(&mut p, &view, json!({"kind":"restore","nodeId":prior}));
    rejected(&mut p, &view, json!({"kind":"restore","nodeId":z}));
    apply(&mut p, &mut view, json!({"kind":"restore","nodeId":b}));
    assert!(!node(&view, &z).archived);
    assert!(node(&view, &prior).archived);
    apply(&mut p, &mut view, json!({"kind":"restore","nodeId":prior}));
    assert!(view.nodes.iter().all(|n| !n.archived));
}

fn link(node: &str, work: &Work, index: usize, variant: Option<&str>) -> Value {
    json!({"kind":"link","nodeId":node,"documentId":work.document_id,
        "chapterId":work.chapters[index].id,"expectedDocumentRevision":work.revision,
        "variantId":variant,"createVariant":variant.is_none()})
}

#[test]
fn explicit_references_follow_placements_not_content_blocks_or_titles() {
    let (_temp, mut p, work) = fixture();
    let doc = &work.document_id;
    p.save_text(doc, work.revision, "上半下半", &id()).unwrap();
    let mut view = template(&mut p, &work);
    let root = create(&mut p, &mut view, 0, None, "第一章");
    let next = create(&mut p, &mut view, 0, None, "第一章");
    let before = p.current_work(doc).unwrap();
    let mut missing = link(&root, &before, 0, None);
    missing["createVariant"] = json!(false);
    rejected(&mut p, &view, missing);
    let other = p.create_work("其他作品", &id()).unwrap();
    rejected(&mut p, &view, link(&root, &other, 0, None));
    apply(&mut p, &mut view, link(&root, &before, 0, None));
    let variant = node(&view, &root).primary_variant_id.clone().unwrap();
    let initial = view.history[0].id.clone();
    assert_eq!(p.current_work(doc).unwrap().chapters, before.chapters);
    rejected(&mut p, &view, link(&next, &before, 0, Some(&variant)));
    apply(&mut p, &mut view, link(&next, &before, 0, None));
    let split = ChapterAction::Split {
        title: "下半".into(),
        offset: 2,
    };
    let two = p
        .edit_chapters(doc, before.revision, &before.chapters[0].id, &split, &id())
        .unwrap()
        .work;
    assert_ne!(two.chapters[0].block_id, before.chapters[0].block_id);
    assert_eq!(two.chapters[0].id, before.chapters[0].id);
    let mut stale = link(&root, &two, 1, Some(&variant));
    stale["expectedDocumentRevision"] = json!(before.revision);
    rejected(&mut p, &view, stale);
    apply(&mut p, &mut view, link(&root, &two, 1, Some(&variant)));
    assert_eq!(view.links.iter().filter(|l| l.node_id == root).count(), 2);
    assert_eq!(
        view.links
            .iter()
            .filter(|l| l.chapter_id == two.chapters[0].id)
            .count(),
        2
    );
    let copy = apply(
        &mut p,
        &mut view,
        json!({"kind":"copy","nodeId":root,"parentId":null,"index":2}),
    )
    .unwrap();
    assert!(node(&view, &copy).primary_variant_id.is_none());
    assert_eq!(view.links.len(), 3);
    let right = &two.chapters[1].id;
    let merged = p
        .edit_chapters(doc, two.revision, right, &ChapterAction::Merge, &id())
        .unwrap()
        .work;
    view = p.structure_read(&work.id, None).unwrap();
    let archived = view.links.iter().find(|l| &l.chapter_id == right).unwrap();
    assert!(archived.chapter_archived);
    let target = archived.id.clone();
    let restored = p
        .edit_chapters(doc, merged.revision, right, &ChapterAction::Restore, &id())
        .unwrap()
        .work;
    view = p.structure_read(&work.id, None).unwrap();
    assert!(
        !view
            .links
            .iter()
            .find(|l| l.id == target)
            .unwrap()
            .chapter_archived
    );
    apply(&mut p, &mut view, json!({"kind":"archive","nodeId":root}));
    assert_eq!(view.links.len(), 3);
    apply(&mut p, &mut view, json!({"kind":"restore","nodeId":root}));
    apply(&mut p, &mut view, json!({"kind":"unlink","linkId":target}));
    assert_eq!(view.links.len(), 2);
    assert_eq!(
        node(&view, &root).primary_variant_id.as_ref(),
        Some(&variant)
    );
    assert_eq!(p.current_work(doc).unwrap().chapters, restored.chapters);
    assert_eq!(
        p.structure_history(&work.id, None, &initial)
            .unwrap()
            .links
            .len(),
        1
    );
    assert!(p.history_list(doc, right).is_ok());
    p.db.execute(
        "UPDATE document_node_links SET metadata_json='{}' WHERE id=?1",
        [&view.links[0].id],
    )
    .unwrap();
    assert!(p.current_work(doc).is_err());
}

#[test]
fn reopening_preserves_checked_history_without_replaying_old_edits_or_work_metadata() {
    let (temp, mut p, work) = fixture();
    let mut view = template(&mut p, &work);
    let root = create(&mut p, &mut view, 0, None, "初稿");
    let saved = view.history[0].id.clone();
    let req = request(
        &view,
        json!({"kind":"update","nodeId":root,"data":data("修改稿")}),
    );
    let changed = p.structure_edit(&req).unwrap();
    assert_eq!(node(&changed, &root).revision, 2);
    drop(p);
    let mut p = Project::open(
        &temp.path().join("bindings"),
        FolderGuard::open(&temp.path().join("试写")).unwrap(),
        None,
    )
    .unwrap();
    let count = p.db.total_changes();
    assert_eq!(p.structure_edit(&req).unwrap(), changed);
    let mut reused = request(&changed, json!({"kind":"archive","nodeId":root}));
    reused.command_id = req.command_id.clone();
    assert_eq!(
        p.structure_edit(&reused).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    assert_eq!(p.db.total_changes(), count);
    let old = p.structure_history(&work.id, None, &saved).unwrap();
    assert_eq!(node(&old, &root).data.title, "初稿");
    assert!(old.history.is_empty());
    rejected(&mut p, &old, json!({"kind":"archive","nodeId":root}));
    let other = p.create_work("其他作品", &id()).unwrap();
    assert!(p.structure_history(&other.id, None, &saved).is_err());
    // The Work catalog shares a revision counter but owns its metadata.
    p.db.execute(
        "UPDATE works SET name='改名',revision=revision+1 WHERE id=?1",
        [&work.id],
    )
    .unwrap();
    view = p.structure_read(&work.id, None).unwrap();
    assert_eq!(view.revision, changed.revision + 1);
    assert_eq!(view.history, changed.history);
    assert_eq!(p.structure_edit(&req).unwrap_err(), CONFLICT);
    apply(&mut p, &mut view, json!({"kind":"archive","nodeId":root}));
    assert_eq!(p.current_work(&work.document_id).unwrap().title, "改名");
    assert_eq!(p.structure_history(&work.id, None, &saved).unwrap(), old);
    p.db.execute(
        "UPDATE edit_operations SET inverse_data_json='{}' WHERE command_id=?1",
        [&req.command_id],
    )
    .unwrap();
    assert_eq!(p.structure_read(&work.id, None).unwrap_err(), HISTORY);
}

#[test]
fn failure_after_receipt_rolls_back_node_order_variant_and_work_snapshot() {
    let (_temp, mut p, work) = fixture();
    let mut view = template(&mut p, &work);
    let root = create(&mut p, &mut view, 0, None, "甲");
    let second = create(&mut p, &mut view, 0, None, "乙");
    create(&mut p, &mut view, 1, Some(&root), "甲-1");
    let before = p.structure_read(&work.id, None).unwrap();
    let counts = |p: &Project| -> Vec<i64> {
        [
            "revisions",
            "command_receipts",
            "edit_operations",
            "edit_sessions",
            "content_variants",
            "document_node_links",
            "story_nodes",
            "revision_subjects",
        ]
        .iter()
        .map(|table| {
            p.db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
        })
        .collect()
    };
    let baseline = counts(&p);
    p.db.execute_batch(
        "CREATE TEMP TRIGGER abort_structure AFTER INSERT ON edit_operations
         WHEN NEW.operation_type='structure.edit' BEGIN SELECT RAISE(ABORT,'injected'); END;",
    )
    .unwrap();
    let link = request(&view, link(&root, &work, 0, None));
    for req in [
        &request(
            &view,
            json!({"kind":"move","nodeId":second,"parentId":null,"index":0}),
        ),
        &request(
            &view,
            json!({"kind":"copy","nodeId":root,"parentId":null,"index":1}),
        ),
        &request(&view, json!({"kind":"archive","nodeId":root})),
        &link,
    ] {
        assert_eq!(p.structure_edit(req).unwrap_err(), "MIGRATION_SQL_FAILED");
        assert!(p.db.is_autocommit());
        assert_eq!(p.structure_read(&work.id, None).unwrap(), before);
        assert_eq!(counts(&p), baseline);
    }
    p.db.execute_batch("DROP TRIGGER temp.abort_structure")
        .unwrap();
    p.db.execute_batch(
        "CREATE TEMP TRIGGER alter_structure AFTER INSERT ON edit_operations
         WHEN NEW.operation_type='structure.edit' BEGIN
           UPDATE edit_operations SET inverse_data_json='{}' WHERE id=NEW.id;
         END;",
    )
    .unwrap();
    assert_eq!(p.structure_edit(&link).unwrap_err(), HISTORY);
    assert!(p.db.is_autocommit());
    assert_eq!(p.structure_read(&work.id, None).unwrap(), before);
    assert_eq!(counts(&p), baseline);
    p.db.execute_batch("DROP TRIGGER temp.alter_structure")
        .unwrap();
    let linked = p.structure_edit(&link).unwrap();
    assert_eq!(linked.links.len(), 1);
    assert_eq!(p.structure_edit(&link).unwrap(), linked);
}
