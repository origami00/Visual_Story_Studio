use super::*;
use crate::{
    business_api::{
        Call, parse,
        tests::{ACTOR, PROJECT, fixture},
    },
    history, structure_undo,
};

fn id() -> String {
    ids::new_id().unwrap()
}

fn proposal(project: &str, work: &Work, chapter: &str, action: Action) -> Draft {
    Draft {
        project_id: project.into(),
        work_id: work.id.clone(),
        document_id: work.document_id.clone(),
        chapter_id: chapter.into(),
        expected_revision: work.revision,
        command_id: id(),
        action,
    }
}

fn invoke(
    db: &mut Connection,
    project: &str,
    purpose: Purpose,
    plan: Plan,
) -> Result<Value, String> {
    let lease = id();
    let approval = approve(&lease, ACTOR, purpose, plan, || true)?;
    operate(db, project, &lease, ACTOR, purpose, approval)
}

fn receipt(reply: &Value) -> Value {
    serde_json::from_str(reply["receipt"]["resultJson"].as_str().unwrap()).unwrap()
}

#[test]
fn authorized_chapter_structure_reuses_undo_history_and_sealed_recovery() {
    let (mut db, project) = crate::studio_tests::migrated_memory();
    let start = save::create_work(&mut db, &project, ACTOR, "合成篇章", &id()).unwrap();
    let doc = &start.document_id;
    let first = &start.chapters[0].id;
    let original = "甲潮\r\n🎬乙岸";
    save::save(
        &mut db,
        &project,
        ACTOR,
        save::Edit {
            document: doc,
            chapter: Some(first),
            expected: 1,
            text: original,
            command: &id(),
        },
    )
    .unwrap();
    let saved = manuscripts::get(&db, &project, doc).unwrap();
    let named = history::name_version(
        &mut db,
        &project,
        ACTOR,
        history::Named {
            document: doc,
            chapter: first,
            expected: saved.revision,
            name: "拆分前",
            note: "",
            command: &id(),
        },
    )
    .unwrap();

    let split = preview(
        &db,
        &project,
        proposal(
            &project,
            &saved,
            first,
            Action::Split {
                title: "右章".into(),
                offset: 3,
            },
        ),
    )
    .unwrap();
    let encoded = serde_json::to_string(&split).unwrap();
    assert!(!encoded.contains("甲潮"));
    assert!(!encoded.contains("🎬乙岸"));
    assert_eq!(split.evidence["result"]["offsetBytes"], "甲潮\r\n".len());
    assert_eq!(
        split.evidence["result"]["left"]["sha256"],
        digest("甲潮\r\n".as_bytes())
    );
    let denied = approve(&id(), ACTOR, Purpose::Execute, split.clone(), || false);
    assert!(matches!(denied, Err(reason) if reason == DENIED));
    assert_eq!(
        invoke(&mut db, &project, Purpose::Recover, split.clone()).unwrap()["outcome"],
        "notCommitted"
    );
    let split_reply = invoke(&mut db, &project, Purpose::Execute, split.clone()).unwrap();
    assert_eq!(split_reply["outcome"], "committed");
    let right = receipt(&split_reply)["selected_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let after = manuscripts::get(&db, &project, doc).unwrap();
    assert_eq!(after.chapters[0].text, "甲潮\r\n");
    assert_eq!(after.chapters[1].text, "🎬乙岸");
    assert_eq!(
        history::preview(&db, &project, ACTOR, doc, first, &named).unwrap(),
        original
    );

    let create = preview(
        &db,
        &project,
        proposal(
            &project,
            &after,
            &right,
            Action::Create {
                title: "空白章".into(),
            },
        ),
    )
    .unwrap();
    let empty =
        receipt(&invoke(&mut db, &project, Purpose::Execute, create).unwrap())["selected_id"]
            .as_str()
            .unwrap()
            .to_owned();
    let after = manuscripts::get(&db, &project, doc).unwrap();
    let move_plan = preview(
        &db,
        &project,
        proposal(&project, &after, &empty, Action::Move { index: 1 }),
    )
    .unwrap();
    invoke(&mut db, &project, Purpose::Execute, move_plan).unwrap();
    let after = manuscripts::get(&db, &project, doc).unwrap();
    assert_eq!(after.chapters[1].id, empty);
    assert_eq!(after.chapters[2].id, right);
    assert_eq!(
        preview(
            &db,
            &project,
            proposal(
                &project,
                &after,
                &right,
                Action::Merge {
                    previous_chapter_id: first.clone(),
                }
            )
        )
        .unwrap_err(),
        CONFLICT
    );

    let move_plan = preview(
        &db,
        &project,
        proposal(&project, &after, &right, Action::Move { index: 1 }),
    )
    .unwrap();
    invoke(&mut db, &project, Purpose::Execute, move_plan).unwrap();
    let after = manuscripts::get(&db, &project, doc).unwrap();
    let merge = preview(
        &db,
        &project,
        proposal(
            &project,
            &after,
            &right,
            Action::Merge {
                previous_chapter_id: first.clone(),
            },
        ),
    )
    .unwrap();
    assert_eq!(
        merge.evidence["result"]["merged"]["sha256"],
        digest(original.as_bytes())
    );
    let merged = invoke(&mut db, &project, Purpose::Execute, merge.clone()).unwrap();
    assert_eq!(receipt(&merged)["selected_id"], *first);
    let after = manuscripts::get(&db, &project, doc).unwrap();
    assert_eq!(after.chapters[0].text, original);
    assert!(
        after
            .chapters
            .iter()
            .find(|chapter| chapter.id == right)
            .unwrap()
            .archived
    );
    let recovered = invoke(&mut db, &project, Purpose::Recover, merge.clone()).unwrap();
    assert_eq!(recovered["outcome"], "replayed");
    assert_eq!(recovered["receipt"], merged["receipt"]);
    assert_eq!(
        invoke(&mut db, &project, Purpose::Execute, merge).unwrap()["receipt"],
        merged["receipt"]
    );

    let undo = structure_undo::candidate(&db, &project, &after)
        .unwrap()
        .unwrap();
    let undone = structure_undo::apply(
        &mut db,
        &project,
        ACTOR,
        doc,
        after.revision,
        &undo.operation_id,
        &id(),
    )
    .unwrap();
    assert_eq!(undone.work.chapters[0].text, "甲潮\r\n");
    assert_eq!(
        undone
            .work
            .chapters
            .iter()
            .find(|c| c.id == right && !c.archived)
            .unwrap()
            .text,
        "🎬乙岸"
    );
    let old = invoke(&mut db, &project, Purpose::Recover, split).unwrap();
    assert_eq!(old["receipt"], split_reply["receipt"]);
    assert_eq!(
        history::preview(&db, &project, ACTOR, doc, first, &named).unwrap(),
        original
    );
}

#[test]
fn approval_cannot_widen_scope_or_apply_a_new_layout_or_pending_draft() {
    let (mut db, work) = fixture();
    let doc = &work.document_id;
    let first = &work.chapters[0].id;
    let draft = proposal(
        PROJECT,
        &work,
        first,
        Action::Create {
            title: "新章".into(),
        },
    );
    let plan = preview(&db, PROJECT, draft.clone()).unwrap();
    let mut foreign = draft.clone();
    foreign.work_id = id();
    assert_eq!(preview(&db, PROJECT, foreign).unwrap_err(), MISSING);
    assert_eq!(preview(&db, &id(), draft.clone()).unwrap_err(), DENIED);

    let request = json!({"schemaVersion":1,"environmentId":"development","command":{
        "type":"previewChapterStructure","draft":draft,
    }});
    assert!(matches!(
        parse(request.to_string().as_bytes()),
        Ok(Call::PreviewChapterStructure { .. })
    ));
    for field in ["path", "actor", "sql", "body"] {
        let mut invalid = request.clone();
        invalid["command"]["draft"][field] = json!("untrusted");
        assert!(matches!(parse(invalid.to_string().as_bytes()),Err(error) if error == INVALID));
    }
    let mut forged = plan.clone();
    forged.evidence["result"]["title"] = json!("篡改");
    assert_eq!(
        preflight(&db, PROJECT, ACTOR, Purpose::Execute, &forged).unwrap_err(),
        "CHAPTER_PREVIEW_MISMATCH"
    );
    forged.fingerprint = plan_signature(&forged.draft, &forged.evidence).unwrap();
    assert_eq!(
        preflight(&db, PROJECT, ACTOR, Purpose::Execute, &forged).unwrap_err(),
        CONFLICT
    );

    crate::checkpoints::stage(
        &mut db,
        PROJECT,
        ACTOR,
        save::Edit {
            document: doc,
            chapter: Some(first),
            expected: work.revision,
            text: "等待恢复",
            command: &id(),
        },
    )
    .unwrap();
    assert_eq!(
        invoke(&mut db, PROJECT, Purpose::Execute, plan.clone()).unwrap_err(),
        "CHAPTER_DRAFT_PENDING"
    );
    let lease = id();
    let approved = approve(&lease, ACTOR, Purpose::Execute, plan.clone(), || true).unwrap();
    assert_eq!(
        operate(&mut db, PROJECT, &id(), ACTOR, Purpose::Execute, approved).unwrap_err(),
        DENIED
    );
    save::save(
        &mut db,
        PROJECT,
        ACTOR,
        save::Edit {
            document: doc,
            chapter: Some(first),
            expected: work.revision,
            text: "另一次已保存编辑",
            command: &id(),
        },
    )
    .unwrap();
    assert_eq!(
        invoke(&mut db, PROJECT, Purpose::Execute, plan.clone()).unwrap_err(),
        CONFLICT
    );
    assert_eq!(
        invoke(&mut db, PROJECT, Purpose::Recover, plan).unwrap()["outcome"],
        "notCommitted"
    );
    assert_eq!(
        manuscripts::get(&db, PROJECT, doc).unwrap().chapters.len(),
        1
    );
}
