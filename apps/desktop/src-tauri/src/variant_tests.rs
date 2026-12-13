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
fn variants_are_node_scoped_and_copy_keeps_the_original_and_lineage() {
    let mut f = fixture();
    let request = blank(&f);
    let initial = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    assert_eq!(
        create(&mut f.db, &f.project, &f.actor, &request)
            .unwrap()
            .id,
        initial.id
    );
    let original = save(
        &mut f.db,
        &f.project,
        &f.actor,
        &edit(&initial, "原稿\r\n🌊\t尾"),
    )
    .unwrap();
    let request = derived(&f, &original, "copy");
    let copy = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    assert_ne!(copy.block_id, original.block_id);
    assert_eq!(copy.text, original.text);
    save(&mut f.db, &f.project, &f.actor, &edit(&copy, "只改派生稿")).unwrap();
    assert_eq!(
        get(&f.db, &f.project, &f.work, &original.id).unwrap().text,
        "原稿\r\n🌊\t尾"
    );
    let catalog = list(&f.db, &f.project, &f.work).unwrap();
    assert_eq!(catalog.nodes[0].variants.len(), 2);
    assert_eq!(catalog.relations[0].relation_type, "derived_from");
    assert!(
        !f.db
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
    assert_eq!(f.db.query_row("SELECT count(*) FROM edit_sessions WHERE variant_id IS NOT NULL AND document_id IS NULL AND status='closed'",[],|r|r.get::<_,i64>(0)).unwrap(),4);
}
#[test]
fn references_require_explicit_copy_on_write_and_guard_source_revision() {
    let mut f = fixture();
    let request = blank(&f);
    let source = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let source = save(&mut f.db, &f.project, &f.actor, &edit(&source, "源正文")).unwrap();
    let request = derived(&f, &source, "reference");
    let reference = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    assert!(reference.reference);
    assert_eq!(source.block_id, reference.block_id);
    let stale = derived(&f, &reference, "copy");
    let source = save(&mut f.db, &f.project, &f.actor, &edit(&source, "源新稿")).unwrap();
    assert_eq!(
        create(&mut f.db, &f.project, &f.actor, &stale).unwrap_err(),
        CONFLICT
    );
    assert_eq!(
        save(
            &mut f.db,
            &f.project,
            &f.actor,
            &edit(&reference, "禁止覆盖引用")
        )
        .unwrap_err(),
        CONFLICT
    );
    let reference = get(&f.db, &f.project, &f.work, &reference.id).unwrap();
    let mut request = edit(&reference, "我的副本");
    assert_eq!(
        save(&mut f.db, &f.project, &f.actor, &request).unwrap_err(),
        "READ_ONLY"
    );
    request.copy_on_write = true;
    let copy = save(&mut f.db, &f.project, &f.actor, &request).unwrap();
    assert!(!copy.reference);
    assert_ne!(copy.block_id, source.block_id);
    assert_eq!(
        get(&f.db, &f.project, &f.work, &source.id).unwrap().text,
        "源新稿"
    );
    assert_eq!(f.db.query_row("SELECT count(*) FROM content_block_relations WHERE source_block_id=?1 AND target_block_id=?2 AND relation_type='copy_on_write_from'",params![source.block_id,copy.block_id],|r|r.get::<_,i64>(0)).unwrap(),1);
}
#[test]
fn primary_switch_is_atomic_and_conflicts_do_not_clear_the_old_primary() {
    let mut f = fixture();
    let request = blank(&f);
    let a = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let request = blank(&f);
    let b = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let a = get(&f.db, &f.project, &f.work, &a.id).unwrap();
    let request = Primary {
        project_id: f.project.clone(),
        work_id: f.work.clone(),
        node_id: f.node.clone(),
        variant_id: a.id.clone(),
        expected_revision: a.revision,
        expected_node_revision: a.node_revision,
        previous_primary_id: None,
        expected_previous_revision: None,
        command_id: id(),
    };
    let a = primary(&mut f.db, &f.project, &f.actor, &request).unwrap();
    assert!(a.is_primary);
    let b = get(&f.db, &f.project, &f.work, &b.id).unwrap();
    let mut request = Primary {
        variant_id: b.id.clone(),
        expected_revision: b.revision,
        expected_node_revision: b.node_revision,
        previous_primary_id: Some(a.id.clone()),
        expected_previous_revision: Some(a.revision - 1),
        command_id: id(),
        ..request
    };
    assert_eq!(
        primary(&mut f.db, &f.project, &f.actor, &request).unwrap_err(),
        CONFLICT
    );
    assert!(get(&f.db, &f.project, &f.work, &a.id).unwrap().is_primary);
    request.expected_previous_revision = Some(a.revision);
    let b = primary(&mut f.db, &f.project, &f.actor, &request).unwrap();
    assert!(b.is_primary);
    assert!(!get(&f.db, &f.project, &f.work, &a.id).unwrap().is_primary);
    assert_eq!(
        f.db.query_row(
            "SELECT count(*) FROM content_variants WHERE node_id=?1 AND is_primary=1",
            [&f.node],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
}
#[test]
fn restore_appends_history_and_late_receipts_never_replace_newer_body() {
    let mut f = fixture();
    let request = blank(&f);
    let initial = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let request = edit(&initial, "旧稿");
    let a = save(&mut f.db, &f.project, &f.actor, &request).unwrap();
    assert_eq!(
        save(&mut f.db, &f.project, &f.actor, &request)
            .unwrap()
            .revision,
        a.revision
    );
    let mut reused = request.clone();
    reused.text = "同键不同请求".into();
    assert_eq!(
        save(&mut f.db, &f.project, &f.actor, &reused).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    let b = save(&mut f.db, &f.project, &f.actor, &edit(&a, "新稿")).unwrap();
    assert_eq!(
        save(&mut f.db, &f.project, &f.actor, &request).unwrap_err(),
        CONFLICT
    );
    let versions = history(&f.db, &f.project, &f.work, &b.id).unwrap();
    let old = versions.iter().find(|v| v.snapshot.text == "旧稿").unwrap();
    let mut restore = edit(&b, &old.snapshot.text);
    restore.restore_revision_id = Some(old.id.clone());
    let restored = save(&mut f.db, &f.project, &f.actor, &restore).unwrap();
    assert_eq!(restored.text, "旧稿");
    let versions = history(&f.db, &f.project, &f.work, &restored.id).unwrap();
    assert_eq!(versions.len(), 5);
    assert_eq!(versions[0].kind, "post_restore");
    assert_eq!(versions[1].kind, "pre_restore");
    assert_eq!(versions[1].snapshot.text, "新稿");
}
#[test]
fn failure_after_primary_change_and_copy_on_write_rolls_back_every_table() {
    let mut f = fixture();
    let request = blank(&f);
    let a = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let request = derived(&f, &a, "reference");
    let b = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let a = get(&f.db, &f.project, &f.work, &a.id).unwrap();
    let primary_request = Primary {
        project_id: f.project.clone(),
        work_id: f.work.clone(),
        node_id: f.node.clone(),
        variant_id: a.id.clone(),
        expected_revision: a.revision,
        expected_node_revision: a.node_revision,
        previous_primary_id: None,
        expected_previous_revision: None,
        command_id: id(),
    };
    let a = primary(&mut f.db, &f.project, &f.actor, &primary_request).unwrap();
    f.db.execute_batch("CREATE TRIGGER synthetic_failure BEFORE INSERT ON edit_operations WHEN NEW.operation_type LIKE 'variant.%' BEGIN SELECT RAISE(ABORT,'synthetic'); END;").unwrap();
    let before: i64 =
        f.db.query_row("SELECT count(*) FROM content_blocks", [], |r| r.get(0))
            .unwrap();
    let mut request = edit(&b, "不能部分提交");
    request.copy_on_write = true;
    assert!(save(&mut f.db, &f.project, &f.actor, &request).is_err());
    assert!(
        check(&mut f.db, &f.project, &f.actor, &request)
            .unwrap()
            .is_none()
    );
    let b = get(&f.db, &f.project, &f.work, &b.id).unwrap();
    let primary_request = Primary {
        variant_id: b.id.clone(),
        expected_revision: b.revision,
        expected_node_revision: b.node_revision,
        previous_primary_id: Some(a.id.clone()),
        expected_previous_revision: Some(a.revision),
        command_id: id(),
        ..primary_request
    };
    assert!(primary(&mut f.db, &f.project, &f.actor, &primary_request).is_err());
    assert!(get(&f.db, &f.project, &f.work, &a.id).unwrap().is_primary);
    assert!(!get(&f.db, &f.project, &f.work, &b.id).unwrap().is_primary);

    assert_eq!(
        f.db.query_row("SELECT count(*) FROM content_blocks", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        before
    );
    assert!(get(&f.db, &f.project, &f.work, &b.id).unwrap().reference);
    assert_eq!(
        f.db.query_row(
            "SELECT count(*) FROM command_receipts WHERE command_id=?1",
            [&request.command_id],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}
#[test]
fn unsupported_blocks_wrong_scope_and_lineage_cycles_are_rejected() {
    let mut f = fixture();
    let request = blank(&f);
    let a = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let request = derived(&f, &a, "copy");
    let b = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    assert!(get(&f.db, &id(), &f.work, &a.id).is_err());
    assert!(get(&f.db, &f.project, &id(), &a.id).is_err());
    assert!(f.db.execute("INSERT INTO variant_relations(id,source_variant_id,target_variant_id,relation_type,created_at) VALUES(?1,?2,?3,'translated_from',1)",params![id(),b.id,a.id]).is_err());
    f.db.execute("INSERT INTO variant_relations(id,source_variant_id,target_variant_id,relation_type,created_at) VALUES(?1,?2,?3,'references',1)",params![id(),b.id,a.id]).unwrap();
    f.db.execute(
        "UPDATE content_blocks SET content_json='{\"text\":null}' WHERE id=?1",
        [&a.block_id],
    )
    .unwrap();
    assert!(get(&f.db, &f.project, &f.work, &a.id).is_err());
    assert!(save(&mut f.db, &f.project, &f.actor, &edit(&a, "不可覆盖损坏块")).is_err());
}

#[test]
fn corrupt_history_and_persisted_reopen_preserve_current_body() {
    let mut f = fixture();
    let request = blank(&f);
    let a = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let a = save(&mut f.db, &f.project, &f.actor, &edit(&a, "重开\r\n🎬原稿")).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("synthetic.sqlite3");
    f.db.backup(
        rusqlite::MAIN_DB,
        &path,
        None::<fn(rusqlite::backup::Progress)>,
    )
    .unwrap();
    let reopened =
        Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(
        get(&reopened, &f.project, &f.work, &a.id).unwrap().text,
        a.text
    );
    assert_eq!(
        list(&reopened, &f.project, &f.work).unwrap().nodes[0].variants[0].id,
        a.id
    );
    let corrupt = id();
    f.db.execute("INSERT INTO revisions(id,environment_id,project_id,subject_type,subject_id,revision_number,parent_revision_id,transaction_id,revision_kind,snapshot_scope,snapshot_json,snapshot_hash,created_at) SELECT ?1,'development',?2,'content_variant',?3,revision_number+1,id,?4,'manual','aggregate','{}',?5,1 FROM revisions WHERE subject_type='content_variant' AND subject_id=?3 ORDER BY revision_number DESC LIMIT 1",params![corrupt,f.project,a.id,id(),"0".repeat(64)]).unwrap();
    assert!(history(&f.db, &f.project, &f.work, &a.id).is_err());
    let mut restore = edit(&a, "不得恢复损坏历史");
    restore.restore_revision_id = Some(corrupt);
    assert_eq!(
        save(&mut f.db, &f.project, &f.actor, &restore).unwrap_err(),
        "HISTORY_INVALID"
    );
    assert_eq!(get(&f.db, &f.project, &f.work, &a.id).unwrap().text, a.text);
}

#[test]
fn receipt_cannot_acknowledge_an_operation_retargeted_to_a_sibling_variant() {
    let mut f = fixture();
    let request = blank(&f);
    let a = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let request = blank(&f);
    let b = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let request = edit(&a, "合成稿");
    save(&mut f.db, &f.project, &f.actor, &request).unwrap();
    f.db.execute(
        "UPDATE edit_operations SET target_id=?1 WHERE command_id=?2",
        params![b.id, request.command_id],
    )
    .unwrap();
    assert!(check(&mut f.db, &f.project, &f.actor, &request).is_err());
    assert!(save(&mut f.db, &f.project, &f.actor, &request).is_err());
    assert_eq!(
        get(&f.db, &f.project, &f.work, &a.id).unwrap().text,
        "合成稿"
    );
}

fn primary_change(f: &mut Fixture) -> (Variant, Primary) {
    let request = blank(f);
    let a = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let request = blank(f);
    let b = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let a = get(&f.db, &f.project, &f.work, &a.id).unwrap();
    let first = Primary {
        project_id: f.project.clone(),
        work_id: f.work.clone(),
        node_id: f.node.clone(),
        variant_id: a.id.clone(),
        expected_revision: a.revision,
        expected_node_revision: a.node_revision,
        previous_primary_id: None,
        expected_previous_revision: None,
        command_id: id(),
    };
    let a = primary(&mut f.db, &f.project, &f.actor, &first).unwrap();
    let b = get(&f.db, &f.project, &f.work, &b.id).unwrap();
    let request = Primary {
        variant_id: b.id,
        expected_revision: b.revision,
        expected_node_revision: b.node_revision,
        previous_primary_id: Some(a.id.clone()),
        expected_previous_revision: Some(a.revision),
        command_id: id(),
        ..first
    };
    (a, request)
}

#[test]
fn both_primary_roles_have_evidence_and_retry_checks_the_same_secondary_operation() {
    let mut f = fixture();
    let (old, switch) = primary_change(&mut f);
    let apply = |f: &mut Fixture| primary(&mut f.db, &f.project, &f.actor, &switch);
    let promoted = apply(&mut f).unwrap();
    let versions = history(&f.db, &f.project, &f.work, &old.id).unwrap();
    let demoted = &versions[0];
    assert!(!demoted.snapshot.is_primary);
    assert!(versions[1].snapshot.is_primary);
    assert_eq!(demoted.snapshot.revision, old.revision + 1);
    assert_eq!(promoted.id, apply(&mut f).unwrap().id);
    assert_eq!(
        versions.len(),
        history(&f.db, &f.project, &f.work, &old.id).unwrap().len()
    );
    let group: String =
        f.db.query_row(
            "SELECT operation_group_id FROM command_receipts WHERE command_id=?1",
            [&switch.command_id],
            |r| r.get(0),
        )
        .unwrap();
    let count: i64 =
        f.db.query_row(
            "SELECT COUNT(*) FROM edit_operations WHERE operation_group_id=?1",
            [&group],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 2);
    f.db.execute(
        "UPDATE edit_operations SET target_id=?1 WHERE operation_group_id=?2 AND sequence_no=2",
        params![id(), group],
    )
    .unwrap();
    assert_eq!(
        history_version(&f.db, &f.project, &f.work, &old.id, &demoted.id).unwrap_err(),
        "HISTORY_INVALID"
    );
    assert_eq!(apply(&mut f).unwrap_err(), "HISTORY_INVALID");
    assert!(
        get(&f.db, &f.project, &f.work, &promoted.id)
            .unwrap()
            .is_primary
    );
}

#[test]
fn earlier_single_operation_primary_switch_needs_exact_inverse_and_both_snapshots() {
    let mut f = fixture();
    let (old, switch) = primary_change(&mut f);
    let promoted = primary(&mut f.db, &f.project, &f.actor, &switch).unwrap();
    // Restore only the former fixture's shape in a disposable database. No
    // application upgrade, backfill or mutation of a user's sealed receipts.
    f.db.execute_batch("DROP TRIGGER trg_command_receipt_immutable_update;")
        .unwrap();
    f.db.execute(
        "DELETE FROM edit_operations WHERE operation_type='variant.demote'",
        [],
    )
    .unwrap();
    f.db.execute("UPDATE command_receipts SET result_json=json_remove(result_json,'$.demotion') WHERE command_id=?1",[&switch.command_id]).unwrap();
    let versions = history(&f.db, &f.project, &f.work, &old.id).unwrap();
    assert_eq!(versions.len(), 3);
    assert!(!versions[0].snapshot.is_primary);
    assert_eq!(
        primary(&mut f.db, &f.project, &f.actor, &switch)
            .unwrap()
            .id,
        promoted.id
    );
    f.db.execute("UPDATE edit_operations SET inverse_data_json=json_set(inverse_data_json,'$.primary.text','other') WHERE command_id=?1",[&switch.command_id]).unwrap();
    assert_eq!(
        history(&f.db, &f.project, &f.work, &old.id).unwrap_err(),
        "HISTORY_INVALID"
    );
    assert_eq!(
        primary(&mut f.db, &f.project, &f.actor, &switch).unwrap_err(),
        "HISTORY_INVALID"
    );
}

#[test]
fn failed_secondary_operation_rolls_back_both_snapshots_roles_and_receipt() {
    let mut f = fixture();
    let (old, switch) = primary_change(&mut f);
    let previous = history(&f.db, &f.project, &f.work, &old.id).unwrap();
    f.db.execute_batch(
        "CREATE TRIGGER reject_secondary BEFORE INSERT ON edit_operations
        WHEN NEW.operation_type='variant.demote' BEGIN SELECT RAISE(ABORT,'synthetic'); END;",
    )
    .unwrap();
    assert!(primary(&mut f.db, &f.project, &f.actor, &switch).is_err());
    assert!(get(&f.db, &f.project, &f.work, &old.id).unwrap().is_primary);
    assert!(
        !get(&f.db, &f.project, &f.work, &switch.variant_id)
            .unwrap()
            .is_primary
    );
    assert_eq!(
        history(&f.db, &f.project, &f.work, &old.id).unwrap().len(),
        previous.len()
    );
    assert_eq!(
        f.db.query_row(
            "SELECT count(*) FROM command_receipts WHERE command_id=?1",
            [&switch.command_id],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    f.db.execute_batch("DROP TRIGGER reject_secondary;")
        .unwrap();
    primary(&mut f.db, &f.project, &f.actor, &switch).unwrap();
}

#[test]
fn shared_reparenting_cannot_rebind_a_primary_switch_or_its_receipt() {
    let mut f = fixture();
    let (old, switch) = primary_change(&mut f);
    primary(&mut f.db, &f.project, &f.actor, &switch).unwrap();
    let history_id = history(&f.db, &f.project, &f.work, &old.id).unwrap()[0]
        .id
        .clone();
    let other_node = id();
    // Simulate both rows being reassigned together within this same work.
    // Their shared node and project still match each other, but not the version.
    f.db.execute(
        "INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at)
         SELECT ?1,work_id,template_id,level_id,'另一节点',sort_order+1,2,2 FROM story_nodes WHERE id=?2",
        params![other_node, f.node],
    )
    .unwrap();
    assert_eq!(
        f.db.execute(
            "UPDATE content_variants SET node_id=?1 WHERE node_id=?2",
            params![other_node, f.node],
        )
        .unwrap(),
        2
    );
    assert_eq!(
        history_version(&f.db, &f.project, &f.work, &old.id, &history_id).unwrap_err(),
        "HISTORY_INVALID"
    );
    assert_eq!(
        primary(&mut f.db, &f.project, &f.actor, &switch).unwrap_err(),
        "HISTORY_INVALID"
    );
}
