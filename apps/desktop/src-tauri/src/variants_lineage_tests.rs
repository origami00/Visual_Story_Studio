use super::*;
fn id() -> String {
    ids::new_id().unwrap()
}
struct Fixture {
    db: Connection,
    project: String,
    actor: String,
    work: String,
    node: String,
}
fn fixture() -> Fixture {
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
fn blank(f: &Fixture) -> Create {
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
fn edit(v: &Variant, text: &str) -> Edit {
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
fn derived(f: &Fixture, source: &Variant, mode: &str) -> Create {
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
#[test]
fn multilevel_saved_lineage_is_read_only_and_survives_reopen() {
    let mut f = fixture();
    let request = blank(&f);
    let a = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let a = save(&mut f.db, &f.project, &f.actor, &edit(&a, "原作\r\n🌊初稿")).unwrap();
    let mut parent = a.clone();
    let mut descendants = Vec::new();
    for (index, relation) in ["derived_from", "copied_from", "translated_from"]
        .iter()
        .enumerate()
    {
        let mut request = derived(&f, &parent, "copy");
        request.relation_type = Some((*relation).into());
        request.name = format!("第{}级", index + 1);
        if index == 2 {
            let other_node = id();
            f.db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at) SELECT ?1,work_id,template_id,level_id,'跨节点终稿',sort_order+1,1,1 FROM story_nodes WHERE id=?2",params![other_node,f.node]).unwrap();
            request.node_id = other_node;
            request.expected_node_revision =
                node(&f.db, &f.project, &f.work, &request.node_id).unwrap();
        }
        let child = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
        parent = save(
            &mut f.db,
            &f.project,
            &f.actor,
            &edit(&child, &format!("第{}级正文\n🎬", index + 1)),
        )
        .unwrap();
        descendants.push(parent.clone());
    }
    let a = save(
        &mut f.db,
        &f.project,
        &f.actor,
        &edit(&a, "来源后来保存\r\n🎬🌊"),
    )
    .unwrap();
    let historical_bytes = || {
        f.db.prepare("SELECT snapshot_json,snapshot_hash FROM revisions ORDER BY id")
            .unwrap()
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    };
    let before = historical_bytes();
    let changes = f.db.total_changes();
    let catalog = list(&f.db, &f.project, &f.work).unwrap();
    let all: Vec<_> = catalog.nodes.iter().flat_map(|n| &n.variants).collect();
    assert_eq!(all.iter().find(|v| v.id == a.id).unwrap().text, a.text);
    for child in &descendants {
        assert_eq!(
            all.iter().find(|v| v.id == child.id).unwrap().text,
            child.text
        );
    }
    assert_eq!(catalog.relations.len(), 3);
    assert!(catalog.relations.iter().any(|r| r.source_variant_id == a.id
        && r.target_variant_id == descendants[0].id
        && r.relation_type == "derived_from"));
    assert!(
        catalog
            .relations
            .iter()
            .any(|r| r.source_variant_id == descendants[1].id
                && r.target_variant_id == parent.id
                && r.relation_type == "translated_from")
    );
    assert_eq!(f.db.total_changes(), changes);
    assert_eq!(historical_bytes(), before);
    assert!(list(&f.db, &id(), &f.work).is_err());
    assert!(list(&f.db, &f.project, &id()).is_err());
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("synthetic-lineage.sqlite3");
    f.db.backup(
        rusqlite::MAIN_DB,
        &path,
        None::<fn(rusqlite::backup::Progress)>,
    )
    .unwrap();
    let reopened =
        Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let after = list(&reopened, &f.project, &f.work).unwrap();
    assert_eq!(
        serde_json::to_value(after).unwrap(),
        serde_json::to_value(catalog).unwrap()
    );
}
