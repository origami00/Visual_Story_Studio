use super::*;
pub(crate) fn id() -> String {
    ids::new_id().unwrap()
}
pub(crate) struct Fixture {
    pub(crate) db: Connection,
    pub(crate) project: String,
    pub(crate) actor: String,
    pub(crate) work: String,
    pub(crate) node: String,
}
pub(crate) fn fixture() -> Fixture {
    let (mut db, project) = crate::studio_tests::migrated_memory();
    let actor = id();
    let template = id();
    let level = id();
    let node = id();
    let work = crate::save::create_work(&mut db, &project, &actor, "合成小说", &id())
        .unwrap()
        .id;
    db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?1,?2,'合成模板',1,1)",params![template,project]).unwrap();
    db.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,node_type,allow_children,created_at,updated_at) VALUES(?1,?2,0,'章','terminal',0,1,1)",params![level,template]).unwrap();
    db.execute(
        "UPDATE works SET structure_template_id=?1 WHERE id=?2",
        params![template, work],
    )
    .unwrap();
    db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,created_at,updated_at) VALUES(?1,?2,?3,?4,'合成节点',1,1)",params![node,work,template,level]).unwrap();
    Fixture {
        db,
        project,
        actor,
        work,
        node,
    }
}
pub(crate) fn blank(f: &Fixture) -> Create {
    Create {
        project_id: f.project.clone(),
        work_id: f.work.clone(),
        node_id: f.node.clone(),
        expected_node_revision: node(&f.db, &f.project, &f.work, &f.node).unwrap(),
        name: "合成变体".into(),
        mode: "blank".into(),
        source_variant_id: None,
        expected_source_revision: None,
        expected_source_block_revision: None,
        relation_type: None,
        command_id: id(),
    }
}
pub(crate) fn edit(v: &Variant, text: &str) -> Edit {
    Edit {
        project_id: v.project_id.clone(),
        work_id: v.work_id.clone(),
        node_id: v.node_id.clone(),
        variant_id: v.id.clone(),
        expected_revision: v.revision,
        expected_block_revision: v.block_revision,
        text: text.into(),
        copy_on_write: false,
        restore_revision_id: None,
        command_id: id(),
    }
}
pub(crate) fn derived(f: &Fixture, source: &Variant, mode: &str) -> Create {
    let mut request = blank(f);
    request.mode = mode.into();
    request.source_variant_id = Some(source.id.clone());
    request.expected_source_revision = Some(source.revision);
    request.expected_source_block_revision = Some(source.block_revision);
    request.relation_type = Some(
        if mode == "reference" {
            "references"
        } else {
            "derived_from"
        }
        .into(),
    );
    request
}
