use super::*;
use rusqlite::OptionalExtension;
fn id() -> String {
    ids::new_id().unwrap()
}
struct Fixture {
    db: Connection,
    project: String,
    actor: String,
    work: Work,
    chapter: String,
    base: String,
    incoming: String,
}
fn write(f: &mut Fixture, text: &str) {
    let before = manuscripts::get(&f.db, &f.project, &f.work.document_id).unwrap();
    crate::save::save(
        &mut f.db,
        &f.project,
        &f.actor,
        crate::save::Edit {
            document: &before.document_id,
            chapter: Some(&f.chapter),
            expected: before.revision,
            text,
            command: &id(),
        },
    )
    .unwrap();
    f.work = manuscripts::get(&f.db, &f.project, &before.document_id).unwrap()
}
fn mark(f: &mut Fixture, name: &str) -> String {
    crate::history::name_version(
        &mut f.db,
        &f.project,
        &f.actor,
        crate::history::Named {
            document: &f.work.document_id,
            chapter: &f.chapter,
            expected: f.work.revision,
            name,
            note: "合成",
            command: &id(),
        },
    )
    .unwrap()
}
fn fixture() -> Fixture {
    let (mut db, project) = crate::studio_tests::migrated_memory();
    let actor = id();
    let work = crate::save::create_work(&mut db, &project, &actor, "合成作品", &id()).unwrap();
    let chapter = work.chapters[0].id.clone();
    let mut f = Fixture {
        db,
        project,
        actor,
        work,
        chapter,
        base: String::new(),
        incoming: String::new(),
    };
    write(&mut f, "甲乙丙丁\r\n🎬尾");
    f.base = mark(&mut f, "共同基线");
    write(&mut f, "甲乙丙右\r\n🎬尾");
    f.incoming = mark(&mut f, "输入分支");
    write(&mut f, "甲乙丙丁\r\n🎬尾");
    write(&mut f, "左乙丙丁\r\n🎬尾");
    f
}
fn selection(f: &Fixture) -> Selection {
    Selection {
        project_id: f.project.clone(),
        target: Target::Novel {
            work_id: f.work.id.clone(),
            document_id: f.work.document_id.clone(),
            chapter_id: f.chapter.clone(),
            expected_revision: f.work.revision,
        },
        base: Source::Novel {
            document_id: f.work.document_id.clone(),
            chapter_id: f.chapter.clone(),
            history_id: f.base.clone(),
        },
        incoming: Source::Novel {
            document_id: f.work.document_id.clone(),
            chapter_id: f.chapter.clone(),
            history_id: f.incoming.clone(),
        },
    }
}
fn prepared(f: &Fixture, selection: Selection) -> Commit {
    let plan = preview(&f.db, &f.project, &selection).unwrap();
    let request = ReviewRequest {
        selection,
        plan_hash: plan.plan_hash,
        choices: vec![],
        confirmed_lineage: true,
    };
    let reviewed = review(&f.db, &f.project, &request).unwrap();
    Commit {
        review: request,
        review_hash: reviewed.review_hash,
        command_id: id(),
        confirmed_preview: true,
    }
}
fn counts(db: &Connection) -> (i64, i64, i64) {
    db.query_row("SELECT(SELECT count(*) FROM content_blocks),(SELECT count(*) FROM revisions),(SELECT count(*) FROM command_receipts)",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap()
}
#[test]
fn novel_merge_preserves_prior_history_and_the_old_delta_chain() {
    let mut f = fixture();
    let original: String =
        f.db.query_row(
            "SELECT snapshot_json FROM revisions WHERE id=?1",
            [&f.base],
            |r| r.get(0),
        )
        .unwrap();
    let request = prepared(&f, selection(&f));
    let review = review(&f.db, &f.project, &request.review).unwrap();
    assert_eq!(review.text, "左乙丙右\r\n🎬尾");
    let revision = f.work.revision;
    let outcome = commit(&mut f.db, &f.project, &f.actor, &request).unwrap();
    if let Outcome::Novel { work, .. } = outcome {
        assert_eq!(work.revision, revision + 1);
        assert_eq!(work.chapters[0].text, review.text)
    } else {
        panic!()
    }
    assert_eq!(
        f.db.query_row(
            "SELECT snapshot_json FROM revisions WHERE id=?1",
            [&f.base],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        original
    );
    assert_eq!(
        snapshots::preview(
            &f.db,
            &f.project,
            &manuscripts::get(&f.db, &f.project, &f.work.document_id).unwrap(),
            &f.chapter,
            &f.incoming
        )
        .unwrap(),
        "甲乙丙右\r\n🎬尾"
    );
    let history = crate::history::list(&f.db, &f.project, &f.work.document_id, &f.chapter).unwrap();
    assert!(history.iter().any(|r| r.entry.name == "三方合并"));
    let operation:String=f.db.query_row("SELECT id FROM edit_operations WHERE operation_type='chapter.save' ORDER BY rowid LIMIT 1",[],|r|r.get(0)).unwrap();
    assert_eq!(
        crate::history::preview(
            &f.db,
            &f.project,
            &f.actor,
            &f.work.document_id,
            &f.chapter,
            &format!("op:{operation}")
        )
        .unwrap(),
        "甲乙丙丁\r\n🎬尾"
    );
    let before = counts(&f.db);
    commit(&mut f.db, &f.project, &f.actor, &request).unwrap();
    assert_eq!(counts(&f.db), before);
    let mut reused = request.clone();
    reused.review.confirmed_lineage = false;
    assert_eq!(
        commit(&mut f.db, &f.project, &f.actor, &reused).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    write(&mut f, "后来新稿");
    assert_eq!(
        commit(&mut f.db, &f.project, &f.actor, &request).unwrap_err(),
        CONFLICT
    );
    assert_eq!(f.work.chapters[0].text, "后来新稿");
}
#[test]
fn stale_plan_preview_acknowledgement_and_foreign_sources_never_write() {
    let mut f = fixture();
    let selection = selection(&f);
    let plan = preview(&f.db, &f.project, &selection).unwrap();
    let before = counts(&f.db);
    let mut unconfirmed = prepared(&f, selection.clone());
    unconfirmed.confirmed_preview = false;
    assert_eq!(
        commit(&mut f.db, &f.project, &f.actor, &unconfirmed).unwrap_err(),
        "MERGE_PREVIEW_REQUIRED"
    );
    assert_eq!(counts(&f.db), before);
    let mut review_request = ReviewRequest {
        selection: selection.clone(),
        plan_hash: plan.plan_hash,
        choices: vec![],
        confirmed_lineage: false,
    };
    assert_eq!(
        review(&f.db, &f.project, &review_request).unwrap_err(),
        "MERGE_LINEAGE_UNCONFIRMED"
    );
    review_request.confirmed_lineage = true;
    let request = Commit {
        review: review_request,
        review_hash: "0".repeat(64),
        command_id: id(),
        confirmed_preview: true,
    };
    assert_eq!(
        commit(&mut f.db, &f.project, &f.actor, &request).unwrap_err(),
        "MERGE_PREVIEW_REQUIRED"
    );
    assert_eq!(counts(&f.db), before);
    let mut foreign = selection.clone();
    foreign.incoming = Source::Novel {
        document_id: id(),
        chapter_id: f.chapter.clone(),
        history_id: f.incoming.clone(),
    };
    assert!(preview(&f.db, &f.project, &foreign).is_err());
    let mut foreign = selection.clone();
    foreign.project_id = id();
    assert!(preview(&f.db, &f.project, &foreign).is_err());
    write(&mut f, "在预览后改稿");
    let request = Commit {
        review: request.review,
        review_hash: request.review_hash,
        command_id: id(),
        confirmed_preview: true,
    };
    assert_eq!(
        commit(&mut f.db, &f.project, &f.actor, &request).unwrap_err(),
        CONFLICT
    );
}
#[test]
fn merge_transaction_failure_keeps_body_receipts_and_all_history_unchanged() {
    let mut f = fixture();
    let request = prepared(&f, selection(&f));
    let before = counts(&f.db);
    let body = f.work.chapters[0].text.clone();
    f.db.execute_batch("CREATE TRIGGER synthetic_fail BEFORE INSERT ON edit_operations WHEN NEW.operation_type='history.merge' BEGIN SELECT RAISE(ABORT,'synthetic');END;").unwrap();
    assert!(commit(&mut f.db, &f.project, &f.actor, &request).is_err());
    assert_eq!(counts(&f.db), before);
    assert_eq!(
        manuscripts::get(&f.db, &f.project, &f.work.document_id)
            .unwrap()
            .chapters[0]
            .text,
        body
    );
}
fn root_variant(f: &mut Fixture) -> Variant {
    let existing:Option<(String,i64)>=f.db.query_row("SELECT id,revision FROM story_nodes WHERE work_id=?1 AND deleted_at IS NULL ORDER BY id LIMIT 1",[&f.work.id],|r|Ok((r.get(0)?,r.get(1)?))).optional().unwrap();
    let (node, expected_node_revision) = if let Some(existing) = existing {
        existing
    } else {
        let template = id();
        let level = id();
        let node = id();
        f.db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at)VALUES(?1,?2,'合成模板',1,1)",params![template,f.project]).unwrap();
        f.db.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,node_type,allow_children,created_at,updated_at)VALUES(?1,?2,0,'章','terminal',0,1,1)",params![level,template]).unwrap();
        f.db.execute(
            "UPDATE works SET structure_template_id=?1 WHERE id=?2",
            params![template, f.work.id],
        )
        .unwrap();
        f.db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,created_at,updated_at)VALUES(?1,?2,?3,?4,'合成节点',1,1)",params![node,f.work.id,template,level]).unwrap();
        (node, 1)
    };
    variants::create(
        &mut f.db,
        &f.project,
        &f.actor,
        &variants::Create {
            project_id: f.project.clone(),
            work_id: f.work.id.clone(),
            node_id: node,
            expected_node_revision,
            name: "共同源稿".into(),
            mode: "blank".into(),
            source_variant_id: None,
            expected_source_revision: None,
            expected_source_block_revision: None,
            relation_type: None,
            command_id: id(),
        },
    )
    .unwrap()
}
fn variant_write(f: &mut Fixture, v: &Variant, text: &str) -> Variant {
    variants::save(
        &mut f.db,
        &f.project,
        &f.actor,
        &variants::Edit {
            project_id: f.project.clone(),
            work_id: f.work.id.clone(),
            node_id: v.node_id.clone(),
            variant_id: v.id.clone(),
            expected_revision: v.revision,
            expected_block_revision: v.block_revision,
            text: text.into(),
            copy_on_write: false,
            restore_revision_id: None,
            command_id: id(),
        },
    )
    .unwrap()
}
#[test]
fn variant_merge_requires_recorded_lineage_and_preserves_the_source_variant() {
    let mut f = fixture();
    let a = root_variant(&mut f);
    let a = variant_write(&mut f, &a, "甲乙丙丁");
    let base = variants::history(&f.db, &f.project, &f.work.id, &a.id).unwrap()[0]
        .id
        .clone();
    let b = variants::create(
        &mut f.db,
        &f.project,
        &f.actor,
        &variants::Create {
            project_id: f.project.clone(),
            work_id: f.work.id.clone(),
            node_id: a.node_id.clone(),
            expected_node_revision: a.node_revision,
            name: "派生稿".into(),
            mode: "copy".into(),
            source_variant_id: Some(a.id.clone()),
            expected_source_revision: Some(a.revision),
            expected_source_block_revision: Some(a.block_revision),
            relation_type: Some("derived_from".into()),
            command_id: id(),
        },
    )
    .unwrap();
    let b = variant_write(&mut f, &b, "左乙丙丁");
    let a = variant_write(&mut f, &a, "甲乙丙右");
    let incoming = variants::history(&f.db, &f.project, &f.work.id, &a.id).unwrap()[0]
        .id
        .clone();
    let selection = Selection {
        project_id: f.project.clone(),
        target: Target::Variant {
            work_id: f.work.id.clone(),
            node_id: b.node_id.clone(),
            variant_id: b.id.clone(),
            expected_revision: b.revision,
            expected_block_revision: b.block_revision,
            copy_on_write: false,
        },
        base: Source::Variant {
            variant_id: a.id.clone(),
            history_id: base,
        },
        incoming: Source::Variant {
            variant_id: a.id.clone(),
            history_id: incoming,
        },
    };
    let request = prepared(&f, selection);
    let outcome = commit(&mut f.db, &f.project, &f.actor, &request).unwrap();
    if let Outcome::Variant { variant } = outcome {
        assert_eq!(variant.text, "左乙丙右");
        assert_eq!(variant.revision, b.revision + 1)
    } else {
        panic!()
    };
    assert_eq!(
        variants::get(&f.db, &f.project, &f.work.id, &a.id)
            .unwrap()
            .text,
        "甲乙丙右"
    );
    assert_eq!(
        variants::history(&f.db, &f.project, &f.work.id, &b.id)
            .unwrap()
            .len(),
        4
    );
}
#[test]
fn a_pending_unsubmitted_buffer_cannot_be_silently_retired_by_merge() {
    let mut f = fixture();
    let request = prepared(&f, selection(&f));
    crate::checkpoints::stage(
        &mut f.db,
        &f.project,
        &f.actor,
        crate::save::Edit {
            document: &f.work.document_id,
            chapter: Some(&f.chapter),
            expected: f.work.revision,
            text: "尚未处理的草稿",
            command: &id(),
        },
    )
    .unwrap();
    let before = counts(&f.db);
    assert_eq!(
        commit(&mut f.db, &f.project, &f.actor, &request).unwrap_err(),
        "RECOVERY_PENDING"
    );
    assert_eq!(counts(&f.db), before);
    assert_eq!(
        crate::checkpoints::pending(&f.db, &f.project, &f.actor, &f.work)
            .unwrap()
            .len(),
        1
    );
}
#[test]
fn source_pages_keep_stable_history_ids_and_reviewed_result_survives_reopen() {
    let mut f = fixture();
    let target = selection(&f).target;
    let page = sources(
        &f.db,
        &f.project,
        &SourceRequest {
            project_id: f.project.clone(),
            target: target.clone(),
            source_variant_id: None,
            before_number: None,
        },
    )
    .unwrap();
    assert!(
        page.options
            .iter()
            .any(|o| matches!(&o.reference,Source::Novel{history_id,..}if history_id==&f.base))
    );
    let request = prepared(&f, selection(&f));
    commit(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("synthetic.sqlite3");
    f.db.backup(
        rusqlite::MAIN_DB,
        &path,
        None::<fn(rusqlite::backup::Progress)>,
    )
    .unwrap();
    let reopened =
        Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    if let Outcome::Novel { work, .. } = current(&reopened, &f.project, &target).unwrap() {
        assert_eq!(work.chapters[0].text, "左乙丙右\r\n🎬尾")
    } else {
        panic!()
    }
}

#[test]
fn conflict_choices_are_bound_to_the_complete_reviewed_preview() {
    let mut f = fixture();
    write(&mut f, "甲乙丙左\r\n🎬尾");
    let selection = selection(&f);
    let plan = preview(&f.db, &f.project, &selection).unwrap();
    assert_eq!(plan.core.merge.conflicts, 1);
    let mut requested = ReviewRequest {
        selection,
        plan_hash: plan.plan_hash,
        choices: vec![],
        confirmed_lineage: true,
    };
    assert_eq!(
        review(&f.db, &f.project, &requested).unwrap_err(),
        "MERGE_UNRESOLVED"
    );
    let conflict = plan
        .core
        .merge
        .segments
        .iter()
        .find_map(|s| {
            if let merge_engine::Segment::Conflict { id, .. } = s {
                Some(id.clone())
            } else {
                None
            }
        })
        .unwrap();
    requested.choices = vec![Choice {
        id: conflict,
        pick: merge_engine::Pick::Custom,
        text: Some("合并\r新行🎞".into()),
    }];
    let reviewed = review(&f.db, &f.project, &requested).unwrap();
    assert_eq!(reviewed.text, "甲乙丙合并\r新行🎞\r\n🎬尾");
    let proper = Commit {
        review: requested,
        review_hash: reviewed.review_hash,
        command_id: id(),
        confirmed_preview: true,
    };
    let mut changed = proper.clone();
    changed.review.choices[0].text = Some("预览后偷换".into());
    let before = counts(&f.db);
    assert_eq!(
        commit(&mut f.db, &f.project, &f.actor, &changed).unwrap_err(),
        "MERGE_PREVIEW_REQUIRED"
    );
    assert_eq!(counts(&f.db), before);
    commit(&mut f.db, &f.project, &f.actor, &proper).unwrap();
    assert_eq!(
        manuscripts::get(&f.db, &f.project, &f.work.document_id)
            .unwrap()
            .chapters[0]
            .text,
        reviewed.text
    );
}
#[test]
fn unrelated_variant_histories_cannot_be_confirmed_as_recorded_ancestry() {
    let mut f = fixture();
    let a = root_variant(&mut f);
    let b = root_variant(&mut f);
    let base = variants::history(&f.db, &f.project, &f.work.id, &a.id).unwrap()[0]
        .id
        .clone();
    let incoming = variants::history(&f.db, &f.project, &f.work.id, &b.id).unwrap()[0]
        .id
        .clone();
    let selection = Selection {
        project_id: f.project.clone(),
        target: Target::Variant {
            work_id: f.work.id.clone(),
            node_id: a.node_id.clone(),
            variant_id: a.id.clone(),
            expected_revision: a.revision,
            expected_block_revision: a.block_revision,
            copy_on_write: false,
        },
        base: Source::Variant {
            variant_id: a.id,
            history_id: base,
        },
        incoming: Source::Variant {
            variant_id: b.id,
            history_id: incoming,
        },
    };
    assert_eq!(
        preview(&f.db, &f.project, &selection).unwrap_err(),
        "MERGE_LINEAGE_UNCONFIRMED"
    );
}

#[test]
fn merging_body_updates_existing_annotation_anchors_in_the_same_transaction() {
    let mut f = fixture();
    let note = crate::annotations::change(
        &mut f.db,
        &f.project,
        &f.actor,
        crate::annotations::ChangeRequest {
            work_id: f.work.id.clone(),
            document_id: f.work.document_id.clone(),
            expected_revision: f.work.revision,
            action: crate::annotations::Action::Create {
                kind: "author_note".into(),
                body: "保留合成批注".into(),
                target: crate::annotations::Selection {
                    chapter_id: f.chapter.clone(),
                    start: 3,
                    quote: "丁".into(),
                },
            },
            command_id: id(),
        },
    )
    .unwrap();
    let request = prepared(&f, selection(&f));
    commit(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let current = manuscripts::get(&f.db, &f.project, &f.work.document_id).unwrap();
    let notes = crate::annotations::list(
        &f.db,
        &f.project,
        &f.actor,
        &crate::annotations::Scope {
            work_id: current.id,
            document_id: current.document_id,
            expected_revision: current.revision,
        },
    )
    .unwrap();
    let data = serde_json::to_value(notes).unwrap();
    let row = data
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == note.id)
        .unwrap();
    assert_eq!(row["body"], "保留合成批注");
    assert_eq!(row["quote"], "丁");
    assert!(row["start"].is_null());
}
