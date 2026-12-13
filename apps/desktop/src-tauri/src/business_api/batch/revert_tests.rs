use super::*;
use crate::business_api::{self, Call};
use revert::Request;

fn propose(db: &Connection, draft: Draft) -> Selection {
    let selected_command_ids = draft
        .items
        .iter()
        .rev()
        .map(|e| e.command_id.clone())
        .collect();
    Selection {
        plan: preview(db, PROJECT, draft).unwrap(),
        selected_command_ids,
    }
}
fn apply(db: &mut Connection, draft: Draft) -> Request {
    let selection = propose(db, draft);
    let before = revert::review(db, PROJECT, ACTOR, &selection).unwrap();
    assert_eq!(before["outcome"], "notCommitted");
    assert_eq!(before["canRevert"], false);
    assert_eq!(before["reviewFingerprint"], Value::Null);
    invoke(db, Purpose::Execute, selection.clone()).unwrap();
    let report = revert::review(db, PROJECT, ACTOR, &selection).unwrap();
    assert_eq!(report["canRevert"], true);
    assert!(!report.to_string().contains("岸"));
    Request {
        command_ids: selection
            .selected_command_ids
            .iter()
            .map(|_| id())
            .collect(),
        batch_id: id(),
        review_fingerprint: report["reviewFingerprint"].as_str().unwrap().to_owned(),
        selection,
    }
}
fn approve_request(
    db: &Connection,
    purpose: Purpose,
    r: &Request,
    lease: &str,
) -> Result<revert::Approval, Failure> {
    let intent = revert::intent(db, PROJECT, ACTOR, purpose, r.clone())?;
    Ok(revert::approve(intent, lease, |_, _| true)?)
}
fn run(db: &mut Connection, purpose: Purpose, r: &Request) -> Result<Value, String> {
    let lease = id();
    let grant = approve_request(db, purpose, r, &lease).map_err(|f| f.code)?;
    revert::operate(db, PROJECT, &lease, ACTOR, purpose, grant).map_err(|f| f.code)
}

#[test]
fn revert_repeated_empty_and_unicode_by_exact_receipt_offset_and_replay_after_later_edits() {
    let (mut db, before, mut draft) = setup();
    draft.items[0].replace = "第一章".into();
    draft.items[1].replace = String::new();
    let mut request = apply(&mut db, draft);
    let document = &before.document_id;
    let after = manuscripts::get(&db, PROJECT, document).unwrap();
    assert_eq!(after.chapters[0].text, "第一章 第一章。\n下一行。");
    assert_eq!(after.chapters[1].text, "第二章 。");
    let report = revert::review(&db, PROJECT, ACTOR, &request.selection).unwrap();
    assert!(report["items"].as_array().unwrap().iter().all(|item|item["expectedHeadRevision"]==after.revision&&item["status"]=="ready"));
    assert_eq!(
        run(&mut db, Purpose::Recover, &request).unwrap()["outcome"],
        "notCommitted"
    );
    let intent = revert::intent(&db, PROJECT, ACTOR, Purpose::Execute, request.clone()).unwrap();
    let lease = id();
    let grant = revert::approve(intent, &lease, |_, items| {
        let rows = items.unwrap();
        assert_eq!(rows[1].edit.find, "");
        assert_eq!(rows[1].details.difference.after, "第二章 旧纸船。");
        assert_eq!(rows[0].proof.offset_bytes, "第一章 ".len());
        rows.len() == 3
    })
    .unwrap();
    let first = revert::operate(&mut db, PROJECT, &lease, ACTOR, Purpose::Execute, grant).unwrap();
    assert_eq!(first["outcome"], "committed");
    assert_eq!(batch_counts(&db), (6, 2, 6));
    let restored = manuscripts::get(&db, PROJECT, document).unwrap();
    assert_eq!(restored.revision, after.revision + 3);
    for (i, chapter) in before.chapters.iter().enumerate() {
        assert_eq!(chapter.text, restored.chapters[i].text);
        assert_eq!(
            chapter.block_revision + 2,
            restored.chapters[i].block_revision
        );
        let result: Value =
            serde_json::from_str(first["receipts"][i]["resultJson"].as_str().unwrap()).unwrap();
        assert_eq!(
            result["batch"]["reverts_batch_id"],
            request.selection.plan.draft.batch_id
        );
        assert_eq!(result["command_id"], request.command_ids[i]);
        let rows = history::list(&db, PROJECT, document, &chapter.id).unwrap();
        for (name, expect) in [
            ("Codex 批量修改", &after.chapters[i].text),
            ("Codex 批量撤销", &chapter.text),
        ] {
            let row = rows.iter().find(|r| r.entry.name == name).unwrap();
            assert_eq!(
                &history::preview(&db, PROJECT, ACTOR, document, &chapter.id, &row.entry.id)
                    .unwrap(),
                expect
            )
        }
    }
    save::save(
        &mut db,
        PROJECT,
        ACTOR,
        save::Edit {
            document,
            chapter: Some(&before.chapters[0].id),
            expected: restored.revision,
            text: "撤销之后的新稿。",
            command: &id(),
        },
    )
    .unwrap();
    request.selection.selected_command_ids.reverse();
    for purpose in [Purpose::Recover, Purpose::Execute] {
        let replay = run(&mut db, purpose, &request).unwrap();
        assert_eq!(replay["outcome"], "replayed");
        assert_eq!(
            replay["receipts"][0]["resultJson"],
            first["receipts"][0]["resultJson"]
        )
    }
    assert_eq!(
        invoke(&mut db, Purpose::Execute, request.selection.clone()).unwrap()["outcome"],
        "replayed"
    );
    assert_eq!(
        manuscripts::get(&db, PROJECT, document).unwrap().chapters[0].text,
        "撤销之后的新稿。"
    );
    assert_eq!(batch_counts(&db), (6, 2, 6));
}

#[test]
fn missing_or_invalid_grant_and_second_receipt_failure_leave_every_item_untouched() {
    let (mut db, before, draft) = setup();
    let r = apply(&mut db, draft);
    let after = manuscripts::get(&db, PROJECT, &before.document_id).unwrap();
    let intent = revert::intent(&db, PROJECT, ACTOR, Purpose::Execute, r.clone()).unwrap();
    let lease = id();
    assert!(matches!(revert::approve(intent,&lease,|_,_|false),Err(code) if code==DENIED));
    for (purpose, caller, received) in [
        (Purpose::Recover, ACTOR.to_owned(), lease.clone()),
        (Purpose::Execute, id(), lease.clone()),
        (Purpose::Execute, ACTOR.into(), id()),
    ] {
        let approval = approve_request(&db, purpose, &r, &lease).unwrap();
        assert_eq!(
            revert::operate(
                &mut db,
                PROJECT,
                &received,
                &caller,
                Purpose::Execute,
                approval
            )
            .unwrap_err()
            .code,
            DENIED
        )
    }
    db.execute_batch(&format!("CREATE TEMP TRIGGER fail_second BEFORE INSERT ON command_receipts WHEN NEW.command_id='{}' BEGIN SELECT RAISE(ABORT,'late receipt failure'); END;",r.command_ids[1])).unwrap();
    assert_eq!(
        run(&mut db, Purpose::Execute, &r).unwrap_err(),
        "MIGRATION_SQL_FAILED"
    );
    assert_eq!(
        manuscripts::get(&db, PROJECT, &before.document_id)
            .unwrap()
            .chapters,
        after.chapters
    );
    assert_eq!(batch_counts(&db), (3, 1, 3));
    assert_eq!(
        run(&mut db, Purpose::Recover, &r).unwrap()["outcome"],
        "notCommitted"
    );
    db.execute_batch("DROP TRIGGER fail_second").unwrap();
    assert_eq!(
        run(&mut db, Purpose::Execute, &r).unwrap()["outcome"],
        "committed"
    );
}

#[test]
fn sibling_draft_or_changed_head_after_consent_blocks_the_entire_reversal() {
    for draft_instead in [true, false] {
        let (mut db, before, mut draft) = setup();
        draft.items.truncate(2);
        let r = apply(&mut db, draft);
        let lease = id();
        let approval = approve_request(&db, Purpose::Execute, &r, &lease).unwrap();
        let now = manuscripts::get(&db, PROJECT, &before.document_id).unwrap();
        let key = id();
        let edit = save::Edit {
            document: &now.document_id,
            chapter: Some(&now.chapters[2].id),
            expected: now.revision,
            text: "相邻章节的新内容。",
            command: &key,
        };
        if draft_instead {
            checkpoints::stage(&mut db, PROJECT, ACTOR, edit).unwrap();
        } else {
            save::save(&mut db, PROJECT, ACTOR, edit).unwrap();
        }
        let report = revert::review(&db, PROJECT, ACTOR, &r.selection).unwrap();
        assert_eq!(report["canRevert"], false);
        assert_eq!(report["reviewFingerprint"], Value::Null);
        assert_eq!(report["items"][0]["matchesResult"], true);
        assert_eq!(
            report["items"][0]["status"],
            if draft_instead {
                "pendingDraft"
            } else {
                "revisionChanged"
            }
        );
        assert_eq!(
            revert::operate(&mut db, PROJECT, &lease, ACTOR, Purpose::Execute, approval)
                .unwrap_err()
                .code,
            if draft_instead {
                DRAFT_PENDING
            } else {
                CONFLICT
            }
        );
        let actual = manuscripts::get(&db, PROJECT, &before.document_id).unwrap();
        assert_eq!(actual.chapters[..2], now.chapters[..2]);
        assert_eq!(batch_counts(&db), (2, 1, 2))
    }
}

#[test]
fn two_works_are_restored_in_one_transaction_without_inheriting_each_others_heads() {
    let (mut db, first, mut draft) = setup();
    let second = save::create_work(&mut db, PROJECT, ACTOR, "异乡", &id()).unwrap();
    let other = &second.document_id;
    let expected = save::save(
        &mut db,
        PROJECT,
        ACTOR,
        save::Edit {
            document: other,
            chapter: Some(&second.chapters[0].id),
            text: "纸船\r\n浮过长街。",
            expected: second.revision,
            command: &id(),
        },
    )
    .unwrap();
    draft.items.insert(
        1,
        Edit {
            command_id: id(),
            document_id: other.clone(),
            chapter_id: second.chapters[0].id.clone(),
            expected_revision: expected,
            find: "纸船".into(),
            replace: "木船".into(),
        },
    );
    let r = apply(&mut db, draft);
    let result = run(&mut db, Purpose::Execute, &r).unwrap();
    assert_eq!(result["receipts"].as_array().unwrap().len(), 4);
    assert_eq!(batch_counts(&db), (8, 2, 8));
    let current = manuscripts::get(&db, PROJECT, other).unwrap();
    assert_eq!(current.revision, expected + 2);
    assert_eq!(current.chapters[0].text, "纸船\r\n浮过长街。");
    let original = manuscripts::get(&db, PROJECT, &first.document_id).unwrap();
    assert_eq!(original.revision, first.revision + 6);
    assert_eq!(original.chapters[0].text, first.chapters[0].text);
}

#[test]
fn invalid_ids_retained_ownership_and_raw_request_contract() {
    let (mut db, _, draft) = setup();
    let r = apply(&mut db, draft);
    let encode = |command: Value| {
        serde_json::to_vec(
            &json!({"schemaVersion":1,"environmentId":"development","command":command}),
        )
        .unwrap()
    };
    assert!(matches!(
        business_api::parse(&encode(
            json!({"type":"batchReview","selection":r.selection})
        )),
        Ok(Call::BatchReview { .. })
    ));
    for kind in ["batchRevert", "batchRecoverRevert"] {
        let mut data = json!({"type":kind,"request":r});
        assert!(business_api::parse(&encode(data.clone())).is_ok());
        data["request"]["actorId"] = json!(ACTOR);
        assert!(business_api::parse(&encode(data)).is_err());
    }
    let mut damaged = r.clone();
    damaged.command_ids[1] = damaged.command_ids[0].clone();
    assert_eq!(
        run(&mut db, Purpose::Execute, &damaged).unwrap_err(),
        INVALID
    );
    damaged = r.clone();
    damaged.command_ids[0] = r.selection.selected_command_ids[2].clone();
    assert_eq!(
        run(&mut db, Purpose::Execute, &damaged).unwrap_err(),
        INVALID
    );
    damaged = r.clone();
    damaged.review_fingerprint = "a".repeat(64);
    assert_eq!(
        run(&mut db, Purpose::Execute, &damaged).unwrap_err(),
        "BATCH_PREVIEW_MISMATCH"
    );
    damaged = r.clone();
    damaged.selection.plan.snapshots[0].offset_bytes += 1;
    assert!(run(&mut db, Purpose::Execute, &damaged).is_err());
    assert!(revert::review(&db, PROJECT, &id(), &r.selection).is_err());
    assert!(revert::review(&db, &id(), ACTOR, &r.selection).is_err());
    assert_eq!(batch_counts(&db), (3, 1, 3))
}

#[test]
#[ignore = "driven by tests/studio-batch-revert.mjs on a synthetic project"]
fn chapter_reversal_history() {
    use crate::{asset_library::fixture::Picker, studio_tests};
    use std::cell::RefCell;
    let undo = RefCell::new(None);
    let original = "合成字稿。灯塔亮了。𠮷\n下文保留。";
    studio_tests::run_chromium_transport(
        Picker::default(),
        |db, project, actor, work| {
            let document = &work.document_id;
            let chapter = &work.chapters[0].id;
            let revision = save::save(
                db,
                project,
                actor,
                save::Edit {
                    document,
                    chapter: Some(chapter),
                    expected: work.revision,
                    text: original,
                    command: &id(),
                },
            )
            .unwrap();
            let draft = Draft {
                project_id: project.into(),
                batch_id: id(),
                items: vec![Edit {
                    command_id: id(),
                    document_id: document.clone(),
                    chapter_id: chapter.clone(),
                    expected_revision: revision,
                    find: "灯塔亮了".into(),
                    replace: "合成字稿".into(),
                }],
            };
            let selection = Selection {
                selected_command_ids: vec![draft.items[0].command_id.clone()],
                plan: preview(db, project, draft).unwrap(),
            };
            let lease = id();
            let stage = approve(
                db,
                &lease,
                actor,
                Purpose::Execute,
                selection.clone(),
                |_| true,
            )
            .unwrap();
            operate(db, project, &lease, actor, Purpose::Execute, stage).unwrap();
            let Call::BatchReview{selection}=business_api::parse(&serde_json::to_vec(&json!({
            "schemaVersion":1,"environmentId":"development","command":{"type":"batchReview","selection":selection}
        })).unwrap()).unwrap() else{unreachable!()};
            let report = revert::review(db, project, actor, &selection).unwrap();
            let Call::BatchRevert{request}=business_api::parse(&serde_json::to_vec(&json!({
            "schemaVersion":1,"environmentId":"development","command":{"type":"batchRevert","request":{
                "selection":selection,"reviewFingerprint":report["reviewFingerprint"],"batchId":id(),"commandIds":[id()]}}
        })).unwrap()).unwrap() else{unreachable!()};
            let intent =
                revert::intent(db, project, actor, Purpose::Execute, request.clone()).unwrap();
            let grant = revert::approve(intent, &lease, |_, items| {
                items.is_some_and(|items| items.len() == 1)
            })
            .unwrap();
            let committed =
                revert::operate(db, project, &lease, actor, Purpose::Execute, grant).unwrap();
            assert_eq!(committed["outcome"], "committed");
            *undo.borrow_mut() = Some((request, committed));
        },
        |path, project, actor, first| {
            let mut db = studio_tests::connect(path);
            let (request, expected) = undo.borrow_mut().take().unwrap();
            let lease = id();
            let intent = revert::intent(&db, project, actor, Purpose::Recover, request).unwrap();
            let grant = revert::approve(intent, &lease, |_, items| items.is_none()).unwrap();
            let replay =
                revert::operate(&mut db, project, &lease, actor, Purpose::Recover, grant).unwrap();
            assert_eq!(
                expected["receipts"][0]["resultJson"],
                replay["receipts"][0]["resultJson"]
            );
            assert_eq!(batch_counts(&db), (2, 2, 2));
            let work = manuscripts::get(&db, project, &first.document_id).unwrap();
            assert_eq!(work.chapters[0].text, format!("{original}新写的一句。"))
        },
    )
}

#[test]
fn a_different_title_after_consent_is_not_the_approved_description() {
    let (mut db, first, draft) = setup();
    let r = apply(&mut db, draft);
    let lease = id();
    let granted = approve_request(&db, Purpose::Execute, &r, &lease).unwrap();
    // Inject an out-of-band change in this isolated in-memory test.
    assert_eq!(
        db.execute(
            "UPDATE works SET name=?1 WHERE id=?2",
            ["改过标题的作品", &first.id]
        )
        .unwrap(),
        1
    );
    assert_eq!(
        revert::operate(&mut db, PROJECT, &lease, ACTOR, Purpose::Execute, granted)
            .unwrap_err()
            .code,
        CONFLICT
    );
    assert_eq!(batch_counts(&db), (3, 1, 3));
}

#[path = "activity_fixture.rs"]
mod activity_fixture;

#[test]
#[ignore = "driven by tests/studio-batch-activity.mjs on a synthetic project"]
fn batch_activity_forward() {
    activity_fixture::serve(false);
}

#[test]
#[ignore = "driven by tests/studio-batch-activity.mjs on a synthetic project"]
fn batch_activity_reversed() {
    activity_fixture::serve(true);
}
