use super::test_support::*;
use super::*;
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
