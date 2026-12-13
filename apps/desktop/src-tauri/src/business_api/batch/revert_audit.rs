//! Independent reversal checks using only synthetic project databases.
use super::*;
use crate::{
    annotations::{self, Action, ChangeRequest, Scope, Selection as AnchorTarget},
    business_api::tests::{ACTOR, PROJECT, fixture},
    studio_tests,
};
use rusqlite::params;

fn id() -> String {
    ids::new_id().unwrap()
}

fn write(
    db: &mut Connection,
    project: &str,
    work: &manuscripts::Work,
    text: &str,
) -> manuscripts::Work {
    save::save(
        db,
        project,
        ACTOR,
        save::Edit {
            document: &work.document_id,
            chapter: Some(&work.chapters[0].id),
            expected: work.revision,
            text,
            command: &id(),
        },
    )
    .unwrap();
    manuscripts::get(db, project, &work.document_id).unwrap()
}

fn select<'a>(
    db: &Connection,
    project: &str,
    replacements: impl IntoIterator<Item = (&'a manuscripts::Work, &'a str, &'a str)>,
) -> Selection {
    let items: Vec<_> = replacements
        .into_iter()
        .map(|(work, find, replace)| Edit {
            command_id: id(),
            document_id: work.document_id.clone(),
            chapter_id: work.chapters[0].id.clone(),
            expected_revision: work.revision,
            find: find.into(),
            replace: replace.into(),
        })
        .collect();
    Selection {
        selected_command_ids: items
            .iter()
            .rev()
            .map(|edit| edit.command_id.clone())
            .collect(),
        plan: preview(
            db,
            project,
            Draft {
                project_id: project.into(),
                batch_id: id(),
                items,
            },
        )
        .unwrap(),
    }
}

fn apply(db: &mut Connection, project: &str, selection: Selection) -> Request {
    let lease = id();
    let original = super::super::approve(
        db,
        &lease,
        ACTOR,
        Purpose::Execute,
        selection.clone(),
        |_| true,
    )
    .unwrap();
    let committed =
        super::super::operate(db, project, &lease, ACTOR, Purpose::Execute, original).unwrap();
    assert_eq!(committed["outcome"], "committed");
    let checked = review(db, project, ACTOR, &selection).unwrap();
    assert_eq!(checked["canRevert"], true);
    Request {
        batch_id: id(),
        command_ids: selection
            .selected_command_ids
            .iter()
            .map(|_| id())
            .collect(),
        review_fingerprint: checked["reviewFingerprint"].as_str().unwrap().into(),
        selection,
    }
}

fn approve_for(db: &Connection, purpose: Purpose, request: &Request, lease: &str) -> Approval {
    approve(
        intent(db, PROJECT, ACTOR, purpose, request.clone()).unwrap(),
        lease,
        |_, _| true,
    )
    .unwrap()
}

fn current(db: &Connection, work: &manuscripts::Work) -> Value {
    json!(manuscripts::get(db, PROJECT, &work.document_id).unwrap())
}

fn storage_counts(db: &Connection) -> (i64, i64, i64, i64) {
    db.query_row(
        "SELECT (SELECT count(*) FROM command_receipts), (SELECT count(*) FROM edit_operations),
                (SELECT count(*) FROM edit_sessions), (SELECT count(*) FROM revisions)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )
    .unwrap()
}

fn stored_receipt_and_operations(db: &Connection, command: &str) -> [Value; 3] {
    let raw: [String; 3] = db
        .query_row(
            "SELECT r.result_json,o.operation_data_json,o.inverse_data_json FROM command_receipts r
         JOIN edit_operations o ON o.id=r.operation_id AND o.project_id=r.project_id
            AND o.environment_id=r.environment_id AND o.transaction_id=r.transaction_id
            AND o.command_id=r.command_id AND o.session_id=r.session_id
         WHERE r.command_id=?1",
            [command],
            |row| Ok([row.get(0)?, row.get(1)?, row.get(2)?]),
        )
        .unwrap();
    raw.map(|value| serde_json::from_str(&value).unwrap())
}

fn span(offset: usize, removed: &str, inserted: &str) -> Value {
    json!({
        "offsetBytes":offset,"deleteBytes":removed.len(),"insertBytes":inserted.len(),
        "removedSha256":hash_bytes(removed.as_bytes()),"insertedSha256":hash_bytes(inserted.as_bytes())
    })
}

// Replace the proof on the private test fixture, keeping the links, source
// actor, transaction and body hashes intact to isolate span verification.
fn replace_stored_span_fixture(db: &Connection, command: &str, rows: &[Value; 3]) {
    assert_eq!(
        db.execute(
            "UPDATE command_receipts SET result_json=?1 WHERE command_id=?2",
            params![rows[0].to_string(), command],
        )
        .unwrap(),
        1
    );
    assert_eq!(db.execute(
        "UPDATE edit_operations SET operation_data_json=?1,inverse_data_json=?2 WHERE command_id=?3",
        params![rows[1].to_string(), rows[2].to_string(), command],
    ).unwrap(), 1);
}

fn two_works() -> (Connection, manuscripts::Work, manuscripts::Work, Request) {
    let (mut db, first) = fixture();
    let second = save::create_work(&mut db, PROJECT, ACTOR, "另一部合成作品", &id()).unwrap();
    let first = write(&mut db, PROJECT, &first, "甲\r\n第一份灯稿。");
    let second = write(&mut db, PROJECT, &second, "乙\r第二份灯稿。\t ");
    let selection = select(
        &db,
        PROJECT,
        [(&first, "灯稿", "灯景"), (&second, "灯稿", "星景")],
    );
    let request = apply(&mut db, PROJECT, selection);
    (db, first, second, request)
}

#[test]
fn preview_and_body_restore_keep_the_anchor_on_the_surviving_occurrence() {
    let (mut db, project) = studio_tests::migrated_memory();
    let work = save::create_work(&mut db, &project, ACTOR, "合成锚点", &id()).unwrap();
    let original = "🌊归🌊\r\n 尾\t ";
    let after = "🌊\r\n 尾\t ";
    let work = write(&mut db, &project, &work, original);
    let note = annotations::change(
        &mut db,
        &project,
        ACTOR,
        ChangeRequest {
            work_id: work.id.clone(),
            document_id: work.document_id.clone(),
            expected_revision: work.revision,
            command_id: id(),
            action: Action::Create {
                kind: "author_note".into(),
                body: "保留第二处海浪的批注".into(),
                target: AnchorTarget {
                    chapter_id: work.chapters[0].id.clone(),
                    start: 3,
                    quote: "🌊".into(),
                },
            },
        },
    )
    .unwrap();
    let anchor = |db: &Connection, revision| {
        let rows = annotations::list(
            db,
            &project,
            ACTOR,
            &Scope {
                work_id: work.id.clone(),
                document_id: work.document_id.clone(),
                expected_revision: revision,
            },
        )
        .unwrap();
        assert_eq!(rows.len(), 1);
        let row = json!(rows[0]);
        assert_eq!(row["id"], note.id);
        row["start"].clone()
    };
    assert_eq!(anchor(&db, work.revision), 3);
    let selection = select(&db, &project, [(&work, "🌊归", "")]);
    let request = apply(&mut db, &project, selection);
    let forward = manuscripts::get(&db, &project, &work.document_id).unwrap();
    assert_eq!(forward.chapters[0].text.as_bytes(), after.as_bytes());
    assert_eq!(anchor(&db, forward.revision), 0);

    let lease = id();
    let undo_command = request.command_ids[0].clone();
    let grant = approve(
        intent(&db, &project, ACTOR, Purpose::Execute, request).unwrap(),
        &lease,
        |_, rows| {
            let [item] = rows.unwrap() else {
                panic!("expected one inverse change");
            };
            assert_eq!(item.proof.offset_bytes, 0);
            assert_eq!(item.proof.before_sha256, hash_bytes(after.as_bytes()));
            assert_eq!(item.proof.after_sha256, hash_bytes(original.as_bytes()));
            assert_eq!(item.edit.find, "");
            assert_eq!(item.edit.replace, "🌊归");
            assert_eq!(item.details.difference.before, "🌊");
            assert_eq!(item.details.difference.after, "🌊归🌊");
            assert_eq!(
                item.details.difference.original_line_ending,
                LineEnding::CrLf
            );
            true
        },
    )
    .unwrap();
    let outcome = operate(&mut db, &project, &lease, ACTOR, Purpose::Execute, grant).unwrap();
    assert_eq!(outcome["outcome"], "committed");
    let restored = manuscripts::get(&db, &project, &work.document_id).unwrap();
    assert_eq!(restored.chapters[0].text.as_bytes(), original.as_bytes());
    assert_eq!(
        anchor(&db, restored.revision),
        3,
        "the surviving trailing occurrence owns the anchor"
    );
    let [receipt, record, inverse] = stored_receipt_and_operations(&db, &undo_command);
    assert_eq!(receipt["editSpan"], span(0, "", "🌊归"));
    assert_eq!(record["editSpan"], receipt["editSpan"]);
    assert_eq!(inverse["editSpan"], span(0, "🌊归", ""));
}

#[test]
fn approval_preserves_the_position_between_joined_crlf_bytes() {
    let (mut db, work) = fixture();
    let original = "甲\rX\n乙";
    let joined = "甲\r\n乙";
    let work = write(&mut db, PROJECT, &work, original);
    let selection = select(&db, PROJECT, [(&work, "X", "")]);
    let super::super::Intent::Change(details) =
        super::super::intent(&db, PROJECT, ACTOR, Purpose::Execute, &selection).unwrap()
    else {
        panic!("expected one original change");
    };
    let [detail] = details.as_slice() else {
        panic!("expected one original preview");
    };
    assert_eq!(detail.boundary, Some(LineBoundary::Join));
    assert_eq!(detail.line, 2);
    assert_eq!(detail.difference.before, "X");
    assert_eq!(detail.difference.after, "");
    let request = apply(&mut db, PROJECT, selection);
    let after = manuscripts::get(&db, PROJECT, &work.document_id).unwrap();
    assert_eq!(after.chapters[0].text.as_bytes(), joined.as_bytes());
    let offset = "甲\r".len();
    let lease = id();
    let grant = approve(
        intent(&db, PROJECT, ACTOR, Purpose::Execute, request).unwrap(),
        &lease,
        |_, rows| {
            let [item] = rows.unwrap() else {
                panic!("expected one inverse change");
            };
            assert_eq!(item.proof.offset_bytes, offset);
            assert_eq!(item.proof.before_sha256, hash_bytes(joined.as_bytes()));
            assert_eq!(item.proof.after_sha256, hash_bytes(original.as_bytes()));
            assert_eq!(item.edit.find, "");
            assert_eq!(item.edit.replace, "X");
            assert_eq!(item.details.boundary, Some(LineBoundary::Split));
            assert_eq!(item.details.line, 1);
            assert_eq!(&joined.as_bytes()[offset - 1..offset + 1], b"\r\n");
            true
        },
    )
    .unwrap();
    let result = operate(&mut db, PROJECT, &lease, ACTOR, Purpose::Execute, grant).unwrap();
    assert_eq!(result["outcome"], "committed");
    let restored = manuscripts::get(&db, PROJECT, &work.document_id).unwrap();
    assert_eq!(restored.chapters[0].text.as_bytes(), original.as_bytes());
}

#[test]
fn replaced_authorization_and_reassigned_command_keys_do_not_expose_or_replay_receipts() {
    let (mut db, first, second, request) = two_works();
    let before = [current(&db, &first), current(&db, &second)];
    let counts = storage_counts(&db);
    let lease = id();
    let grant = approve_for(&db, Purpose::Recover, &request, &lease);
    assert_eq!(
        operate(&mut db, PROJECT, &lease, ACTOR, Purpose::Execute, grant)
            .unwrap_err()
            .code,
        DENIED
    );
    let grant = approve_for(&db, Purpose::Execute, &request, &lease);
    assert_eq!(
        operate(&mut db, PROJECT, &id(), ACTOR, Purpose::Execute, grant)
            .unwrap_err()
            .code,
        DENIED
    );
    let error = review(&db, PROJECT, &id(), &request.selection).unwrap_err();
    assert_eq!(error.code, "IDEMPOTENCY_KEY_REUSED");

    let mut misplaced = request.selection.clone();
    misplaced.plan.draft.items[1].chapter_id = first.chapters[0].id.clone();
    misplaced.plan.fingerprint =
        plan_fingerprint(&misplaced.plan.draft, &misplaced.plan.snapshots).unwrap();
    let error = review(&db, PROJECT, ACTOR, &misplaced).unwrap_err();
    assert!(error.item.is_some());
    assert_eq!([current(&db, &first), current(&db, &second)], before);
    assert_eq!(storage_counts(&db), counts);

    let grant = approve_for(&db, Purpose::Execute, &request, &lease);
    let written = operate(&mut db, PROJECT, &lease, ACTOR, Purpose::Execute, grant).unwrap();
    assert_eq!(written["outcome"], "committed");
    let completed = storage_counts(&db);
    let replay = approve_for(&db, Purpose::Recover, &request, &lease);
    let recovered = operate(&mut db, PROJECT, &lease, ACTOR, Purpose::Recover, replay).unwrap();
    assert_eq!(recovered["outcome"], "replayed");
    for i in 0..2 {
        assert_eq!(
            written["receipts"][i]["resultJson"],
            recovered["receipts"][i]["resultJson"]
        );
    }
    let mut exchanged = request;
    exchanged.command_ids.swap(0, 1);
    let failure = intent(&db, PROJECT, ACTOR, Purpose::Recover, exchanged)
        .err()
        .unwrap();
    assert_eq!(failure.code, "IDEMPOTENCY_KEY_REUSED");
    assert_eq!(storage_counts(&db), completed);
}

#[test]
fn partial_durable_reversal_blocks_recovery_and_does_not_complete_the_other_document() {
    let (mut db, first, second, request) = two_works();
    // Manufacture a partial receipt set within this isolated fixture using
    // the real history writer. Public commands cannot commit this state.
    let original = prepare(PROJECT, ACTOR, &request.selection).unwrap();
    let inverse = Inverse::new(&original, &request, ACTOR).unwrap();
    let plan = inverse.prepare(PROJECT, ACTOR).unwrap();
    let first_inverse = plan.entries.into_iter().next().unwrap();
    let first_work = target_work(&db, PROJECT, &first.document_id).unwrap();
    let chapter = save::selected(&first_work, Some(&first.chapters[0].id)).unwrap();
    let original_entry = &original.entries[0];
    let value = reverse_text(chapter, original_entry.edit, original_entry.snapshot).unwrap();
    let tx = db.transaction().unwrap();
    persist_change(
        &tx,
        PROJECT,
        &first_work,
        first_inverse,
        (&plan.trace, &plan.transaction),
        &value,
    )
    .unwrap();
    tx.commit().unwrap();

    let observed = [current(&db, &first), current(&db, &second)];
    assert_eq!(observed[0]["chapters"][0]["text"], first.chapters[0].text);
    assert_ne!(observed[1]["chapters"][0]["text"], second.chapters[0].text);
    let counts = storage_counts(&db);
    for purpose in [Purpose::Recover, Purpose::Execute] {
        let failure = intent(&db, PROJECT, ACTOR, purpose, request.clone())
            .err()
            .unwrap();
        assert_eq!(failure.code, INVALID_HISTORY);
        assert_eq!(storage_counts(&db), counts);
        assert_eq!([current(&db, &first), current(&db, &second)], observed);
    }
}

#[test]
fn second_document_failure_rolls_back_the_first_body_revision_session_and_receipt() {
    let (mut db, first, second, request) = two_works();
    let original_heads = [current(&db, &first), current(&db, &second)];
    let original_counts = storage_counts(&db);
    let lease = id();
    let grant = approve_for(&db, Purpose::Execute, &request, &lease);
    db.execute_batch(&format!(
        "CREATE TEMP TRIGGER audit_second_body_failure BEFORE UPDATE OF content_json ON content_blocks
         WHEN OLD.id='{}' BEGIN SELECT RAISE(ABORT,'isolated second body failure'); END;",
        second.chapters[0].block_id
    ))
    .unwrap();
    let error = operate(&mut db, PROJECT, &lease, ACTOR, Purpose::Execute, grant).unwrap_err();
    assert_eq!(
        json!(error.item),
        json!({"index":1,"commandId":request.command_ids[1],"documentId":second.document_id,
            "chapterId":second.chapters[0].id})
    );
    assert_eq!(
        [current(&db, &first), current(&db, &second)],
        original_heads
    );
    assert_eq!(storage_counts(&db), original_counts);

    let read = approve_for(&db, Purpose::Recover, &request, &lease);
    let missing = operate(&mut db, PROJECT, &lease, ACTOR, Purpose::Recover, read).unwrap();
    assert_eq!(missing["outcome"], "notCommitted");
    assert_eq!(missing["receipts"], json!([]));
    db.execute_batch("DROP TRIGGER audit_second_body_failure")
        .unwrap();
    let retry = approve_for(&db, Purpose::Execute, &request, &lease);
    let result = operate(&mut db, PROJECT, &lease, ACTOR, Purpose::Execute, retry).unwrap();
    assert_eq!(result["outcome"], "committed");
    for original in [first, second] {
        let restored = manuscripts::get(&db, PROJECT, &original.document_id).unwrap();
        assert_eq!(restored.chapters[0].text, original.chapters[0].text);
    }
}

#[test]
fn stored_spans_prove_the_approved_position_and_reject_missing_misoriented_or_changed_proof() {
    let (mut db, first, second, request) = two_works();
    let source_id = &request.selection.plan.draft.items[0].command_id;
    let inverse_id = &request.command_ids[0];
    let offset = "甲\r\n第一份".len();
    let source = stored_receipt_and_operations(&db, source_id);
    assert_eq!(source[0]["editSpan"], span(offset, "灯稿", "灯景"));
    assert_eq!(source[1]["editSpan"], source[0]["editSpan"]);
    assert_eq!(source[2]["editSpan"], span(offset, "灯景", "灯稿"));

    let lease = id();
    let grant = approve_for(&db, Purpose::Execute, &request, &lease);
    operate(&mut db, PROJECT, &lease, ACTOR, Purpose::Execute, grant).unwrap();
    let inverse = stored_receipt_and_operations(&db, inverse_id);
    assert_eq!(inverse[0]["editSpan"], source[2]["editSpan"]);
    assert_eq!(inverse[1]["editSpan"], source[2]["editSpan"]);
    assert_eq!(inverse[2]["editSpan"], source[0]["editSpan"]);
    let heads = [current(&db, &first), current(&db, &second)];
    let counts = storage_counts(&db);

    db.execute_batch("DROP TRIGGER trg_command_receipt_immutable_update")
        .unwrap();
    let mut missing = source.clone();
    missing[1].as_object_mut().unwrap().remove("editSpan");
    replace_stored_span_fixture(&db, source_id, &missing);
    assert_eq!(
        review(&db, PROJECT, ACTOR, &request.selection)
            .unwrap_err()
            .code,
        INVALID_HISTORY
    );
    replace_stored_span_fixture(&db, source_id, &source);

    let mut shifted = inverse.clone();
    for row in &mut shifted {
        row["editSpan"]["offsetBytes"] = json!(offset + "灯".len());
    }
    let mut wrong_direction = inverse.clone();
    wrong_direction[2]["editSpan"] = inverse[1]["editSpan"].clone();
    let mut wrong_hash = inverse.clone();
    wrong_hash[0]["editSpan"]["removedSha256"] = json!("b".repeat(64));
    for damaged in [shifted, wrong_direction, wrong_hash] {
        replace_stored_span_fixture(&db, inverse_id, &damaged);
        for purpose in [Purpose::Recover, Purpose::Execute] {
            let failure = intent(&db, PROJECT, ACTOR, purpose, request.clone())
                .err()
                .unwrap();
            assert_eq!(failure.code, INVALID_HISTORY);
        }
        assert_eq!([current(&db, &first), current(&db, &second)], heads);
        assert_eq!(storage_counts(&db), counts);
    }

    // Older receipts have none of the three proof fields. Both complete
    // groups still replay their own receipts without opening a write path.
    for command in request
        .selection
        .selected_command_ids
        .iter()
        .chain(&request.command_ids)
    {
        let mut legacy = stored_receipt_and_operations(&db, command);
        for row in &mut legacy {
            row.as_object_mut().unwrap().remove("editSpan");
        }
        replace_stored_span_fixture(&db, command, &legacy);
    }
    let planned = request.selection.clone();
    assert_eq!(
        review(&db, PROJECT, ACTOR, &planned).unwrap()["outcome"],
        "reviewed"
    );
    let forward =
        super::super::approve(&db, &lease, ACTOR, Purpose::Recover, planned, |_| true).unwrap();
    let forward =
        super::super::operate(&mut db, PROJECT, &lease, ACTOR, Purpose::Recover, forward).unwrap();
    let granted = approve_for(&db, Purpose::Recover, &request, &lease);
    let recovered = operate(&mut db, PROJECT, &lease, ACTOR, Purpose::Recover, granted).unwrap();
    for response in [forward, recovered] {
        assert_eq!(response["outcome"], "replayed");
        let receipts = response["receipts"].as_array().unwrap();
        assert_eq!(receipts.len(), 2);
        for receipt in receipts {
            let payload: Value =
                serde_json::from_str(receipt["resultJson"].as_str().unwrap()).unwrap();
            assert!(payload.get("editSpan").is_none());
        }
    }
    assert_eq!(storage_counts(&db), counts);
    assert_eq!([current(&db, &first), current(&db, &second)], heads);
}
