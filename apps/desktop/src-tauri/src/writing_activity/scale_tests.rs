use super::*;
use crate::{chapters, ids, manuscripts, save, structure_undo, studio_tests};
use rusqlite::{
    Connection, OptionalExtension,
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

impl Fixture {
    fn edit(&mut self, chapter: &str, action: chapters::ChapterAction) -> String {
        let expected = query(self).expected_revision;
        chapters::edit(
            &mut self.db,
            &self.project,
            &self.actor,
            chapters::Request {
                document: &self.document,
                expected,
                id: chapter,
                action: &action,
                command: &id(),
            },
        )
        .unwrap()
        .selected_id
    }

    fn reverse(&mut self, redo: bool) {
        let current = manuscripts::get(&self.db, &self.project, &self.document).unwrap();
        let candidate = structure_undo::candidate(&self.db, &self.project, &current)
            .unwrap()
            .unwrap();
        assert_eq!(candidate.redo, redo);
        structure_undo::apply(
            &mut self.db,
            &self.project,
            &self.actor,
            &self.document,
            current.revision,
            &candidate.operation_id,
            &id(),
        )
        .unwrap();
    }

    fn activity(&mut self) -> Vec<VerifiedOperation> {
        let before = self.db.total_changes();
        let q = query(self);
        let operations = read(self, q).unwrap().operations;
        assert_eq!(self.db.total_changes(), before);
        operations
    }
}

#[test]
fn split_edit_merge_undo_redo_and_reordering_preserve_only_author_saves() {
    use chapters::ChapterAction::*;
    let mut f = fixture(2, 2, 64);
    let work = manuscripts::get(&f.db, &f.project, &f.document).unwrap();
    let first = &work.chapters[0].id;
    let second = &work.chapters[1].id;
    let before = serde_json::to_value(f.activity()).unwrap();
    let right = f.edit(
        first,
        Split {
            title: "同名".into(),
            offset: 4,
        },
    );
    f.reverse(false);
    assert_eq!(serde_json::to_value(f.activity()).unwrap(), before);
    f.reverse(true);
    assert_eq!(serde_json::to_value(f.activity()).unwrap(), before);
    let work = manuscripts::get(&f.db, &f.project, &f.document).unwrap();
    let body = &work.chapters.iter().find(|c| c.id == right).unwrap().text;
    let command = id();
    save::save(
        &mut f.db,
        &f.project,
        &f.actor,
        save::Edit {
            document: &f.document,
            chapter: Some(&right),
            expected: work.revision,
            text: &format!("{body}\r\n新 𠮷"),
            command: &command,
        },
    )
    .unwrap();
    let edited = f.activity();
    assert_eq!(edited[0].command_id, command);
    assert_eq!((edited[0].inserted, edited[0].removed), (2, 0));
    assert_eq!(serde_json::to_value(&edited[1..]).unwrap(), before);
    let expected = serde_json::to_value(edited).unwrap();
    f.edit(&right, Merge);
    assert_eq!(serde_json::to_value(f.activity()).unwrap(), expected);
    f.reverse(false);
    assert_eq!(serde_json::to_value(f.activity()).unwrap(), expected);
    f.reverse(true);
    f.edit(
        second,
        Rename {
            title: "同名".into(),
        },
    );
    f.edit(second, Move { index: 0 });
    f.edit(second, Archive);
    assert_eq!(serde_json::to_value(f.activity()).unwrap(), expected);
    f.edit(second, Restore);
    assert_eq!(serde_json::to_value(f.activity()).unwrap(), expected);
    let mut q = query(&f);
    q.day_start = 0;
    q.day_end = 1;
    q.session_start_revision = Some(work.revision);
    let recent = read(&mut f, q).unwrap();
    assert_eq!(recent.operations.len(), 1);
    assert_eq!(recent.operations[0].command_id, command);
}

#[test]
fn archived_chapters_and_structural_seals_still_protect_empty_ranges() {
    let mut f = fixture(3, 2, 32);
    let work = manuscripts::get(&f.db, &f.project, &f.document).unwrap();
    let archived = &work.chapters[1].id;
    f.edit(archived, chapters::ChapterAction::Archive);
    let mut q = query(&f);
    q.day_start = 0;
    q.day_end = 1;
    q.session_start_revision = None;
    assert!(read(&mut f, q.clone()).unwrap().operations.is_empty());
    let (operation, original): (String, String) = f.db.query_row(
        "SELECT id,inverse_data_json FROM edit_operations WHERE operation_type='chapter.archive'",
        [], |row| Ok((row.get(0)?, row.get(1)?)),
    ).unwrap();
    f.db.execute("UPDATE edit_operations SET inverse_data_json=json_set(inverse_data_json,'$.extra',1) WHERE id=?1", [&operation]).unwrap();
    assert!(read(&mut f, q.clone()).is_err());
    f.db.execute(
        "UPDATE edit_operations SET inverse_data_json=?1 WHERE id=?2",
        rusqlite::params![original, operation],
    )
    .unwrap();
    assert!(read(&mut f, q.clone()).unwrap().operations.is_empty());
    simulate_receipt_storage_damage(&f);
    let changed =
        f.db.execute(
            "UPDATE command_receipts SET request_hash=?1 WHERE command_type='chapter.save'
         AND json_extract(result_json,'$.chapter_id')=?2",
            rusqlite::params!["0".repeat(64), archived],
        )
        .unwrap();
    assert_eq!(changed, 2);
    assert!(read(&mut f, q).is_err());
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
        let pages: i64 =
            f.db.query_row("PRAGMA page_count", [], |r| r.get(0))
                .unwrap();
        let page_size: i64 =
            f.db.query_row("PRAGMA page_size", [], |r| r.get(0))
                .unwrap();
        println!(
            "VSS_ACTIVITY_COST {}",
            serde_json::json!({"label":std::env::var("VSS_ACTIVITY_LABEL").unwrap_or_default(),"bodyBytes":body_bytes,"databaseBytes":pages*page_size,"chapters":chapters,"savesPerChapter":saves,"targetBytesPerChapter":bytes,"revision":q.expected_revision,"setupMs":setup_ms,"samplesMs":samples,"selects":selects,"payloadSelects":payloads})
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

fn variant_scope(f: &Fixture) -> (String, String) {
    let work = manuscripts::get(&f.db, &f.project, &f.document).unwrap().id;
    let (template, level, node) = (id(), id(), id());
    f.db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?1,?2,'统计合成模板',1,1)",rusqlite::params![template,f.project]).unwrap();
    f.db.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,node_type,allow_children,created_at,updated_at) VALUES(?1,?2,0,'章','terminal',0,1,1)",rusqlite::params![level,template]).unwrap();
    f.db.execute(
        "UPDATE works SET structure_template_id=?1 WHERE id=?2",
        rusqlite::params![template, work],
    )
    .unwrap();
    f.db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,created_at,updated_at) VALUES(?1,?2,?3,?4,'统计合成节点',1,1)",rusqlite::params![node,work,template,level]).unwrap();
    (work, node)
}
fn create_variant(f: &mut Fixture, work: &str, node: &str, name: &str) -> crate::variants::Variant {
    let revision =
        f.db.query_row(
            "SELECT revision FROM story_nodes WHERE id=?1",
            [node],
            |r| r.get(0),
        )
        .unwrap();
    crate::variants::create(
        &mut f.db,
        &f.project,
        &f.actor,
        &crate::variants::Create {
            project_id: f.project.clone(),
            work_id: work.into(),
            node_id: node.into(),
            expected_node_revision: revision,
            name: name.into(),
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
fn promote(f: &mut Fixture, work: &str, node: &str, variant: &str) -> crate::variants::Primary {
    let next = crate::variants::get(&f.db, &f.project, work, variant).unwrap();
    let previous:Option<(String,i64)>=f.db.query_row("SELECT id,revision FROM content_variants WHERE node_id=?1 AND is_primary=1 AND deleted_at IS NULL",[node],|r|Ok((r.get(0)?,r.get(1)?))).optional().unwrap();
    let request = crate::variants::Primary {
        project_id: f.project.clone(),
        work_id: work.into(),
        node_id: node.into(),
        variant_id: variant.into(),
        expected_revision: next.revision,
        expected_node_revision: next.node_revision,
        previous_primary_id: previous.as_ref().map(|v| v.0.clone()),
        expected_previous_revision: previous.map(|v| v.1),
        command_id: id(),
    };
    crate::variants::primary(&mut f.db, &f.project, &f.actor, &request).unwrap();
    request
}

#[test]
fn primary_return_and_secondary_history_do_not_pollute_document_activity() {
    let mut f = fixture(2, 2, 512);
    let q = query(&f);
    let baseline = serde_json::to_value(read(&mut f, q.clone()).unwrap()).unwrap();
    let (work, node) = variant_scope(&f);
    let a = create_variant(&mut f, &work, &node, "A主稿");
    let b = create_variant(&mut f, &work, &node, "B主稿");
    promote(&mut f, &work, &node, &a.id);
    let before =
        serde_json::to_value(crate::variants::history(&f.db, &f.project, &work, &a.id).unwrap())
            .unwrap();
    let stale = promote(&mut f, &work, &node, &b.id);
    promote(&mut f, &work, &node, &a.id);
    assert_eq!(
        crate::variants::primary(&mut f.db, &f.project, &f.actor, &stale)
            .err()
            .as_deref(),
        Some("REVISION_CONFLICT")
    );
    let after =
        serde_json::to_value(crate::variants::history(&f.db, &f.project, &work, &a.id).unwrap())
            .unwrap();
    for version in before.as_array().unwrap() {
        assert_eq!(
            after
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["id"] == version["id"]),
            Some(version)
        );
    }
    let changes = f.db.total_changes();
    assert_eq!(
        serde_json::to_value(read(&mut f, q.clone()).unwrap()).unwrap(),
        baseline
    );
    assert_eq!(f.db.total_changes(), changes, "activity performs no writes");

    // Damage the mutable secondary evidence, below the business API. The
    // variant history fails closed; an unrelated document retains real counts.
    let (operation,raw):(String,String)=f.db.query_row("SELECT id,operation_data_json FROM edit_operations WHERE operation_type='variant.demote' AND target_id=?1",[&a.id],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
    f.db.execute(
        "UPDATE edit_operations SET operation_data_json='{}' WHERE id=?1",
        [&operation],
    )
    .unwrap();
    assert_eq!(
        crate::variants::history(&f.db, &f.project, &work, &a.id)
            .err()
            .as_deref(),
        Some("HISTORY_INVALID")
    );
    assert_eq!(
        serde_json::to_value(read(&mut f, q.clone()).unwrap()).unwrap(),
        baseline
    );
    f.db.execute(
        "UPDATE edit_operations SET operation_data_json=?1 WHERE id=?2",
        rusqlite::params![raw, operation],
    )
    .unwrap();
    crate::variants::history(&f.db, &f.project, &work, &a.id).unwrap();

    let current = manuscripts::get(&f.db, &f.project, &f.document).unwrap();
    let chapter = &current.chapters[0];
    let added = "\n作者续写𠮷";
    let text = format!("{}{added}", chapter.text);
    let revision = save::save(
        &mut f.db,
        &f.project,
        &f.actor,
        save::Edit {
            document: &f.document,
            chapter: Some(&chapter.id),
            expected: current.revision,
            text: &text,
            command: &id(),
        },
    )
    .unwrap();
    let result = read(
        &mut f,
        ActivityQuery {
            expected_revision: revision,
            ..q
        },
    )
    .unwrap();
    assert_eq!(result.operations.len(), 5);
    let newest = &result.operations[0];
    assert_eq!(newest.revision, revision);
    assert_eq!((newest.inserted, newest.removed), (characters(added), 0));
    assert!(result.operations.iter().all(|o| o.source == "user"));
}

#[test]
fn over_a_thousand_saves_still_reject_old_tampering() {
    let mut f = fixture(12, 90, 32);
    let mut q = query(&f);
    assert_eq!(read(&mut f, q.clone()).unwrap().operations.len(), 1080);
    q.session_start_revision = Some(q.expected_revision);
    q.day_start += 86_400_000;
    q.day_end += 86_400_000;
    assert!(read(&mut f, q.clone()).unwrap().operations.is_empty());
    let (operation,inverse):(String,String)=f.db.query_row("SELECT o.id,o.inverse_data_json FROM edit_operations o JOIN command_receipts r ON r.operation_id=o.id WHERE o.operation_type='chapter.save' ORDER BY json_extract(r.result_json,'$.revision') LIMIT 1",[],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
    let mut changed: serde_json::Value = serde_json::from_str(&inverse).unwrap();
    changed["insert"] = serde_json::json!("最早的旧记录也必须校验");
    f.db.execute(
        "UPDATE edit_operations SET inverse_data_json=?1 WHERE id=?2",
        rusqlite::params![changed.to_string(), operation],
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
    assert!(read(&mut f, q).unwrap().operations.is_empty());
}
