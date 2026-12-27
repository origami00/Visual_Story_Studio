use super::*;
fn id() -> String {
    ids::new_id().unwrap()
}
struct Fixture {
    _dir: tempfile::TempDir,
    path: std::path::PathBuf,
    db: Connection,
    project: String,
    work: manuscripts::Work,
    mark: String,
    script: screenplay::Snapshot,
    variant: variants::Variant,
}
fn fixture() -> Fixture {
    let (mut db, project) = crate::studio_tests::migrated_memory();
    let actor = id();
    let mut work =
        crate::save::create_work(&mut db, &project, &actor, "合成恢复小说", &id()).unwrap();
    crate::save::save(
        &mut db,
        &project,
        &actor,
        crate::save::Edit {
            document: &work.document_id,
            chapter: Some(&work.chapters[0].id),
            expected: work.revision,
            text: "核验🙂正文\r\n旧尾",
            command: &id(),
        },
    )
    .unwrap();
    work = manuscripts::get(&db, &project, &work.document_id).unwrap();
    let mark = crate::history::name_version(
        &mut db,
        &project,
        &actor,
        crate::history::Named {
            document: &work.document_id,
            chapter: &work.chapters[0].id,
            expected: work.revision,
            name: "保留的历史",
            note: "合成",
            command: &id(),
        },
    )
    .unwrap();
    crate::save::save(
        &mut db,
        &project,
        &actor,
        crate::save::Edit {
            document: &work.document_id,
            chapter: Some(&work.chapters[0].id),
            expected: work.revision,
            text: "核验🙂正文\r新尾\n",
            command: &id(),
        },
    )
    .unwrap();
    work = manuscripts::get(&db, &project, &work.document_id).unwrap();
    let script =
        screenplay::create(&mut db, &project, &actor, &work.id, "合成剧本", &id()).unwrap();
    let mut lines = script.lines.clone();
    lines[0].key = "opaque:合成元素甲".into();
    lines[0].text = "只读原文\r\n🎬".into();
    let mut second = lines[0].clone();
    second.key = "opaque:合成元素乙".into();
    second.text = "第二元素".into();
    lines.push(second);
    screenplay::save(
        &mut db,
        &project,
        &actor,
        &screenplay::Request {
            kind: "screenplay".into(),
            project_id: project.clone(),
            work_id: work.id.clone(),
            document_id: script.document_id.clone(),
            expected_revision: script.revision,
            command_id: id(),
            lines,
        },
    )
    .unwrap();
    let script = screenplay::get(&db, &project, &script.document_id).unwrap();
    let (template, level, node) = (id(), id(), id());
    db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?1,?2,'模板',1,1)",params![template,project]).unwrap();
    db.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,node_type,allow_children,created_at,updated_at) VALUES(?1,?2,0,'章','terminal',0,1,1)",params![level,template]).unwrap();
    db.execute(
        "UPDATE works SET structure_template_id=?1 WHERE id=?2",
        params![template, work.id],
    )
    .unwrap();
    db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,created_at,updated_at) VALUES(?1,?2,?3,?4,'节点',1,1)",params![node,work.id,template,level]).unwrap();
    let variant = variants::create(
        &mut db,
        &project,
        &actor,
        &variants::Create {
            project_id: project.clone(),
            work_id: work.id.clone(),
            node_id: node,
            expected_node_revision: 1,
            name: "合成变体".into(),
            mode: "blank".into(),
            source_variant_id: None,
            expected_source_revision: None,
            expected_source_block_revision: None,
            relation_type: None,
            command_id: id(),
        },
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("copy.sqlite3");
    db.backup(
        rusqlite::MAIN_DB,
        &path,
        None::<fn(rusqlite::backup::Progress)>,
    )
    .unwrap();
    Fixture {
        _dir: dir,
        path,
        db,
        project,
        work,
        mark,
        script,
        variant,
    }
}
fn reader_db(f: &Fixture) -> Connection {
    let db =
        Connection::open_with_flags(&f.path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    db.execute_batch("PRAGMA query_only=ON;PRAGMA trusted_schema=OFF;")
        .unwrap();
    db
}
fn selection(f: &Fixture) -> Selection {
    Selection {
        state: State {
            target: Target::Novel {
                work_id: f.work.id.clone(),
                document_id: f.work.document_id.clone(),
            },
            history_id: None,
        },
        unit_id: f.work.chapters[0].id.clone(),
    }
}
#[test]
fn snapshot_reader_requires_physical_readonly_queryonly_and_the_real_project() {
    let f = fixture();
    assert!(Reader::new(&f.db, &f.project).is_err());
    let db =
        Connection::open_with_flags(&f.path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert!(Reader::new(&db, &f.project).is_err());
    db.execute_batch("PRAGMA query_only=ON;").unwrap();
    assert!(Reader::new(&db, &id()).is_err());
    assert!(Reader::new(&db, &f.project).is_ok());
}
#[test]
fn current_and_immutable_historical_text_read_back_without_touching_the_faulted_source() {
    let f = fixture();
    let bytes = std::fs::read(&f.path).unwrap();
    drop(f.db);
    let db = reader_db_without_source(&f.path);
    let reader = Reader::new(&db, &f.project).unwrap();
    let catalog = reader.catalog(None).unwrap();
    assert_eq!(catalog.items.len(), 3);
    let mut selected = selection_without_source(&f.work);
    assert_eq!(reader.text(&selected).unwrap().text, "核验🙂正文\r新尾\n");
    selected.state.history_id = Some(f.mark.clone());
    assert_eq!(reader.text(&selected).unwrap().text, "核验🙂正文\r\n旧尾");
    let versions = reader.versions(&selected.state.target, None).unwrap();
    assert!(versions.items.iter().any(|v| v.id == f.mark));
    assert_eq!(
        reader.units(&selected.state, None).unwrap().items[0].id,
        selected.unit_id
    );
    let mut foreign = selected;
    foreign.state.target = Target::Novel {
        work_id: id(),
        document_id: f.work.document_id.clone(),
    };
    assert!(reader.text(&foreign).is_err());
    assert_eq!(std::fs::read(&f.path).unwrap(), bytes);
    for suffix in ["-wal", "-shm", "-journal"] {
        assert!(!std::path::PathBuf::from(format!("{}{suffix}", f.path.display())).exists())
    }
}
fn reader_db_without_source(path: &std::path::Path) -> Connection {
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    db.execute_batch("PRAGMA query_only=ON;PRAGMA trusted_schema=OFF;")
        .unwrap();
    db
}
fn selection_without_source(work: &manuscripts::Work) -> Selection {
    Selection {
        state: State {
            target: Target::Novel {
                work_id: work.id.clone(),
                document_id: work.document_id.clone(),
            },
            history_id: None,
        },
        unit_id: work.chapters[0].id.clone(),
    }
}

#[test]
fn comparison_proves_two_checkpoints_or_current_for_one_archived_chapter() {
    let mut f = fixture();
    let actor = id();
    let chapter = f.work.chapters[0].id.clone();
    let later = crate::history::name_version(
        &mut f.db,
        &f.project,
        &actor,
        crate::history::Named {
            document: &f.work.document_id,
            chapter: &chapter,
            expected: f.work.revision,
            name: "第二个检查点",
            note: "",
            command: &id(),
        },
    )
    .unwrap();
    let current = format!("{}🙂\r\n此处\r", "甲".repeat(PAGE_UNITS + 1));
    let command = id();
    let revision = crate::save::save(
        &mut f.db,
        &f.project,
        &actor,
        crate::save::Edit {
            document: &f.work.document_id,
            chapter: Some(&chapter),
            expected: f.work.revision,
            text: &current,
            command: &command,
        },
    )
    .unwrap();
    crate::chapters::edit(
        &mut f.db,
        &f.project,
        &actor,
        crate::chapters::Request {
            document: &f.work.document_id,
            expected: revision,
            id: &chapter,
            action: &crate::chapters::ChapterAction::Create {
                title: "另一个单元".into(),
            },
            command: &id(),
        },
    )
    .unwrap();
    let snapshot = manuscripts::get(&f.db, &f.project, &f.work.document_id).unwrap();
    let other_chapter = &snapshot
        .chapters
        .iter()
        .find(|item| item.id != chapter)
        .unwrap()
        .id;
    let operation: String =
        f.db.query_row(
            "SELECT id FROM edit_operations WHERE command_id=?1",
            [&command],
            |row| row.get(0),
        )
        .unwrap();
    let foreign_revision: String =
        f.db.query_row(
            "SELECT id FROM revisions WHERE subject_id=?1 LIMIT 1",
            [&f.script.document_id],
            |row| row.get(0),
        )
        .unwrap();
    f.db.execute("UPDATE works SET archived_at=1 WHERE id=?1", [&f.work.id])
        .unwrap();
    std::fs::remove_file(&f.path).unwrap();
    f.db.backup(
        rusqlite::MAIN_DB,
        &f.path,
        None::<fn(rusqlite::backup::Progress)>,
    )
    .unwrap();
    drop(f.db);
    let original = std::fs::read(&f.path).unwrap();
    let db = reader_db_without_source(&f.path);
    let reader = Reader::new(&db, &f.project).unwrap();
    let target = selection_without_source(&f.work).state.target;
    let pair = |unit: &str, right: Option<&str>| {
        serde_json::from_value(serde_json::json!({
            "target":target,"unitId":unit,"leftHistoryId":f.mark,"rightHistoryId":right
        }))
        .unwrap()
    };
    let live = serde_json::to_value(reader.compare(pair(&chapter, None)).unwrap()).unwrap();
    assert_eq!(live["unitId"], chapter);
    assert_eq!(live["left"]["historyId"], f.mark);
    assert_eq!(live["left"]["text"], "核验🙂正文\r\n旧尾");
    assert_eq!(live["right"]["historyId"], serde_json::Value::Null);
    assert_eq!(live["right"]["number"], snapshot.revision);
    assert_eq!(live["right"]["text"], current);
    assert_eq!(
        live["right"]["sha256"],
        format!("{:x}", Sha256::digest(current.as_bytes()))
    );
    assert_eq!(live["right"]["bytes"], current.len());
    let versions = reader.versions(&target, None).unwrap();
    let history =
        serde_json::to_value(reader.compare(pair(&chapter, Some(&later))).unwrap()).unwrap();
    assert_eq!(history["left"], live["left"]);
    assert_eq!(history["right"]["historyId"], later);
    assert_eq!(history["right"]["text"], "核验🙂正文\r新尾\n");
    assert_eq!(
        history["right"]["number"],
        versions
            .items
            .iter()
            .find(|v| v.id == later)
            .unwrap()
            .number
    );
    assert!(reader.compare(pair(other_chapter, None)).is_err());
    assert!(
        reader
            .compare(pair(&chapter, Some(&foreign_revision)))
            .is_err()
    );
    assert!(reader.compare(pair(&chapter, Some(&operation))).is_err());
    assert!(reader.compare(pair(&chapter, Some(&f.mark))).is_err());
    assert!(db.is_autocommit());
    assert_eq!(std::fs::read(&f.path).unwrap(), original);
    for suffix in ["-wal", "-shm", "-journal"] {
        assert!(!std::path::PathBuf::from(format!("{0}{suffix}", f.path.display())).exists());
    }
}

#[test]
fn comparison_limits_combined_utf8_bytes_without_truncating_single_reads() {
    let mut f = fixture();
    let actor = id();
    let chapter = &f.work.chapters[0].id;
    let current = "甲".repeat((4 * 1024 * 1024) / 3);
    crate::save::save(
        &mut f.db,
        &f.project,
        &actor,
        crate::save::Edit {
            document: &f.work.document_id,
            chapter: Some(chapter),
            expected: f.work.revision,
            text: &current,
            command: &id(),
        },
    )
    .unwrap();
    std::fs::remove_file(&f.path).unwrap();
    f.db.backup(
        rusqlite::MAIN_DB,
        &f.path,
        None::<fn(rusqlite::backup::Progress)>,
    )
    .unwrap();
    let db = reader_db(&f);
    let reader = Reader::new(&db, &f.project).unwrap();
    let selected = selection(&f);
    let pair = serde_json::from_value(serde_json::json!({
        "target":selected.state.target,"unitId":chapter,"leftHistoryId":f.mark,"rightHistoryId":null
    }))
    .unwrap();
    assert_eq!(
        reader.compare(pair).err().as_deref(),
        Some("RECOVERY_COMPARE_BUDGET")
    );
    assert!(db.is_autocommit());
    assert_eq!(reader.text(&selected).unwrap().text, current);
}

#[test]
fn screenplay_elements_and_variant_history_keep_native_scope() {
    let f = fixture();
    let db = reader_db(&f);
    let reader = Reader::new(&db, &f.project).unwrap();
    let script = State {
        target: Target::Screenplay {
            work_id: f.work.id.clone(),
            document_id: f.script.document_id.clone(),
        },
        history_id: None,
    };
    let lines = reader.units(&script, None).unwrap();
    assert_eq!(lines.items.len(), f.script.lines.len());
    assert_eq!(
        reader
            .units(&script, Some(&lines.items[0].id))
            .unwrap()
            .items
            .len(),
        1
    );
    let histories = reader.versions(&script.target, None).unwrap();
    let history = State {
        history_id: Some(histories.items[0].id.clone()),
        ..script
    };
    let old = reader.units(&history, None).unwrap();
    let pair = |history_id: &str| {
        serde_json::from_value(serde_json::json!({
            "target":history.target,"unitId":old.items[0].id,
            "leftHistoryId":history_id,"rightHistoryId":null
        }))
        .unwrap()
    };
    let compared =
        serde_json::to_value(reader.compare(pair(&histories.items[0].id)).unwrap()).unwrap();
    assert_eq!(compared["left"]["text"], f.script.lines[0].text);
    assert_eq!(compared["right"]["text"], f.script.lines[0].text);
    let initial = histories.items.last().unwrap();
    assert_ne!(initial.id, histories.items[0].id);
    assert_eq!(
        reader.compare(pair(&initial.id)).err().as_deref(),
        Some("RECOVERY_COMPARE_CHECKPOINT_UNAVAILABLE")
    );
    assert_eq!(
        reader
            .text(&Selection {
                state: history,
                unit_id: old.items[0].id.clone()
            })
            .unwrap()
            .text,
        f.script.lines[0].text
    );
    let state = State {
        target: Target::Variant {
            work_id: f.work.id.clone(),
            node_id: f.variant.node_id.clone(),
            variant_id: f.variant.id.clone(),
        },
        history_id: None,
    };
    let versions = reader.versions(&state.target, None).unwrap();
    let selected = Selection {
        state: State {
            history_id: Some(versions.items[0].id.clone()),
            ..state
        },
        unit_id: f.variant.id.clone(),
    };
    assert_eq!(reader.text(&selected).unwrap().text, "");
    let pair = serde_json::from_value(serde_json::json!({
        "target":selected.state.target,"unitId":selected.unit_id,
        "leftHistoryId":versions.items[0].id,"rightHistoryId":null
    }))
    .unwrap();
    let compared = serde_json::to_value(reader.compare(pair).unwrap()).unwrap();
    assert_eq!(compared["left"]["text"], "");
    assert_eq!(compared["right"]["text"], "");
    let mut wrong = selected;
    wrong.unit_id = f.script.lines[0].key.clone();
    assert!(reader.text(&wrong).is_err());
}
#[test]
fn archived_novel_is_readonly_and_unsupported_archived_targets_stay_visible() {
    let f = fixture();
    f.db.execute("UPDATE works SET archived_at=1 WHERE id=?1", [&f.work.id])
        .unwrap();
    std::fs::remove_file(&f.path).unwrap();
    f.db.backup(
        rusqlite::MAIN_DB,
        &f.path,
        None::<fn(rusqlite::backup::Progress)>,
    )
    .unwrap();
    let db = reader_db(&f);
    let reader = Reader::new(&db, &f.project).unwrap();
    assert_eq!(
        reader.text(&selection(&f)).unwrap().text,
        "核验🙂正文\r新尾\n"
    );
    let catalog = reader.catalog(None).unwrap();
    assert!(catalog.items.iter().all(|i| i.archived));
    assert_eq!(
        catalog
            .items
            .iter()
            .filter(|i| i.target.is_none() && i.diagnostic.is_some())
            .count(),
        2
    );
}
#[test]
fn pagination_preserves_full_utf16_and_mixed_line_endings_and_rejects_mid_pairs() {
    let text = Text {
        title: "合成".into(),
        text: format!("{}🙂\r\n尾\r", "甲".repeat(PAGE_UNITS - 1)),
        revision: 1,
    };
    let one = page(&text, 0).unwrap();
    let two = page(&text, one.next_start.unwrap()).unwrap();
    assert_eq!(one.text + &two.text, text.text);
    assert!(two.next_start.is_none());
    assert_eq!(one.sha256, two.sha256);
    assert!(page(&text, PAGE_UNITS).is_err());
    assert!(page(&text, PAGE_UNITS + 2).is_err());
    assert!(page(&text, usize::MAX).is_err());
    assert_eq!(
        page(
            &Text {
                title: "空".into(),
                text: String::new(),
                revision: 1,
            },
            0
        )
        .unwrap()
        .text,
        ""
    );
}
#[test]
fn schema_four_novel_reads_without_upgrading_or_adding_archive_columns() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir(&data).unwrap();
    let path = data.join("project.sqlite3");
    let project = id();
    crate::bootstrap::initialize(dir.path(), &path, &project, "合成旧版保全").unwrap();
    let db = Connection::open(&path).unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON;PRAGMA recursive_triggers=ON;")
        .unwrap();
    let (work, document, block, item) = (id(), id(), id(), id());
    db.execute(
        "INSERT INTO works(id,project_id,name,created_at,updated_at)VALUES(?1,?2,'旧正文',1,1)",
        params![work, project],
    )
    .unwrap();
    db.execute(
        "INSERT INTO documents(id,work_id,title,created_at,updated_at)VALUES(?1,?2,'旧版稿',1,1)",
        params![document, work],
    )
    .unwrap();
    db.execute("INSERT INTO content_block_types(type_key,display_name,created_at,updated_at)VALUES('vss.plain_text.v1','纯文本',1,1)",[]).unwrap();
    db.execute("INSERT INTO content_blocks(id,origin_document_id,owner_document_id,block_type,content_json,created_at,updated_at)VALUES(?1,?2,?2,'vss.plain_text.v1',?3,1,1)",params![block,document,serde_json::json!({"text":"旧版🙂\r\n完整原文"}).to_string()]).unwrap();
    db.execute("INSERT INTO document_items(id,document_id,item_type,standalone_content_block_id,created_at,updated_at)VALUES(?1,?2,'standalone_content',?3,1,1)",params![item,document,block]).unwrap();
    drop(db);
    let before = std::fs::read(&path).unwrap();
    let db = reader_db_without_source(&path);
    let reader = Reader::new(&db, &project).unwrap();
    let catalog = reader.catalog(None).unwrap();
    let target = catalog.items[0].target.clone().unwrap();
    let state = State {
        target,
        history_id: None,
    };
    assert_eq!(reader.units(&state, None).unwrap().items[0].id, item);
    assert_eq!(
        reader
            .text(&Selection {
                state,
                unit_id: item
            })
            .unwrap()
            .text,
        "旧版🙂\r\n完整原文"
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(
        db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        4
    );
}
