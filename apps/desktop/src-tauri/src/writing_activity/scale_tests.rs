use super::*;
use crate::{chapters, ids, manuscripts, save, studio_tests};
use rusqlite::{
    Connection,
    trace::{TraceEvent, TraceEventCodes},
};
use std::{cell::Cell, time::Instant};

thread_local! {static SELECTS:Cell<usize>=const{Cell::new(0)};static PAYLOADS:Cell<usize>=const{Cell::new(0)};}
fn trace(sql: &str) {
    let sql = sql.trim_start();
    if sql.starts_with("SELECT") {
        SELECTS.with(|n| n.set(n.get() + 1))
    }
    if sql.starts_with("SELECT operation_data_json, inverse_data_json FROM edit_operations") {
        PAYLOADS.with(|n| n.set(n.get() + 1))
    }
}
fn id() -> String {
    ids::new_id().unwrap()
}
struct Fixture {
    db: Connection,
    project: String,
    actor: String,
    document: String,
}
fn fixture(chapters: usize, saves: usize, bytes: usize) -> Fixture {
    let (mut db, project) = studio_tests::migrated_memory();
    let actor = id();
    let first = save::create_work(&mut db, &project, &actor, "合成长篇统计", &id()).unwrap();
    let document = first.document_id;
    for i in 1..chapters {
        let work = manuscripts::get(&db, &project, &document).unwrap();
        chapters::edit(
            &mut db,
            &project,
            &actor,
            chapters::Request {
                document: &document,
                expected: work.revision,
                id: &work.chapters.last().unwrap().id,
                action: &chapters::ChapterAction::Create {
                    title: format!("第{}章", i + 1),
                },
                command: &id(),
            },
        )
        .unwrap();
    }
    let work = manuscripts::get(&db, &project, &document).unwrap();
    let items: Vec<_> = work.chapters.iter().map(|c| c.id.clone()).collect();
    let body = "合成🌊𠮷 mixed text。\r\n".repeat(bytes / 28 + 1);
    for turn in 0..saves {
        for (index, chapter) in items.iter().enumerate() {
            let work = manuscripts::get(&db, &project, &document).unwrap();
            let text = format!("{body}第{index}章第{turn}次保存。");
            save::save(
                &mut db,
                &project,
                &actor,
                save::Edit {
                    document: &document,
                    chapter: Some(chapter),
                    expected: work.revision,
                    text: &text,
                    command: &id(),
                },
            )
            .unwrap();
        }
    }
    Fixture {
        db,
        project,
        actor,
        document,
    }
}
fn query(f: &Fixture) -> ActivityQuery {
    let work = manuscripts::get(&f.db, &f.project, &f.document).unwrap();
    let now = ids::now_ms();
    ActivityQuery {
        project_id: f.project.clone(),
        work_id: work.id,
        document_id: f.document.clone(),
        expected_revision: work.revision,
        session_start_revision: Some(1),
        day_start: now - 3_600_000,
        day_end: now + 23 * 3_600_000,
    }
}
fn read(f: &mut Fixture, q: ActivityQuery) -> Result<ActivityReport, String> {
    let tx = f.db.transaction().unwrap();
    let answer = report(&tx, &f.project, &f.actor, q);
    tx.commit().unwrap();
    answer
}
fn simulate_receipt_storage_damage(f: &Fixture) {
    // Production guards reject UPDATE/DELETE. Remove only those guards in
    // this isolated synthetic database to model corruption below the API.
    f.db.execute_batch("DROP TRIGGER trg_command_receipt_immutable_update; DROP TRIGGER trg_command_receipt_immutable_delete;").unwrap();
}
#[test]
#[ignore = "reproducible synthetic native benchmark: --exact writing_activity::scale_tests::long_form_activity_cost --ignored --nocapture"]
fn long_form_activity_cost() {
    for (chapters, saves, bytes) in [(4, 4, 4096), (24, 8, 32768)] {
        let setup = Instant::now();
        let mut f = fixture(chapters, saves, bytes);
        let setup_ms = setup.elapsed().as_millis();
        let q = query(&f);
        let mut samples = Vec::new();
        for _ in 0..3 {
            let started = Instant::now();
            let answer = read(&mut f, q.clone()).unwrap();
            samples.push(started.elapsed().as_micros() as f64 / 1000.0);
            assert_eq!(answer.operations.len(), chapters * saves);
            assert!(answer.day_complete && answer.session_complete);
        }
        SELECTS.with(|n| n.set(0));
        PAYLOADS.with(|n| n.set(0));
        f.db.trace_v2(
            TraceEventCodes::SQLITE_TRACE_STMT,
            Some(|event: TraceEvent<'_>| {
                if let TraceEvent::Stmt(statement, _) = event {
                    trace(&statement.sql())
                }
            }),
        )
        .unwrap();
        assert_eq!(
            read(&mut f, q.clone()).unwrap().operations.len(),
            chapters * saves
        );
        let selects = SELECTS.with(Cell::get);
        let payloads = PAYLOADS.with(Cell::get);
        f.db.trace_v2(TraceEventCodes::empty(), None::<fn(TraceEvent<'_>)>)
            .unwrap();
        let work = manuscripts::get(&f.db, &f.project, &f.document).unwrap();
        let body_bytes: usize = work.chapters.iter().map(|c| c.text.len()).sum();
        println!(
            "VSS_ACTIVITY_COST {}",
            serde_json::json!({"label":std::env::var("VSS_ACTIVITY_LABEL").unwrap_or_default(),"bodyBytes":body_bytes,"chapters":chapters,"savesPerChapter":saves,"targetBytesPerChapter":bytes,"revision":q.expected_revision,"setupMs":setup_ms,"samplesMs":samples,"selects":selects,"payloadSelects":payloads})
        );
    }
}
#[test]
fn unselected_old_history_tampering_is_unknown_not_empty() {
    let mut f = fixture(3, 3, 512);
    let mut q = query(&f);
    q.session_start_revision = Some(q.expected_revision);
    q.day_start += 86_400_000;
    q.day_end += 86_400_000;
    assert!(read(&mut f, q.clone()).unwrap().operations.is_empty());
    let operation:String=f.db.query_row("SELECT id FROM edit_operations WHERE operation_type='chapter.save' ORDER BY created_at,id LIMIT 1",[],|r|r.get(0)).unwrap();
    let inverse: String =
        f.db.query_row(
            "SELECT inverse_data_json FROM edit_operations WHERE id=?1",
            [&operation],
            |r| r.get(0),
        )
        .unwrap();
    let mut bad: serde_json::Value = serde_json::from_str(&inverse).unwrap();
    bad["insert"] = serde_json::json!("篡改的旧记录");
    f.db.execute(
        "UPDATE edit_operations SET inverse_data_json=?1 WHERE id=?2",
        rusqlite::params![bad.to_string(), operation],
    )
    .unwrap();
    assert_eq!(
        read(&mut f, q.clone()).err().as_deref(),
        Some("HISTORY_INVALID")
    );
    f.db.execute(
        "UPDATE edit_operations SET inverse_data_json=?1 WHERE id=?2",
        rusqlite::params![inverse, operation],
    )
    .unwrap();
    assert!(read(&mut f, q.clone()).unwrap().operations.is_empty());
    simulate_receipt_storage_damage(&f);
    f.db.execute(
        "DELETE FROM command_receipts WHERE operation_id=?1",
        [&operation],
    )
    .unwrap();
    assert_eq!(read(&mut f, q).err().as_deref(), Some("HISTORY_INVALID"));
}
#[test]
fn repeated_reads_recheck_current_history_and_actor() {
    let mut f = fixture(2, 2, 512);
    let q = query(&f);
    assert_eq!(read(&mut f, q.clone()).unwrap().operations.len(), 4);
    let actor = f.actor.clone();
    f.actor = id();
    assert!(read(&mut f, q.clone()).is_err());
    f.actor = actor;
    assert_eq!(read(&mut f, q.clone()).unwrap().operations.len(), 4);
    simulate_receipt_storage_damage(&f);
    // An unexpected post-restore marker must retain the checkpoint/error
    // path, rather than accidentally treating a restore as a normal save.
    let (command, result): (String, String) = f.db.query_row(
        "SELECT command_id,result_json FROM command_receipts WHERE command_type='chapter.save' ORDER BY json_extract(result_json,'$.revision') LIMIT 1",
        [], |r| Ok((r.get(0)?,r.get(1)?)),
    ).unwrap();
    for marker in [serde_json::json!(123), serde_json::json!(id())] {
        let mut changed: serde_json::Value = serde_json::from_str(&result).unwrap();
        changed["post_restore"] = marker;
        f.db.execute(
            "UPDATE command_receipts SET result_json=?1 WHERE command_id=?2",
            rusqlite::params![changed.to_string(), command],
        )
        .unwrap();
        assert!(read(&mut f, q.clone()).is_err());
    }
    f.db.execute(
        "UPDATE command_receipts SET result_json=?1 WHERE command_id=?2",
        rusqlite::params![result, command],
    )
    .unwrap();
    assert_eq!(read(&mut f, q.clone()).unwrap().operations.len(), 4);
    f.db.execute("UPDATE command_receipts SET request_hash=?1 WHERE command_id=(SELECT command_id FROM edit_operations WHERE operation_type='chapter.save' ORDER BY created_at,id LIMIT 1)",["0".repeat(64)]).unwrap();
    assert_eq!(read(&mut f, q).err().as_deref(), Some("HISTORY_INVALID"));
}

#[test]
fn every_chapter_preview_matches_the_saved_source_and_full_activity() {
    let (chapters, saves, bytes) = (3, 3, 512);
    let mut f = fixture(chapters, saves, bytes);
    let q = query(&f);
    let activity = read(&mut f, q).unwrap();
    let work = manuscripts::get(&f.db, &f.project, &f.document).unwrap();
    let body = "合成🌊𠮷 mixed text。\r\n".repeat(bytes / 28 + 1);
    for (index, chapter) in work.chapters.iter().enumerate() {
        let rows = crate::history::list(&f.db, &f.project, &f.document, &chapter.id).unwrap();
        let entries: Vec<_> = rows
            .iter()
            .flat_map(|r| std::iter::once(&r.entry).chain(r.edits.iter()))
            .filter(|e| e.kind == "automatic" && e.id.starts_with("op:"))
            .collect();
        assert_eq!(entries.len(), saves);
        for entry in entries {
            let turn = (entry.revision as usize - chapters - 1) / chapters;
            assert!(
                activity
                    .operations
                    .iter()
                    .any(|o| o.revision == entry.revision)
            );
            let preview = crate::history::preview(
                &f.db,
                &f.project,
                &f.actor,
                &f.document,
                &chapter.id,
                &entry.id,
            )
            .unwrap();
            assert_eq!(preview, format!("{body}第{index}章第{turn}次保存。"));
        }
    }
}
