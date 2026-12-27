use super::*;
use crate::{
    business_api::tests::{ACTOR, PROJECT, fixture},
    chapters::{self, ChapterAction},
    checkpoints, creative_recovery, screenplay,
};

fn id() -> String {
    ids::new_id().unwrap()
}

fn setup() -> (Connection, manuscripts::Work, Draft) {
    let (mut db, original) = fixture();
    let document = original.document_id;
    for title in ["第二章", "第三章"] {
        let work = manuscripts::get(&db, PROJECT, &document).unwrap();
        chapters::edit(
            &mut db,
            PROJECT,
            ACTOR,
            chapters::Request {
                document: &document,
                expected: work.revision,
                id: &work.chapters.last().unwrap().id,
                action: &ChapterAction::Create {
                    title: title.into(),
                },
                command: &id(),
            },
        )
        .unwrap();
    }
    for (index, text) in [
        "第一章 𠮷岸下雨。\n下一行。",
        "第二章 旧纸船。",
        "第三章 旧车站。",
    ]
    .into_iter()
    .enumerate()
    {
        let work = manuscripts::get(&db, PROJECT, &document).unwrap();
        save::save(
            &mut db,
            PROJECT,
            ACTOR,
            save::Edit {
                document: &document,
                chapter: Some(&work.chapters[index].id),
                expected: work.revision,
                text,
                command: &id(),
            },
        )
        .unwrap();
    }
    let work = manuscripts::get(&db, PROJECT, &document).unwrap();
    let edits = [
        ("𠮷岸下雨", "𠮷岸放晴"),
        ("旧纸船", "蓝色纸船"),
        ("旧车站", "新车站"),
    ];
    let draft = Draft {
        project_id: PROJECT.into(),
        batch_id: id(),
        items: work
            .chapters
            .iter()
            .zip(edits)
            .map(|(chapter, (find, replace))| Edit {
                command_id: id(),
                document_id: document.clone(),
                chapter_id: chapter.id.clone(),
                expected_revision: work.revision,
                find: find.into(),
                replace: replace.into(),
            })
            .collect(),
    };
    (db, work, draft)
}

fn invoke(db: &mut Connection, purpose: Purpose, selection: Selection) -> Result<Value, String> {
    let lease = id();
    let authorization = approve(db, &lease, ACTOR, purpose, selection, |_| true)?;
    operate(db, PROJECT, &lease, ACTOR, purpose, authorization)
}

fn batch_counts(db: &Connection) -> (i64, i64, i64) {
    db.query_row(
        "SELECT count(*),count(DISTINCT o.transaction_id),count(DISTINCT o.operation_group_id)
         FROM edit_operations o JOIN command_receipts r ON r.operation_id=o.id
         AND r.transaction_id=o.transaction_id AND r.operation_group_id=o.operation_group_id
         JOIN edit_sessions s ON s.id=o.session_id AND s.status='closed'
         WHERE o.source='system' AND o.operation_type='chapter.save'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .unwrap()
}

#[test]
fn selected_chapters_commit_as_one_group_with_consecutive_revisions_and_sealed_recovery() {
    let (mut db, before, draft) = setup();
    let targets = chapter_targets(&db, PROJECT, &before.document_id).unwrap();
    assert_eq!(targets["revision"], before.revision);
    assert_eq!(
        targets["chapters"][0],
        json!({"id":before.chapters[0].id,"title":"第一章"})
    );
    assert!(!targets.to_string().contains("𠮷岸下雨"));
    let plan = preview(&db, PROJECT, draft.clone()).unwrap();
    assert_eq!(plan.snapshots[0].offset_bytes, "第一章 ".len());
    assert_eq!(plan.snapshots[0].line, 1);
    assert_eq!(
        plan.snapshots[0].before_sha256,
        hash_bytes(before.chapters[0].text.as_bytes())
    );
    assert_eq!(batch_counts(&db), (0, 0, 0));
    let mut selection = Selection {
        plan,
        selected_command_ids: vec![
            draft.items[1].command_id.clone(),
            draft.items[0].command_id.clone(),
        ],
    };
    let recovered = invoke(&mut db, Purpose::Recover, selection.clone()).unwrap();
    assert_eq!(recovered["outcome"], "notCommitted");
    assert_eq!(recovered["receipts"], json!([]));

    let first = invoke(&mut db, Purpose::Execute, selection.clone()).unwrap();
    assert_eq!(first["outcome"], "committed");
    assert_eq!(batch_counts(&db), (2, 1, 2));
    let updated = manuscripts::get(&db, PROJECT, &before.document_id).unwrap();
    assert_eq!(updated.revision, before.revision + 2);
    assert_eq!(updated.chapters[0].text, "第一章 𠮷岸放晴。\n下一行。");
    assert_eq!(updated.chapters[1].text, "第二章 蓝色纸船。");
    assert_eq!(updated.chapters[2], before.chapters[2]);
    for i in 0..2 {
        let final_json = first["receipts"][i]["resultJson"].as_str().unwrap();
        let receipt: Value = serde_json::from_str(final_json).unwrap();
        assert_eq!(receipt["revision"], before.revision + 1 + i as i64);
        assert_eq!(receipt["command_id"], draft.items[i].command_id);
        assert_eq!(
            receipt["after_sha256"],
            hash_bytes(updated.chapters[i].text.as_bytes())
        );
        let rows =
            history::list(&db, PROJECT, &before.document_id, &before.chapters[i].id).unwrap();
        let op = rows
            .iter()
            .find(|row| row.entry.name == "Codex 批量修改")
            .unwrap();
        assert_eq!(op.entry.source, "system");
        assert_eq!(
            history::preview(
                &db,
                PROJECT,
                ACTOR,
                &before.document_id,
                &before.chapters[i].id,
                &op.entry.id
            )
            .unwrap(),
            updated.chapters[i].text
        );
    }
    save::save(
        &mut db,
        PROJECT,
        ACTOR,
        save::Edit {
            document: &before.document_id,
            chapter: Some(&before.chapters[2].id),
            expected: updated.revision,
            text: "重试前的新稿。",
            command: &id(),
        },
    )
    .unwrap();
    // Reordering selectors does not change the approved plan order.
    selection.selected_command_ids.reverse();
    for purpose in [Purpose::Execute, Purpose::Recover] {
        let replay = invoke(&mut db, purpose, selection.clone()).unwrap();
        assert_eq!(replay["outcome"], "replayed");
        for i in 0..2 {
            assert_eq!(
                replay["receipts"][i]["resultJson"],
                first["receipts"][i]["resultJson"]
            );
            assert_eq!(replay["receipts"][i]["replayed"], true);
            let sealed: String = db
                .query_row(
                    "SELECT result_json FROM command_receipts WHERE command_id=?1",
                    [&draft.items[i].command_id],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(replay["receipts"][i]["resultJson"], sealed);
        }
    }
    assert_eq!(batch_counts(&db), (2, 1, 2));
    let after_retry = manuscripts::get(&db, PROJECT, &before.document_id).unwrap();
    assert_eq!(after_retry.revision, updated.revision + 1);
    assert_eq!(after_retry.chapters[2].text, "重试前的新稿。");
    selection.selected_command_ids.pop();
    assert_eq!(
        invoke(&mut db, Purpose::Recover, selection).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
}

#[test]
fn deny_cancel_and_mid_batch_failure_preserve_all_bytes_and_retry_original_selection() {
    let (mut db, before, draft) = setup();
    let plan = preview(&db, PROJECT, draft.clone()).unwrap();
    let selection = Selection {
        plan,
        selected_command_ids: draft
            .items
            .iter()
            .map(|edit| edit.command_id.clone())
            .collect(),
    };
    let lease = id();
    assert_eq!(
        approve(
            &db,
            &lease,
            ACTOR,
            Purpose::Execute,
            selection.clone(),
            |_| { false }
        )
        .err()
        .as_deref(),
        Some(DENIED)
    );
    let approval = approve(
        &db,
        &lease,
        ACTOR,
        Purpose::Recover,
        selection.clone(),
        |_| true,
    )
    .unwrap();
    assert_eq!(
        operate(&mut db, PROJECT, &lease, ACTOR, Purpose::Execute, approval).unwrap_err(),
        DENIED
    );
    db.execute_batch(&format!(
        "CREATE TRIGGER stop_batch BEFORE INSERT ON command_receipts
         WHEN NEW.command_id='{}' BEGIN SELECT RAISE(ABORT,'synthetic receipt failure'); END;",
        draft.items[1].command_id,
    ))
    .unwrap();
    assert_eq!(
        invoke(&mut db, Purpose::Execute, selection.clone()).unwrap_err(),
        "MIGRATION_SQL_FAILED"
    );
    let after = manuscripts::get(&db, PROJECT, &before.document_id).unwrap();
    assert_eq!(after.revision, before.revision);
    assert_eq!(after.chapters, before.chapters);
    assert_eq!(batch_counts(&db), (0, 0, 0));
    assert_eq!(
        invoke(&mut db, Purpose::Recover, selection.clone()).unwrap()["outcome"],
        "notCommitted"
    );
    db.execute_batch("DROP TRIGGER stop_batch").unwrap();
    assert_eq!(
        invoke(&mut db, Purpose::Execute, selection).unwrap()["outcome"],
        "committed"
    );
    assert_eq!(batch_counts(&db), (3, 1, 3));
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}

#[test]
fn draft_checkpoint_stale_scope_and_ambiguous_matches_fail_closed() {
    let (mut db, work, mut draft) = setup();
    draft.items.truncate(1);
    let plan = preview(&db, PROJECT, draft.clone()).unwrap();
    let mut selection = Selection {
        plan,
        selected_command_ids: vec![draft.items[0].command_id.clone()],
    };
    let fragment = selection.plan.draft.items[0].replace.clone();
    selection.plan.draft.items[0].replace = "替换已审阅内容".into();
    assert_eq!(
        invoke(&mut db, Purpose::Execute, selection.clone()).unwrap_err(),
        "BATCH_PREVIEW_MISMATCH"
    );
    selection.plan.draft.items[0].replace = fragment;
    checkpoints::stage(
        &mut db,
        PROJECT,
        ACTOR,
        save::Edit {
            document: &work.document_id,
            chapter: Some(&work.chapters[2].id),
            expected: work.revision,
            text: "第三章有未处理草稿",
            command: &id(),
        },
    )
    .unwrap();
    assert_eq!(
        invoke(&mut db, Purpose::Execute, selection.clone()).unwrap_err(),
        DRAFT_PENDING
    );
    assert_eq!(
        checkpoints::pending(&db, PROJECT, ACTOR, &work).unwrap()[0].text,
        "第三章有未处理草稿"
    );
    save::save(
        &mut db,
        PROJECT,
        ACTOR,
        save::Edit {
            document: &work.document_id,
            chapter: Some(&work.chapters[2].id),
            expected: work.revision,
            text: "完成第三章",
            command: &id(),
        },
    )
    .unwrap();
    assert_eq!(
        invoke(&mut db, Purpose::Execute, selection).unwrap_err(),
        CONFLICT
    );
    assert_eq!(batch_counts(&db), (0, 0, 0));

    let other = id();
    db.execute(
        "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,'隔离项目乙',1,1)",
        [&other],
    )
    .unwrap();
    let other_work = save::create_work(&mut db, &other, ACTOR, "其他项目", &id()).unwrap();
    assert!(chapter_targets(&db, PROJECT, &other_work.document_id).is_err());
    let mut foreign = draft.clone();
    foreign.items[0].document_id = other_work.document_id;
    foreign.items[0].chapter_id = other_work.chapters[0].id.clone();
    assert!(preview(&db, PROJECT, foreign).is_err());
    let script =
        screenplay::create(&mut db, PROJECT, ACTOR, &work.id, "同作品剧本", &id()).unwrap();
    let mut lines = script.lines.clone();
    lines[0].text = "并存剧本的未提交草稿".into();
    creative_recovery::stage(
        &mut db,
        PROJECT,
        ACTOR,
        &creative_recovery::Stage {
            project_id: PROJECT.into(),
            command_id: id(),
            body: creative_recovery::Body::Screenplay {
                work_id: work.id.clone(),
                document_id: script.document_id.clone(),
                expected_revision: script.revision,
                lines,
            },
        },
    )
    .unwrap();
    let mut wrong = draft.clone();
    wrong.items[0].document_id = script.document_id.clone();
    wrong.items[0].expected_revision = script.revision;
    assert!(preview(&db, PROJECT, wrong).is_err());
    draft.items[0].expected_revision = work.revision + 1;
    let approved = preview(&db, PROJECT, draft.clone()).unwrap();
    let selection = Selection {
        plan: approved,
        selected_command_ids: vec![draft.items[0].command_id.clone()],
    };
    assert_eq!(
        invoke(&mut db, Purpose::Execute, selection.clone()).unwrap()["outcome"],
        "committed"
    );
    assert_eq!(
        creative_recovery::pending(&db, PROJECT, ACTOR).unwrap()[0].target_id,
        script.document_id
    );
    db.execute(
        "UPDATE documents SET status='archived' WHERE id=?1",
        [&work.document_id],
    )
    .unwrap();
    assert!(preview(&db, PROJECT, draft.clone()).is_err());
    assert!(chapter_targets(&db, PROJECT, &work.document_id).is_err());
    assert!(invoke(&mut db, Purpose::Recover, selection).is_err());

    let mut chapter = work.chapters[0].clone();
    chapter.text = "𠮷𠮷𠮷".into();
    draft.items[0].find = "𠮷𠮷".into();
    assert_eq!(
        patch(&chapter, &draft.items[0]).unwrap_err(),
        EXACT_MATCH_REQUIRED
    );
}

#[test]
fn independent_works_keep_separate_revision_chains_and_leave_untargeted_drafts_available() {
    let (mut db, first, mut draft) = setup();
    draft.items.truncate(1);
    let second = save::create_work(&mut db, PROJECT, ACTOR, "另一部小说", &id()).unwrap();
    let third = save::create_work(&mut db, PROJECT, ACTOR, "待恢复的作品", &id()).unwrap();
    let second_revision = save::save(
        &mut db,
        PROJECT,
        ACTOR,
        save::Edit {
            document: &second.document_id,
            chapter: Some(&second.chapters[0].id),
            expected: second.revision,
            text: "另有一只旧木船",
            command: &id(),
        },
    )
    .unwrap();
    checkpoints::stage(
        &mut db,
        PROJECT,
        ACTOR,
        save::Edit {
            document: &third.document_id,
            chapter: Some(&third.chapters[0].id),
            expected: third.revision,
            text: "独立的未保存草稿",
            command: &id(),
        },
    )
    .unwrap();
    draft.items.push(Edit {
        command_id: id(),
        document_id: second.document_id.clone(),
        chapter_id: second.chapters[0].id.clone(),
        expected_revision: second_revision,
        find: "旧木船".into(),
        replace: "新桨船".into(),
    });
    let selected_command_ids = draft
        .items
        .iter()
        .map(|item| item.command_id.clone())
        .collect();
    let plan = preview(&db, PROJECT, draft).unwrap();
    let reply = invoke(
        &mut db,
        Purpose::Execute,
        Selection {
            plan,
            selected_command_ids,
        },
    )
    .unwrap();
    assert_eq!(reply["outcome"], "committed");
    assert_eq!(
        manuscripts::get(&db, PROJECT, &first.document_id)
            .unwrap()
            .revision,
        first.revision + 1
    );
    let second = manuscripts::get(&db, PROJECT, &second.document_id).unwrap();
    assert_eq!(second.revision, second_revision + 1);
    assert_eq!(second.chapters[0].text, "另有一只新桨船");
    let pending = checkpoints::pending(&db, PROJECT, ACTOR, &third).unwrap();
    assert_eq!(pending[0].text, "独立的未保存草稿");
    assert!(pending[0].can_restore);
}

#[test]
fn same_work_prose_documents_commit_atomically_and_reopen_with_their_own_history_and_annotations() {
    use crate::annotations::{self, Action, ChangeRequest, Scope, Selection as AnchorTarget};
    let (mut seed, project) = crate::studio_tests::migrated_memory();
    let first = save::create_work(&mut seed, &project, ACTOR, "同一作品", &id()).unwrap();
    let [document, chapter, block] = [id(), id(), id()];
    seed.execute(
        "INSERT INTO documents(id,work_id,title,document_type,created_at,updated_at)
         VALUES(?1,?2,'对照文稿','novel',1,1)",
        rusqlite::params![document, first.id],
    )
    .unwrap();
    seed.execute(
        "INSERT INTO content_blocks(id,origin_document_id,owner_document_id,block_type,content_json,created_at,updated_at)
         VALUES(?1,?2,?2,'vss.plain_text.v1','{\"text\":\"\"}',1,1)",
        rusqlite::params![block, document],
    ).unwrap();
    seed.execute(
        "INSERT INTO document_items(id,document_id,item_type,standalone_content_block_id,created_at,updated_at)
         VALUES(?1,?2,'standalone_content',?3,1,1)",
        rusqlite::params![chapter, document, block],
    ).unwrap();

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("batch.sqlite");
    let mut db = Connection::open(&path).unwrap();
    {
        let copy = rusqlite::backup::Backup::new(&seed, &mut db).unwrap();
        assert_eq!(copy.step(-1).unwrap(), rusqlite::backup::StepResult::Done);
    }
    drop(seed);
    db.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON; PRAGMA trusted_schema=OFF;",
    )
    .unwrap();
    let original = ["🌊旧路尾声", "第二稿旧路"];
    let after_text = ["🌊新岸灯标尾声", "第二稿窄桥"];
    let docs = [&first.document_id, &document];
    let chapters = [&first.chapters[0].id, &chapter];
    for (index, text) in original.iter().enumerate() {
        assert_eq!(
            save::save(
                &mut db,
                &project,
                ACTOR,
                save::Edit {
                    document: docs[index],
                    chapter: Some(chapters[index]),
                    expected: 1,
                    text,
                    command: &id()
                },
            )
            .unwrap(),
            2
        );
    }
    let (primary_label, primary_chapter) =
        consent_target(&db, &project, docs[0], chapters[0]).unwrap();
    let (sibling_label, sibling_chapter) =
        consent_target(&db, &project, docs[1], chapters[1]).unwrap();
    assert_eq!(primary_label.work_id, sibling_label.work_id);
    assert_eq!(primary_label.title, "正文");
    assert_eq!(sibling_label.title, "对照文稿");
    assert_eq!(primary_chapter, sibling_chapter);
    assert!(consent_target(&db, &project, docs[0], chapters[1]).is_err());

    let note = annotations::change(
        &mut db,
        &project,
        ACTOR,
        ChangeRequest {
            work_id: first.id.clone(),
            document_id: first.document_id.clone(),
            expected_revision: 2,
            command_id: id(),
            action: Action::Create {
                kind: "author_note".into(),
                body: "校对末尾".into(),
                target: AnchorTarget {
                    chapter_id: first.chapters[0].id.clone(),
                    start: 4,
                    quote: "尾声".into(),
                },
            },
        },
    )
    .unwrap();
    let draft = Draft {
        project_id: project.clone(),
        batch_id: id(),
        items: docs
            .iter()
            .zip(chapters)
            .zip(["新岸灯标", "窄桥"])
            .map(|((doc, chapter), replace)| Edit {
                command_id: id(),
                document_id: (*doc).clone(),
                chapter_id: chapter.clone(),
                expected_revision: 2,
                find: "旧路".into(),
                replace: replace.into(),
            })
            .collect(),
    };
    let plan = preview(&db, &project, draft).unwrap();
    assert!(
        plan.snapshots
            .iter()
            .all(|snapshot| snapshot.work_id == first.id)
    );
    assert_ne!(plan.snapshots[0].block_id, plan.snapshots[1].block_id);
    let selection = Selection {
        selected_command_ids: plan
            .draft
            .items
            .iter()
            .map(|item| item.command_id.clone())
            .collect(),
        plan,
    };
    let lease = id();
    let approval = approve(
        &db,
        &lease,
        ACTOR,
        Purpose::Execute,
        selection.clone(),
        |_| true,
    )
    .unwrap();
    let applied = operate(&mut db, &project, &lease, ACTOR, Purpose::Execute, approval).unwrap();
    assert_eq!(applied["outcome"], "committed");
    assert_eq!(batch_counts(&db), (2, 1, 2));
    drop(db);
    let mut reopened = crate::studio_tests::connect(&path);
    for (index, doc) in docs.iter().enumerate() {
        let work = manuscripts::get(&reopened, &project, doc).unwrap();
        assert_eq!(work.id, first.id);
        assert_eq!(work.revision, 3);
        assert_eq!(work.chapters[0].text, after_text[index]);
        let history = history::list(&reopened, &project, doc, chapters[index]).unwrap();
        assert!(history.iter().any(|row| {
            history::preview(
                &reopened,
                &project,
                ACTOR,
                doc,
                chapters[index],
                &row.entry.id,
            )
            .is_ok_and(|body| body == original[index])
        }));
    }
    let rows = annotations::list(
        &reopened,
        &project,
        ACTOR,
        &Scope {
            work_id: first.id,
            document_id: first.document_id,
            expected_revision: 3,
        },
    )
    .unwrap();
    let anchor = serde_json::to_value(&rows[0]).unwrap();
    assert_eq!(anchor["id"], note.id);
    assert_eq!(anchor["quote"], "尾声");
    assert_eq!(anchor["start"], 6);

    let lease = id();
    let approval = approve(
        &reopened,
        &lease,
        ACTOR,
        Purpose::Recover,
        selection,
        |_| true,
    )
    .unwrap();
    let recovered = operate(
        &mut reopened,
        &project,
        &lease,
        ACTOR,
        Purpose::Recover,
        approval,
    )
    .unwrap();
    assert_eq!(recovered["outcome"], "replayed");
    for index in 0..2 {
        assert_eq!(
            recovered["receipts"][index]["resultJson"],
            applied["receipts"][index]["resultJson"]
        );
    }
    assert_eq!(batch_counts(&reopened), (2, 1, 2));
}

#[test]
fn diff_preflight_uses_actual_bytes_and_failed_item_without_reissuing_a_batch() {
    let (mut db, work) = fixture();
    let chapter = &work.chapters[0].id;
    let prefix = "隐".repeat(80);
    let text = format!("上一行\r{prefix}\t旧灯  末尾\r\n另一段不进入窗口");
    let revision = save::save(
        &mut db,
        PROJECT,
        ACTOR,
        save::Edit {
            document: &work.document_id,
            chapter: Some(chapter),
            expected: work.revision,
            text: &text,
            command: &id(),
        },
    )
    .unwrap();
    let draft = Draft {
        project_id: PROJECT.into(),
        batch_id: id(),
        items: vec![Edit {
            command_id: id(),
            document_id: work.document_id.clone(),
            chapter_id: chapter.clone(),
            expected_revision: revision,
            find: "旧灯".into(),
            replace: "新灯".into(),
        }],
    };
    let plan = preview(&db, PROJECT, draft.clone()).unwrap();
    let snap = &plan.snapshots[0];
    assert_eq!(snap.line, 2);
    let diff = snap.difference.as_ref().unwrap();
    assert_eq!(diff.original_line_ending, LineEnding::CrLf);
    assert!(diff.omitted_prefix);
    assert!(!diff.omitted_suffix);
    assert!(diff.before.ends_with("\t旧灯  末尾"));
    assert!(diff.after.ends_with("\t新灯  末尾"));
    assert!(!diff.before.contains(&prefix));
    assert!(!diff.before.contains("另一段不进入窗口"));
    let selected = |plan: Plan| Selection {
        selected_command_ids: vec![plan.draft.items[0].command_id.clone()],
        plan,
    };

    let mut forged = plan.clone();
    forged.snapshots[0]
        .difference
        .as_mut()
        .unwrap()
        .after
        .push_str("伪造差异");
    forged.fingerprint = plan_fingerprint(&forged.draft, &forged.snapshots).unwrap();
    let denied = intent(&db, PROJECT, ACTOR, Purpose::Execute, &selected(forged));
    let Err(failure) = denied else {
        panic!("unverified diff received consent")
    };
    assert_eq!(failure.code, CONFLICT);
    let failed = failure.item.unwrap();
    assert_eq!(failed.index, 0);
    assert_eq!(failed.document_id, work.document_id);
    assert_eq!(failed.chapter_id, *chapter);

    // A plan saved by an older binary has neither the diff nor the corrected
    // lone-CR line number. Its original fingerprint and receipt stay valid.
    let baseline = manuscripts::get(&db, PROJECT, &work.document_id).unwrap();
    let snapshots = vec![snapshot(&baseline, &draft.items[0], false).unwrap()];
    assert_eq!(snapshots[0].line, 1);
    let fingerprint = plan_fingerprint(&draft, &snapshots).unwrap();
    let old = selected(Plan {
        draft,
        snapshots,
        fingerprint,
    });
    let Intent::Change(approval) = intent(&db, PROJECT, ACTOR, Purpose::Execute, &old).unwrap()
    else {
        panic!("uncommitted legacy plan must have a current diff")
    };
    assert_eq!(approval[0].line, 2);
    assert_eq!(approval[0].difference, *diff);
    assert_eq!(
        invoke(&mut db, Purpose::Execute, old.clone()).unwrap()["outcome"],
        "committed"
    );
    assert!(matches!(
        intent(&db, PROJECT, ACTOR, Purpose::Execute, &old).unwrap(),
        Intent::Receipt
    ));
    assert_eq!(
        invoke(&mut db, Purpose::Recover, old).unwrap()["outcome"],
        "replayed"
    );
    let after = manuscripts::get(&db, PROJECT, &work.document_id).unwrap();
    assert_eq!(after.chapters[0].text, text.replace("旧灯", "新灯"));
    assert_eq!(batch_counts(&db), (1, 1, 1));
}

#[path = "revert_tests.rs"]
mod revert_tests;

#[test]
fn receipt_consent_cannot_fall_through_to_a_forward_batch_if_the_group_disappears() {
    let (mut db, original, draft) = setup();
    let selection = Selection {
        selected_command_ids: vec![draft.items[0].command_id.clone()],
        plan: preview(&db, PROJECT, draft).unwrap(),
    };
    let lease = id();
    let grant = approve_presented(
        &lease,
        ACTOR,
        Purpose::Execute,
        selection,
        Intent::Receipt,
        |_, intent| matches!(intent, Intent::Receipt),
    )
    .unwrap();
    assert_eq!(
        operate(&mut db, PROJECT, &lease, ACTOR, Purpose::Execute, grant).unwrap_err(),
        DENIED
    );
    assert_eq!(batch_counts(&db), (0, 0, 0));
    assert_eq!(
        manuscripts::get(&db, PROJECT, &original.document_id)
            .unwrap()
            .chapters,
        original.chapters
    );
}

#[test]
fn changed_consent_metadata_before_forward_commit_requires_fresh_review() {
    let (mut db, original, draft) = setup();
    let selection = Selection {
        selected_command_ids: vec![draft.items[0].command_id.clone()],
        plan: preview(&db, PROJECT, draft).unwrap(),
    };
    let lease = id();
    let grant = approve(&db, &lease, ACTOR, Purpose::Execute, selection, |_| true).unwrap();
    // A document title is shown in native confirmation but is not part of
    // the historical chapter preview. Keep this an out-of-band fixture.
    assert_eq!(
        db.execute(
            "UPDATE documents SET title='不同的文稿标题' WHERE id=?1",
            [&original.document_id]
        )
        .unwrap(),
        1
    );
    assert_eq!(
        operate(&mut db, PROJECT, &lease, ACTOR, Purpose::Execute, grant).unwrap_err(),
        CONFLICT
    );
    assert_eq!(batch_counts(&db), (0, 0, 0));
    assert_eq!(
        manuscripts::get(&db, PROJECT, &original.document_id)
            .unwrap()
            .chapters,
        original.chapters
    );
}

#[test]
fn author_activity_skips_verified_system_edits_but_rejects_bad_batch_digests() {
    let (mut db, original, draft) = setup();
    let ids = draft
        .items
        .iter()
        .map(|e| e.command_id.clone())
        .collect::<Vec<_>>();
    let selection = Selection {
        selected_command_ids: ids.clone(),
        plan: preview(&db, PROJECT, draft).unwrap(),
    };
    invoke(&mut db, Purpose::Execute, selection).unwrap();
    let work = manuscripts::get(&db, PROJECT, &original.document_id).unwrap();
    let query = crate::writing_activity::ActivityQuery {
        project_id: PROJECT.into(),
        work_id: work.id.clone(),
        document_id: work.document_id.clone(),
        expected_revision: work.revision,
        session_start_revision: Some(1),
        day_start: 0,
        day_end: 1,
    };
    let check = || history::events::activity(&db, PROJECT, ACTOR, work.clone(), &query);
    let authors = check().unwrap();
    assert_eq!(authors.len(), 3);
    assert!(
        authors
            .iter()
            .all(|op| op.source == "user" && !ids.contains(&op.command_id))
    );
    // Never disable the immutable-receipt trigger, even in this fixture.
    let (receipt,transaction,digest,forward,inverse):(String,String,String,String,String)=db.query_row(
        "SELECT r.result_json,r.transaction_id,r.request_hash,o.operation_data_json,o.inverse_data_json
         FROM command_receipts r JOIN edit_operations o ON o.id=r.operation_id WHERE r.command_id=?1",
        [&ids[1]],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?))
    ).unwrap();
    let parse = |wire: &str| serde_json::from_str::<Value>(wire).unwrap();
    let (sealed, forward, inverse) = (parse(&receipt), parse(&forward), parse(&inverse));
    let span: EditSpan = serde_json::from_value(sealed["editSpan"].clone()).unwrap();
    let check_digest = |digest: &str| {
        span.verify(
            &db,
            AppliedBatch {
                project: PROJECT,
                transaction: &transaction,
                digest,
                sealed: &sealed,
                after: &work.chapters[1].text,
                delta: (
                    forward["offset_bytes"].as_u64().unwrap() as usize,
                    inverse["insert"].as_str().unwrap(),
                    forward["insert"].as_str().unwrap(),
                ),
            },
        )
    };
    check_digest(&digest).unwrap();
    assert_eq!(check_digest(&"0".repeat(64)).unwrap_err(), INVALID_HISTORY);
    assert!(
        db.execute(
            "UPDATE command_receipts SET request_hash=?1 WHERE command_id=?2",
            rusqlite::params!["0".repeat(64), ids[1]]
        )
        .is_err()
    );
    assert_eq!(check().unwrap().len(), 3);
}
