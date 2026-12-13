use super::*;
fn id() -> String {
    ids::new_id().unwrap()
}
struct Fixture {
    db: Connection,
    project: String,
    actor: String,
    work: String,
    script: Snapshot,
    variant: Variant,
}
fn fixture() -> Fixture {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON;PRAGMA recursive_triggers=ON;CREATE TEMP TABLE vss_migration_context(singleton INTEGER PRIMARY KEY CHECK(singleton=1),environment_id TEXT NOT NULL);INSERT INTO vss_migration_context VALUES(1,'development');").unwrap();
    db.execute_batch(include_str!(
        "../../../../crates/migration-runner/database/schema_vss_p0_baseline_retrieved_20261115.sql"
    ))
    .unwrap();
    db.execute_batch(include_str!(
        "../../../../crates/migration-runner/database/migrations/002_d10_history.sql"
    ))
    .unwrap();
    db.execute_batch(include_str!(
        "../../../../crates/migration-runner/database/migrations/003_command_receipts.sql"
    ))
    .unwrap();
    db.execute_batch(include_str!(
        "../../../../crates/migration-runner/database/migrations/004_document_work_scope.sql"
    ))
    .unwrap();
    let project = id();
    let actor = id();
    db.execute(
        "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,'合成恢复',1,1)",
        [&project],
    )
    .unwrap();
    let work = crate::save::create_work(&mut db, &project, &actor, "合成作品", &id())
        .unwrap()
        .id;
    let script = screenplay::create(&mut db, &project, &actor, &work, "合成剧本", &id()).unwrap();
    let template = id();
    let level = id();
    let node = id();
    db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?1,?2,'合成模板',1,1)",params![template,project]).unwrap();
    db.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,node_type,allow_children,created_at,updated_at) VALUES(?1,?2,0,'章','terminal',0,1,1)",params![level,template]).unwrap();
    db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,created_at,updated_at) VALUES(?1,?2,?3,?4,'合成节点',1,1)",params![node,work,template,level]).unwrap();
    let variant = variants::create(
        &mut db,
        &project,
        &actor,
        &variants::Create {
            project_id: project.clone(),
            work_id: work.clone(),
            node_id: node,
            expected_node_revision: 1,
            name: "合成正文".into(),
            mode: "blank".into(),
            source_variant_id: None,
            expected_source_revision: None,
            expected_source_block_revision: None,
            relation_type: None,
            command_id: id(),
        },
    )
    .unwrap();
    Fixture {
        db,
        project,
        actor,
        work,
        script,
        variant,
    }
}
fn script_stage(f: &Fixture, text: &str) -> Stage {
    let mut lines = f.script.lines.clone();
    lines[0].text = text.into();
    Stage {
        project_id: f.project.clone(),
        body: Body::Screenplay {
            work_id: f.work.clone(),
            document_id: f.script.document_id.clone(),
            expected_revision: f.script.revision,
            lines,
        },
        command_id: id(),
    }
}
fn resolution(f: &Fixture, draft: &Draft, mode: &str) -> Resolve {
    Resolve {
        project_id: f.project.clone(),
        checkpoint_id: draft.id.clone(),
        hash: draft.hash.clone(),
        entity_type: draft.entity_type.clone(),
        target_id: draft.target_id.clone(),
        base_revision: draft.base_revision,
        mode: mode.into(),
        command_id: id(),
    }
}
fn counts(db: &Connection) -> (i64, i64, i64) {
    db.query_row("SELECT (SELECT count(*) FROM content_blocks),(SELECT count(*) FROM revisions),(SELECT count(*) FROM command_receipts)",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap()
}
#[test]
fn script_buffers_replace_only_the_slot_and_recover_atomically_after_reopen() {
    let mut f = fixture();
    let a = script_stage(&f, "旧恢复稿");
    stage(&mut f.db, &f.project, &f.actor, &a).unwrap();
    let old = pending(&f.db, &f.project, &f.actor).unwrap().remove(0);
    let b = script_stage(&f, "新恢复稿\r\n🎬");
    stage(&mut f.db, &f.project, &f.actor, &b).unwrap();
    stage(&mut f.db, &f.project, &f.actor, &a).unwrap();
    let draft = pending(&f.db, &f.project, &f.actor).unwrap().remove(0);
    assert_eq!(draft.id, old.id);
    assert_ne!(draft.hash, old.hash);
    assert!(draft.can_restore);
    assert!(
        screenplay::get(&f.db, &f.project, &f.script.document_id)
            .unwrap()
            .lines[0]
            .text
            .is_empty()
    );
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("synthetic.sqlite3");
    f.db.backup(
        rusqlite::MAIN_DB,
        &path,
        None::<fn(rusqlite::backup::Progress)>,
    )
    .unwrap();
    let mut reopened = Connection::open(&path).unwrap();
    reopened
        .execute_batch("PRAGMA foreign_keys=ON;PRAGMA recursive_triggers=ON;")
        .unwrap();
    let request = resolution(&f, &draft, "restore");
    let restored = resolve(&mut reopened, &f.project, &f.actor, &request).unwrap();
    assert_eq!(restored.revision, Some(2));
    assert_eq!(
        screenplay::get(&reopened, &f.project, &f.script.document_id)
            .unwrap()
            .lines[0]
            .text,
        "新恢复稿\r\n🎬"
    );
    let before = counts(&reopened);
    resolve(&mut reopened, &f.project, &f.actor, &request).unwrap();
    assert_eq!(counts(&reopened), before);
    assert!(pending(&reopened, &f.project, &f.actor).unwrap().is_empty());
    assert_eq!(
        crate::screenplay_history::list(&reopened, &f.project, &f.work, &f.script.document_id)
            .unwrap()
            .len(),
        3
    );
}
#[test]
fn normal_save_retires_matching_buffer_only_when_the_whole_save_commits() {
    let mut f = fixture();
    let stage_request = script_stage(&f, "待保存稿");
    stage(&mut f.db, &f.project, &f.actor, &stage_request).unwrap();
    let lines = if let Body::Screenplay { lines, .. } = stage_request.body {
        lines
    } else {
        unreachable!()
    };
    let request = screenplay::Request {
        kind: "screenplay".into(),
        project_id: f.project.clone(),
        work_id: f.work.clone(),
        document_id: f.script.document_id.clone(),
        expected_revision: 1,
        command_id: id(),
        lines,
    };
    f.db.execute_batch("CREATE TRIGGER synthetic_fail BEFORE INSERT ON edit_operations WHEN NEW.operation_type='screenplay.save' BEGIN SELECT RAISE(ABORT,'synthetic');END;").unwrap();
    assert!(screenplay::save(&mut f.db, &f.project, &f.actor, &request).is_err());
    assert_eq!(pending(&f.db, &f.project, &f.actor).unwrap().len(), 1);
    f.db.execute_batch("DROP TRIGGER synthetic_fail").unwrap();
    screenplay::save(&mut f.db, &f.project, &f.actor, &request).unwrap();
    assert!(pending(&f.db, &f.project, &f.actor).unwrap().is_empty());
}
#[test]
fn recovery_failure_rolls_back_history_content_and_checkpoint_state() {
    let mut f = fixture();
    let request = script_stage(&f, "不能部分恢复");
    stage(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let draft = pending(&f.db, &f.project, &f.actor).unwrap().remove(0);
    let request = resolution(&f, &draft, "restore");
    let before = counts(&f.db);
    f.db.execute_batch("CREATE TRIGGER synthetic_fail BEFORE INSERT ON edit_operations WHEN NEW.operation_type='creative.recover' BEGIN SELECT RAISE(ABORT,'synthetic');END;").unwrap();
    assert!(resolve(&mut f.db, &f.project, &f.actor, &request).is_err());
    assert_eq!(counts(&f.db), before);
    assert!(pending(&f.db, &f.project, &f.actor).unwrap()[0].can_restore);
    assert_eq!(
        screenplay::get(&f.db, &f.project, &f.script.document_id)
            .unwrap()
            .revision,
        1
    );
}
#[test]
fn stale_reference_buffer_is_exportable_and_discardable_but_never_overwrites_source() {
    let mut f = fixture();
    let source = &f.variant;
    let reference = variants::create(
        &mut f.db,
        &f.project,
        &f.actor,
        &variants::Create {
            project_id: f.project.clone(),
            work_id: f.work.clone(),
            node_id: source.node_id.clone(),
            expected_node_revision: source.node_revision,
            name: "合成引用".into(),
            mode: "reference".into(),
            source_variant_id: Some(source.id.clone()),
            expected_source_revision: Some(source.revision),
            expected_source_block_revision: Some(source.block_revision),
            relation_type: Some("references".into()),
            command_id: id(),
        },
    )
    .unwrap();
    let stage_request = Stage {
        project_id: f.project.clone(),
        command_id: id(),
        body: Body::Variant {
            work_id: f.work.clone(),
            node_id: reference.node_id.clone(),
            variant_id: reference.id.clone(),
            expected_revision: reference.revision,
            expected_block_revision: reference.block_revision,
            text: "待恢复副本".into(),
            copy_on_write: true,
        },
    };
    stage(&mut f.db, &f.project, &f.actor, &stage_request).unwrap();
    variants::save(
        &mut f.db,
        &f.project,
        &f.actor,
        &variants::Edit {
            project_id: f.project.clone(),
            work_id: f.work.clone(),
            node_id: source.node_id.clone(),
            variant_id: source.id.clone(),
            expected_revision: source.revision,
            expected_block_revision: source.block_revision,
            text: "源的新稿".into(),
            copy_on_write: false,
            restore_revision_id: None,
            command_id: id(),
        },
    )
    .unwrap();
    let draft = pending(&f.db, &f.project, &f.actor).unwrap().remove(0);
    assert!(!draft.can_restore);
    assert!(draft.can_discard);
    let restore = resolution(&f, &draft, "restore");
    assert!(resolve(&mut f.db, &f.project, &f.actor, &restore).is_err());
    let discard = resolution(&f, &draft, "discard");
    resolve(&mut f.db, &f.project, &f.actor, &discard).unwrap();
    assert!(pending(&f.db, &f.project, &f.actor).unwrap().is_empty());
    assert_eq!(
        variants::get(&f.db, &f.project, &f.work, &source.id)
            .unwrap()
            .text,
        "源的新稿"
    );
}
#[test]
fn variant_recovery_uses_variant_session_and_explicit_copy_on_write() {
    let mut f = fixture();
    let source = &f.variant;
    let reference = variants::create(
        &mut f.db,
        &f.project,
        &f.actor,
        &variants::Create {
            project_id: f.project.clone(),
            work_id: f.work.clone(),
            node_id: source.node_id.clone(),
            expected_node_revision: source.node_revision,
            name: "合成引用".into(),
            mode: "reference".into(),
            source_variant_id: Some(source.id.clone()),
            expected_source_revision: Some(source.revision),
            expected_source_block_revision: Some(source.block_revision),
            relation_type: Some("references".into()),
            command_id: id(),
        },
    )
    .unwrap();
    let stage_request = Stage {
        project_id: f.project.clone(),
        command_id: id(),
        body: Body::Variant {
            work_id: f.work.clone(),
            node_id: reference.node_id.clone(),
            variant_id: reference.id.clone(),
            expected_revision: reference.revision,
            expected_block_revision: reference.block_revision,
            text: "独立恢复稿".into(),
            copy_on_write: true,
        },
    };
    stage(&mut f.db, &f.project, &f.actor, &stage_request).unwrap();
    let draft = pending(&f.db, &f.project, &f.actor).unwrap().remove(0);
    let request = resolution(&f, &draft, "restore");
    resolve(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let current = variants::get(&f.db, &f.project, &f.work, &reference.id).unwrap();
    assert!(!current.reference);
    assert_eq!(current.text, "独立恢复稿");
    assert!(
        variants::get(&f.db, &f.project, &f.work, &source.id)
            .unwrap()
            .text
            .is_empty()
    );
    assert_eq!(f.db.query_row("SELECT count(*) FROM edit_operations o JOIN edit_sessions s ON s.id=o.session_id WHERE o.operation_type='creative.recover' AND s.document_id IS NULL AND s.variant_id=o.target_id AND o.target_type='content_variant'",[],|r|r.get::<_,i64>(0)).unwrap(),1);
}
#[test]
fn corrupt_buffer_and_wrong_actor_are_rejected_without_erasing_the_record() {
    let mut f = fixture();
    let request = script_stage(&f, "需要保留的恢复稿");
    stage(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let draft = pending(&f.db, &f.project, &f.actor).unwrap().remove(0);
    assert!(pending(&f.db, &f.project, &id()).is_err());
    f.db.execute(
        "UPDATE save_checkpoints SET buffer_hash=?1 WHERE id=?2",
        params!["0".repeat(64), draft.id],
    )
    .unwrap();
    assert_eq!(pending(&f.db, &f.project, &f.actor).unwrap_err(), INVALID);
    assert_eq!(
        f.db.query_row(
            "SELECT count(*) FROM save_checkpoints WHERE status='available'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
}
#[test]
fn script_history_restore_appends_and_never_replays_over_newer_content() {
    let mut f = fixture();
    let initial =
        crate::screenplay_history::list(&f.db, &f.project, &f.work, &f.script.document_id)
            .unwrap()
            .remove(0);
    let mut lines = f.script.lines.clone();
    lines[0].text = "已保存后来稿".into();
    screenplay::save(
        &mut f.db,
        &f.project,
        &f.actor,
        &screenplay::Request {
            kind: "screenplay".into(),
            project_id: f.project.clone(),
            work_id: f.work.clone(),
            document_id: f.script.document_id.clone(),
            expected_revision: 1,
            command_id: id(),
            lines,
        },
    )
    .unwrap();
    let request = crate::screenplay_history::Restore {
        project_id: f.project.clone(),
        work_id: f.work.clone(),
        document_id: f.script.document_id.clone(),
        expected_revision: 2,
        version_id: initial.id,
        command_id: id(),
    };
    let restored =
        crate::screenplay_history::restore(&mut f.db, &f.project, &f.actor, &request).unwrap();
    assert_eq!(restored.revision, 3);
    assert!(restored.lines[0].text.is_empty());
    assert_eq!(
        crate::screenplay_history::list(&f.db, &f.project, &f.work, &f.script.document_id)
            .unwrap()
            .len(),
        4
    );
    crate::screenplay_history::restore(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let mut lines = restored.lines.clone();
    lines[0].text = "新续写".into();
    screenplay::save(
        &mut f.db,
        &f.project,
        &f.actor,
        &screenplay::Request {
            kind: "screenplay".into(),
            project_id: f.project.clone(),
            work_id: f.work.clone(),
            document_id: f.script.document_id.clone(),
            expected_revision: 3,
            command_id: id(),
            lines,
        },
    )
    .unwrap();
    assert!(crate::screenplay_history::restore(&mut f.db, &f.project, &f.actor, &request).is_err());
    assert_eq!(
        screenplay::get(&f.db, &f.project, &f.script.document_id)
            .unwrap()
            .lines[0]
            .text,
        "新续写"
    );
}

#[test]
fn stage_receipt_does_not_claim_a_removed_checkpoint_is_still_staged() {
    let mut f = fixture();
    let request = script_stage(&f, "恢复记录");
    stage(&mut f.db, &f.project, &f.actor, &request).unwrap();
    f.db.execute("DELETE FROM save_checkpoints", []).unwrap();
    assert!(stage(&mut f.db, &f.project, &f.actor, &request).is_err());
    assert_eq!(
        screenplay::get(&f.db, &f.project, &f.script.document_id)
            .unwrap()
            .revision,
        1
    );
}
