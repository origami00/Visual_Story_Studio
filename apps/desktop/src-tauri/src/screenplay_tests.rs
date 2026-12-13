use super::*;
fn id() -> String {
    ids::new_id().unwrap()
}
fn fixture() -> (Connection, String, String, Work) {
    let (mut db, project) = crate::studio_tests::migrated_memory();
    let actor = id();
    let work = crate::save::create_work(&mut db, &project, &actor, "合成小说", &id()).unwrap();
    (db, project, actor, work)
}
fn request(snapshot: &Snapshot) -> Request {
    Request {
        kind: snapshot.kind.clone(),
        project_id: snapshot.project_id.clone(),
        work_id: snapshot.work_id.clone(),
        document_id: snapshot.document_id.clone(),
        expected_revision: snapshot.revision,
        command_id: id(),
        lines: snapshot.lines.clone(),
    }
}
#[test]
fn multiple_documents_dispatch_and_round_trip_without_overwriting_novel() {
    let (mut db, project, actor, work) = fixture();
    crate::save::save(
        &mut db,
        &project,
        &actor,
        crate::save::Edit {
            document: &work.document_id,
            chapter: None,
            expected: 1,
            text: "小说\r\n🌊原稿",
            command: &id(),
        },
    )
    .unwrap();
    let a = create(&mut db, &project, &actor, &work.id, "剧本甲", &id()).unwrap();
    let b = create(&mut db, &project, &actor, &work.id, "剧本乙", &id()).unwrap();
    assert_ne!(a.document_id, b.document_id);
    assert_eq!(crate::manuscripts::list(&db, &project).unwrap().0.len(), 1);
    let mut req = request(&a);
    req.lines[0].text = "动作\r\n🎬保留\n".into();
    req.lines.push(Line {
        key: "new-dialogue".into(),
        kind: "dialogue".into(),
        text: "对白".into(),
        speech: Some(Speech {
            character_id: None,
            character_name_snapshot: Some("合成人物".into()),
            delivery: Some("轻声".into()),
            parenthetical: None,
            dialogue_type: Some("normal".into()),
        }),
        scene: None,
        source_keys: None,
        read_only: None,
    });
    let receipt = save(&mut db, &project, &actor, &req).unwrap();
    assert_eq!(receipt.revision, 2);
    assert_eq!(get(&db, &project, &a.document_id).unwrap().lines, req.lines);
    assert_eq!(get(&db, &project, &b.document_id).unwrap().revision, 1);
    assert_eq!(
        crate::manuscripts::get(&db, &project, &work.document_id)
            .unwrap()
            .chapters[0]
            .text,
        "小说\r\n🌊原稿"
    );
    assert_eq!(save(&mut db, &project, &actor, &req).unwrap().revision, 2);
    let count: i64 = db
        .query_row(
            "SELECT count(*) FROM edit_operations WHERE operation_type='screenplay.save'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
    assert!(check(&mut db, &project, &actor, &req).unwrap().is_some());
    let mut reused = req.clone();
    reused.lines[0].text = "不允许复用".into();
    assert_eq!(
        save(&mut db, &project, &actor, &reused).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    let mut newer = request(&get(&db, &project, &a.document_id).unwrap());
    newer.lines[0].text = "新稿".into();
    save(&mut db, &project, &actor, &newer).unwrap();
    assert_eq!(
        check(&mut db, &project, &actor, &req).unwrap_err(),
        "REVISION_CONFLICT"
    );
    assert_eq!(save(&mut db, &project, &actor, &req).unwrap().revision, 2);
    assert_eq!(
        get(&db, &project, &a.document_id).unwrap().lines[0].text,
        "新稿"
    );
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}
#[test]
fn corruption_unknown_sibling_and_wrong_scope_fail_closed() {
    let (mut db, project, actor, work) = fixture();
    let a = create(&mut db, &project, &actor, &work.id, "剧本", &id()).unwrap();
    let mut req = request(&a);
    req.work_id = id();
    assert_eq!(
        save(&mut db, &project, &actor, &req).unwrap_err(),
        "COMMAND_PERMISSION_DENIED"
    );
    let mut req = request(&a);
    req.lines[0].source_keys = Some(vec!["outside".into()]);
    assert_eq!(
        save(&mut db, &project, &actor, &req).unwrap_err(),
        "INVALID_SOURCE"
    );
    db.execute("UPDATE content_blocks SET content_json='{\"key\":\"broken\",\"kind\":\"action\",\"text\":null}' WHERE owner_document_id=?1",[&a.document_id]).unwrap();
    assert!(get(&db, &project, &a.document_id).is_err());
    assert!(save(&mut db, &project, &actor, &request(&a)).is_err());
    db.execute(
        "UPDATE documents SET editor_type='future-editor' WHERE id=?1",
        [&a.document_id],
    )
    .unwrap();
    assert_eq!(
        crate::manuscripts::list(&db, &project).unwrap_err(),
        documents::UNSUPPORTED
    );
    assert_eq!(
        crate::manuscripts::get(&db, &project, &work.document_id)
            .unwrap()
            .revision,
        1
    );
}
#[test]
fn operation_failure_rolls_back_all_content_history_and_receipt() {
    let (mut db, project, actor, work) = fixture();
    let a = create(&mut db, &project, &actor, &work.id, "剧本", &id()).unwrap();
    let mut req = request(&a);
    req.lines[0].text = "不得部分提交".into();
    let before: i64 = db
        .query_row("SELECT count(*) FROM content_blocks", [], |r| r.get(0))
        .unwrap();
    db.execute_batch("CREATE TRIGGER synthetic_failure BEFORE INSERT ON edit_operations WHEN NEW.operation_type='screenplay.save' BEGIN SELECT RAISE(ABORT,'synthetic'); END;").unwrap();
    assert!(save(&mut db, &project, &actor, &req).is_err());
    assert_eq!(get(&db, &project, &a.document_id).unwrap().revision, 1);
    assert!(
        get(&db, &project, &a.document_id).unwrap().lines[0]
            .text
            .is_empty()
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM content_blocks", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        before
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM command_receipts WHERE command_id=?1",
            [&req.command_id],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    assert!(check(&mut db, &project, &actor, &req).unwrap().is_none());
    db.execute_batch("DROP TRIGGER synthetic_failure").unwrap();
    save(&mut db, &project, &actor, &req).unwrap();
    let (revisions,operations,receipts):(i64,i64,i64)=db.query_row("SELECT (SELECT count(*) FROM revisions WHERE subject_id=?1),(SELECT count(*) FROM edit_operations WHERE operation_type='screenplay.save'),(SELECT count(*) FROM command_receipts WHERE command_type='screenplay.save')",[&a.document_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
    assert_eq!((revisions, operations, receipts), (2, 1, 1));
    assert_eq!(
        db.query_row("SELECT count(*) FROM content_block_relations", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[test]
fn persisted_script_reopens_and_keeps_native_ids_and_original_bytes() {
    let (mut db, project, actor, work) = fixture();
    let initial = create(&mut db, &project, &actor, &work.id, "合成重开", &id()).unwrap();
    let mut req = request(&initial);
    req.lines[0].text = "　原样\r\n🎬\t\n尾　".into();
    save(&mut db, &project, &actor, &req).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("synthetic.sqlite3");
    db.backup(
        rusqlite::MAIN_DB,
        &path,
        None::<fn(rusqlite::backup::Progress)>,
    )
    .unwrap();
    drop(db);
    let before = std::fs::read(&path).unwrap();
    let reopened =
        Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(
        get(&reopened, &project, &initial.document_id)
            .unwrap()
            .lines,
        req.lines
    );
    let old:String=reopened.query_row("SELECT content_json FROM content_blocks WHERE owner_document_id=?1 ORDER BY rowid LIMIT 1",[&initial.document_id],|r|r.get(0)).unwrap();
    assert_eq!(
        serde_json::from_str::<Line>(&old).unwrap(),
        initial.lines[0]
    );
    drop(reopened);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let mut reopened = Connection::open(&path).unwrap();
    reopened
        .execute_batch("PRAGMA foreign_keys=ON;PRAGMA recursive_triggers=ON;")
        .unwrap();
    let mut next = request(&get(&reopened, &project, &initial.document_id).unwrap());
    next.lines[0].text.push_str("续写");
    assert_eq!(
        save(&mut reopened, &project, &actor, &next)
            .unwrap()
            .revision,
        3
    );
}

#[test]
fn aggregate_history_keeps_native_placements_and_rejects_retargeted_receipt() {
    let (mut db, project, actor, work) = fixture();
    let a = create(&mut db, &project, &actor, &work.id, "合成历史", &id()).unwrap();
    let b = create(&mut db, &project, &actor, &work.id, "合成兄弟", &id()).unwrap();
    let mut request = request(&a);
    request.lines[0].text = "需保留的正文".into();
    save(&mut db, &project, &actor, &request).unwrap();
    let raw:String=db.query_row("SELECT snapshot_json FROM revisions WHERE subject_id=?1 ORDER BY revision_number DESC LIMIT 1",[&a.document_id],|r|r.get(0)).unwrap();
    let snapshot: Value = serde_json::from_str(&raw).unwrap();
    let item = &snapshot["items"][0];
    assert_eq!(item["documentId"], a.document_id);
    assert!(ids::valid_id(item["id"].as_str().unwrap()));
    assert!(ids::valid_id(
        item["standaloneContentBlockId"].as_str().unwrap()
    ));
    assert_eq!(item["originDocumentId"], a.document_id);
    db.execute(
        "UPDATE edit_operations SET target_id=?1 WHERE command_id=?2",
        params![b.document_id, request.command_id],
    )
    .unwrap();
    assert!(save(&mut db, &project, &actor, &request).is_err());
    assert!(check(&mut db, &project, &actor, &request).is_err());
    assert_eq!(
        get(&db, &project, &a.document_id).unwrap().lines[0].text,
        "需保留的正文"
    );
}

#[test]
fn screenplay_binding_scopes_cast_and_preserves_verified_history_after_archival() {
    let (mut db, project, actor, work) = fixture();
    let foreign = id();
    let member = id();
    let visitor = id();
    db.execute(
        "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,'独立项目',1,1)",
        [&foreign],
    )
    .unwrap();
    db.execute(
        "INSERT INTO characters(id,project_id,name,character_type,created_at,updated_at)
         VALUES(?1,?2,'同名角色','人物',1,1),(?3,?4,'同名角色','人物',1,1)",
        params![member, project, visitor, foreign],
    )
    .unwrap();
    let opened = create(&mut db, &project, &actor, &work.id, "档案关联剧本", &id()).unwrap();
    let cue = |key: &str, character_id: Option<String>| Line {
        key: key.into(),
        kind: "character_cue".into(),
        text: "台本化名".into(),
        scene: None,
        speech: Some(Speech {
            character_id,
            character_name_snapshot: Some("台本化名".into()),
            delivery: None,
            parenthetical: None,
            dialogue_type: None,
        }),
        source_keys: None,
        read_only: None,
    };
    validate_cast(
        &Connection::open_in_memory().unwrap(),
        &project,
        &[cue("legacy", None)],
        &[],
    )
    .unwrap();

    let mut bind = request(&opened);
    bind.lines.push(cue("linked", Some(visitor)));
    assert_eq!(
        save(&mut db, &project, &actor, &bind).unwrap_err(),
        "INVALID_CHARACTER"
    );
    bind.lines[1] = cue("linked", Some(id()));
    assert_eq!(
        save(&mut db, &project, &actor, &bind).unwrap_err(),
        "INVALID_CHARACTER"
    );
    bind.lines[1] = cue("linked", Some(member.clone()));
    save(&mut db, &project, &actor, &bind).unwrap();
    let saved = get(&db, &project, &opened.document_id).unwrap();
    assert_eq!(saved.lines, bind.lines);
    let history =
        crate::screenplay_history::list(&db, &project, &work.id, &opened.document_id).unwrap();
    let previous = history[0].id.clone();

    let mut proposed = saved.lines.clone();
    proposed.push(cue("unsaved-link", Some(member.clone())));
    let stage = crate::creative_recovery::Stage {
        project_id: project.clone(),
        body: crate::creative_recovery::Body::Screenplay {
            work_id: work.id.clone(),
            document_id: opened.document_id.clone(),
            expected_revision: saved.revision,
            lines: proposed.clone(),
        },
        command_id: id(),
    };
    crate::creative_recovery::stage(&mut db, &project, &actor, &stage).unwrap();
    assert!(crate::creative_recovery::pending(&db, &project, &actor).unwrap()[0].can_restore);
    db.execute(
        "UPDATE characters SET status='archived' WHERE id=?1",
        [&member],
    )
    .unwrap();
    let checkpoint = crate::creative_recovery::pending(&db, &project, &actor)
        .unwrap()
        .remove(0);
    assert!(!checkpoint.can_restore);
    assert!(checkpoint.can_discard);
    let mut rejected = request(&saved);
    rejected.lines = proposed;
    assert_eq!(
        save(&mut db, &project, &actor, &rejected).unwrap_err(),
        "INVALID_CHARACTER"
    );
    assert_eq!(
        get(&db, &project, &opened.document_id).unwrap().lines,
        saved.lines
    );

    let mut detach = request(&saved);
    detach.lines[0].text = "档案归档后仍可续写".into();
    save(&mut db, &project, &actor, &detach).unwrap();
    let edited = get(&db, &project, &opened.document_id).unwrap();
    assert_eq!(character_id(&edited.lines[1]), Some(member.as_str()));
    detach = request(&edited);
    detach.lines[1] = cue("linked", None);
    save(&mut db, &project, &actor, &detach).unwrap();
    let restored = crate::screenplay_history::restore(
        &mut db,
        &project,
        &actor,
        &crate::screenplay_history::Restore {
            project_id: project.clone(),
            work_id: work.id,
            document_id: opened.document_id.clone(),
            expected_revision: edited.revision + 1,
            version_id: previous,
            command_id: id(),
        },
    )
    .unwrap();
    assert_eq!(restored.lines, saved.lines);
    assert_eq!(
        get(&db, &project, &opened.document_id).unwrap().lines,
        saved.lines
    );
}
