use super::*;
use crate::{save, studio_tests::migrated_memory};
fn id() -> String {
    ids::new_id().unwrap()
}

fn setup() -> (Connection, String, Request) {
    let (mut db, p) = migrated_memory();
    let actor = id();
    let work = save::create_work(&mut db, &p, &actor, "合成作品", &id()).unwrap();
    let revision = save::save(
        &mut db,
        &p,
        &actor,
        save::Edit {
            document: &work.document_id,
            chapter: Some(&work.chapters[0].id),
            expected: work.revision,
            text: "甲🌊\r\n海潮，海潮\r岸边",
            command: &id(),
        },
    )
    .unwrap();
    let r = Request {
        command_id: id(),
        project_id: p,
        work_id: work.id,
        document_id: work.document_id,
        chapter_id: work.chapters[0].id.clone(),
        expected_revision: revision,
        start: 1,
        end: 6,
        selected_text: "🌊\n海潮".into(),
        task_type: "措辞复核".into(),
        prompt_text: "只标出重复之处。\n🌊\n海潮".into(),
    };
    (db, actor, r)
}

#[test]
fn exact_selection_normalizes_line_endings_without_rounding_offsets() {
    let text = lf("甲🌊\r\n海潮，海潮\r岸边");
    assert_eq!(text, "甲🌊\n海潮，海潮\n岸边");
    assert!(exact_selection(&text, 1, "🌊\n海潮"));
    assert!(!exact_selection(&text, 2, "\n海潮"));
    assert!(!exact_selection(&text, 5, "海潮"));
    assert!(exact_selection(&text, 7, "海潮"));
    assert!(check_offsets(1, 6, "🌊\n海潮").is_ok());
    for (a, b, s) in [
        (1, 5, "🌊\n海潮"),
        (0, 0, ""),
        (1, 2, "\r"),
        (-1, 0, "a"),
        (i64::MIN, i64::MAX, "a"),
    ] {
        assert_eq!(check_offsets(a, b, s).unwrap_err(), SELECTION)
    }
    assert!(check_offsets(0, 40000, &"🎬".repeat(20000)).is_ok());
    assert!(check_offsets(0, 20001, &"a".repeat(20001)).is_err());
    assert!(check_fields("建议", &"🎬".repeat(40000)).is_ok());
    assert!(check_fields("建议", &"a".repeat(40001)).is_err());
    assert!(check_fields(" \t", "a").is_err());
    assert!(check_fields("test", "a\0b").is_err());
}

#[test]
fn frozen_snapshot_survives_changed_source_and_replay_respects_actor_and_target() {
    let (mut db, a, r) = setup();
    let p = &r.project_id;
    let res = commit(&mut db, p, &a, &r).unwrap();
    let t = &res.directory.tasks[0];
    assert!(r.matches(t));
    assert_eq!(t.source_state, "unchanged");
    assert_eq!(res.id, t.id);
    let wire = json!(res);
    assert_eq!(
        wire["directory"]["tasks"][0]["selectedText"],
        r.selected_text
    );
    assert_eq!(
        wire["directory"]["tasks"][0]["sourceRevision"],
        r.expected_revision
    );
    assert_eq!(wire["replayed"], false);
    assert_eq!(
        manuscripts::get(&db, p, &r.document_id).unwrap().revision,
        r.expected_revision
    );
    let receipt: String = db
        .query_row(
            "SELECT result_json FROM command_receipts WHERE command_id=?1",
            [&r.command_id],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!receipt.contains("海潮") && !receipt.contains("重复"));
    let mut changed = r.clone();
    changed.prompt_text.push('！');
    assert!(commit(&mut db, p, &a, &changed).is_err());
    assert!(commit(&mut db, p, &id(), &r).is_err());
    changed.command_id = id();
    let second = commit(&mut db, p, &a, &changed).unwrap();
    assert_ne!(t.id, second.id);
    assert_eq!(second.directory.tasks[0].id, second.id);
    save::save(
        &mut db,
        p,
        &a,
        save::Edit {
            document: &r.document_id,
            chapter: Some(&r.chapter_id),
            expected: r.expected_revision,
            text: "全新文字",
            command: &id(),
        },
    )
    .unwrap();
    let ack = commit(&mut db, p, &a, &r).unwrap();
    assert!(ack.replayed);
    assert_eq!(ack.id, t.id);
    let read = load(&db, p, &r.document_id).unwrap();
    assert_eq!(read.tasks.len(), 2);
    assert_eq!(read.tasks[1].source_state, "changed");
    assert!(r.matches(&read.tasks[1]));
    changed.command_id = id();
    assert_eq!(
        commit(&mut db, p, &a, &changed).err().as_deref(),
        Some(CHANGED)
    );
    db.execute(
        "UPDATE edit_operations SET target_id=?2 WHERE command_id=?1",
        params![r.command_id, second.id],
    )
    .unwrap();
    assert!(commit(&mut db, p, &a, &r).is_err());
}

#[test]
fn reject_wrong_document_scope_partial_surrogate_and_lost_transaction() {
    let (mut db, a, r) = setup();
    let p = &r.project_id;
    let second = save::create_work(&mut db, p, &a, "第二部", &id()).unwrap();
    let mut wrong = r.clone();
    wrong.work_id = second.id;
    assert_eq!(commit(&mut db, p, &a, &wrong).err().as_deref(), Some(SCOPE));
    assert_eq!(commit(&mut db, &id(), &a, &r).err().as_deref(), Some(SCOPE));
    wrong = r.clone();
    wrong.chapter_id = second.chapters[0].id.clone();
    assert_eq!(
        commit(&mut db, p, &a, &wrong).err().as_deref(),
        Some(CHANGED)
    );
    wrong = r.clone();
    wrong.start = 2;
    wrong.end = 7;
    assert_eq!(
        commit(&mut db, p, &a, &wrong).err().as_deref(),
        Some(SELECTION)
    );
    wrong = r.clone();
    wrong.selected_text = "🌊\n别处".into();
    assert_eq!(
        commit(&mut db, p, &a, &wrong).err().as_deref(),
        Some(SELECTION)
    );
    db.execute_batch("CREATE TEMP TRIGGER stop_prompt_receipt BEFORE INSERT ON command_receipts BEGIN SELECT RAISE(ABORT,'synthetic failure'); END;").unwrap();
    assert!(commit(&mut db, p, &a, &r).is_err());
    assert!(load(&db, p, &r.document_id).unwrap().tasks.is_empty());
    db.execute_batch("DROP TRIGGER stop_prompt_receipt")
        .unwrap();
    assert!(!commit(&mut db, p, &a, &r).unwrap().replayed);
    assert!(load(&db, p, &second.document_id).unwrap().tasks.is_empty());
    db.execute_batch(
        "DROP TRIGGER trg_prompt_task_frozen;UPDATE prompt_tasks SET task_type='tampered';",
    )
    .unwrap();
    assert_eq!(load(&db, p, &r.document_id).err().as_deref(), Some(INVALID));
    assert!(commit(&mut db, p, &a, &r).is_err());
}
