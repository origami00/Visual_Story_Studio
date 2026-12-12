//! Verify durable draft handling through an isolated, on-disk desktop project.
use super::version_tests::{check_database, database_state, inject_damage};
use super::*;
use crate::{
    chapters::ChapterAction,
    checkpoints::Draft,
    history::{ResolveDraft, ResolveMode},
    save::Edit,
};
use rusqlite::params;
use serde_json::Value;
use sha2::{Digest, Sha256};

fn stage(
    project: &mut Project,
    work: &Work,
    chapter: &str,
    text: &str,
    key: &str,
) -> Result<(), String> {
    project.stage_checkpoint(Edit {
        document: &work.document_id,
        chapter: Some(chapter),
        expected: work.revision,
        text,
        command: key,
    })
}

fn request(draft: &Draft, revision: i64, action: ResolveMode) -> ResolveDraft {
    ResolveDraft {
        document_id: draft.document_id.clone(),
        chapter_id: draft.chapter_id.clone(),
        expected_revision: revision,
        checkpoint_id: draft.id.clone(),
        hash: draft.hash.clone(),
        action,
        command_id: command(),
    }
}

fn pending(project: &Project) -> Draft {
    let mut drafts = project.view().unwrap().drafts;
    assert_eq!(drafts.len(), 1);
    drafts.pop().unwrap()
}

fn save(project: &mut Project, work: &Work, chapter: &str, text: &str) -> Work {
    assert_eq!(
        project
            .save_chapter(&work.document_id, chapter, work.revision, text, &command())
            .unwrap(),
        work.revision + 1
    );
    project.current_work(&work.document_id).unwrap()
}

struct StoredDraft {
    status: String,
    raw: String,
    hash: String,
    slot: Option<String>,
    recovery_transaction: Option<String>,
}

fn read_checkpoint(db: &Connection, id: &str) -> StoredDraft {
    db.query_row(
        "SELECT status, buffer_json, buffer_hash, idempotency_key, recovery_transaction_id
         FROM save_checkpoints WHERE id=?1",
        [id],
        |row| {
            Ok(StoredDraft {
                status: row.get(0)?,
                raw: row.get(1)?,
                hash: row.get(2)?,
                slot: row.get(3)?,
                recovery_transaction: row.get(4)?,
            })
        },
    )
    .unwrap()
}

fn check_checkpoint_count(db: &Connection, all: i64, available: i64) {
    let counts: (i64, i64) = db
        .query_row(
            "SELECT count(*), count(*) FILTER (WHERE status='available') FROM save_checkpoints",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(counts, (all, available));
}

fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn check_expiry(db: &Connection, draft: &Draft, reason: &str) {
    let stored = read_checkpoint(db, &draft.id);
    assert_eq!(stored.status, "expired");
    assert!(stored.slot.is_none());
    assert!(stored.recovery_transaction.is_none());
    assert_eq!(stored.hash, digest(&stored.raw));
    let payload: Value = serde_json::from_str(&stored.raw).unwrap();
    assert_eq!(payload["schema"], "vss.chapter-draft-summary.v1");
    assert_eq!(payload["reason"], reason);
    assert_eq!(payload["prior_buffer_hash"], draft.hash);
    assert!(payload.get("text").is_none());
}

#[test]
fn receipt_cannot_acknowledge_a_checkpoint_missing_from_the_store() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("缺失缓冲", &command()).unwrap();
    let chapter = &work.chapters[0].id;
    let key = command();
    stage(&mut project, &work, chapter, "临时稿", &key).unwrap();
    let id = pending(&project).id;
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
    // Synthetic loss in the isolated fixture only, never a production cleanup path.
    assert_eq!(
        db.execute("DELETE FROM save_checkpoints WHERE id=?1", [id])
            .unwrap(),
        1
    );
    let previous = database_state(&db);
    assert!(stage(&mut project, &work, chapter, "临时稿", &key).is_err());
    check_database(&db, &previous);
    assert!(
        project.current_work(&work.document_id).unwrap().chapters[0]
            .text
            .is_empty()
    );
}

#[test]
fn staging_updates_one_slot_and_expiry_cannot_resurrect_an_older_draft() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let initial = project.create_work("草稿暂存", &command()).unwrap();
    let chapter = &initial.chapters[0].id;
    let disk = "　磁盘正文\r\n🌙\t ";
    let work = save(&mut project, &initial, chapter, disk);
    let first = "草稿 e\u{301}\r\n第一遍\t ";
    let latest = "草稿第二遍\n🌊\r\n ";
    let first_key = command();
    stage(&mut project, &work, chapter, first, &first_key).unwrap();
    let original = pending(&project);
    assert!(ids::valid_id(&original.id));
    assert!(original.can_restore);
    assert_eq!(original.document_id, work.document_id);
    assert_eq!(original.chapter_id, *chapter);
    assert_eq!(original.base_revision, work.revision);
    assert_eq!(original.text, first);
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_ONLY);
    let stored = read_checkpoint(&db, &original.id);
    assert_eq!(stored.status, "available");
    assert_eq!(stored.hash, original.hash);
    assert_eq!(stored.hash, digest(&stored.raw));
    let buffer: Value = serde_json::from_str(&stored.raw).unwrap();
    assert_eq!(buffer["text"], first);
    assert_eq!(buffer["document_id"], work.document_id);
    assert_eq!(buffer["chapter_id"], *chapter);
    assert_eq!(buffer["base_revision"], work.revision);
    assert_eq!(buffer["block_id"], work.chapters[0].block_id);
    assert_eq!(
        buffer["base_block_revision"],
        work.chapters[0].block_revision
    );
    assert_eq!(buffer["base_text_hash"], digest(disk));

    stage(&mut project, &work, chapter, latest, &command()).unwrap();
    let updated = pending(&project);
    assert_eq!(updated.id, original.id);
    assert_ne!(updated.hash, original.hash);
    assert_eq!(updated.text, latest);
    check_checkpoint_count(&db, 1, 1);
    check_work(&project, &work, work.revision, disk);
    drop(project);

    let mut project = f.open().unwrap();
    let before_replay = database_state(&db);
    stage(&mut project, &work, chapter, first, &first_key).unwrap();
    assert_eq!(
        stage(&mut project, &work, chapter, latest, &first_key).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    let stale = Work {
        revision: work.revision - 1,
        ..work.clone()
    };
    assert_eq!(
        stage(&mut project, &stale, chapter, first, &first_key).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    assert_eq!(
        stage(&mut project, &stale, chapter, first, &command()).unwrap_err(),
        "REVISION_CONFLICT"
    );
    assert_eq!(pending(&project).text, latest);
    let outdated_hash = request(&original, work.revision, ResolveMode::Recover);
    assert!(project.resolve_draft(&outdated_hash).is_err());
    check_database(&db, &before_replay);

    let revert_key = command();
    stage(&mut project, &work, chapter, disk, &revert_key).unwrap();
    check_expiry(&db, &updated, "reverted");
    check_checkpoint_count(&db, 1, 0);
    let reverted = database_state(&db);
    stage(&mut project, &work, chapter, disk, &revert_key).unwrap();
    stage(&mut project, &work, chapter, first, &first_key).unwrap();
    check_database(&db, &reverted);
    assert!(project.view().unwrap().drafts.is_empty());

    let last_key = command();
    stage(&mut project, &work, chapter, latest, &last_key).unwrap();
    let next = pending(&project);
    assert_ne!(next.id, updated.id);
    // A direct save can replace the staged text with a different editor buffer.
    let replacement = "已提交替代正文\r\n🎬 ";
    let save_key = command();
    assert_eq!(
        project
            .save_chapter(
                &work.document_id,
                chapter,
                work.revision,
                replacement,
                &save_key
            )
            .unwrap(),
        work.revision + 1
    );
    check_expiry(&db, &next, "saved");
    check_checkpoint_count(&db, 2, 0);
    let after_save = database_state(&db);
    stage(&mut project, &work, chapter, latest, &last_key).unwrap();
    assert_eq!(
        project
            .save_chapter(
                &work.document_id,
                chapter,
                work.revision,
                replacement,
                &save_key
            )
            .unwrap(),
        work.revision + 1
    );
    check_database(&db, &after_save);
    drop(project);
    let reopened = f.open().unwrap();
    assert!(reopened.view().unwrap().drafts.is_empty());
    check_work(&reopened, &work, work.revision + 1, replacement);
}

#[test]
fn matching_hash_and_scope_are_required_and_stale_drafts_remain_copyable() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let left = project.create_work("河岸", &command()).unwrap();
    let a = &left.chapters[0].id;
    let added = project
        .edit_chapters(
            &left.document_id,
            left.revision,
            a,
            &ChapterAction::Create {
                title: "第一章".into(),
            },
            &command(),
        )
        .unwrap();
    let left = added.work;
    let b = &added.selected_id;
    let right = project.create_work("海岸", &command()).unwrap();
    let right = save(&mut project, &right, &right.chapters[0].id, "别部磁盘稿");
    let c = &right.chapters[0].id;
    assert_eq!(left.revision, right.revision);
    let left_key = command();
    stage(&mut project, &left, a, "左章草稿", &left_key).unwrap();
    stage(&mut project, &left, b, "右章草稿", &command()).unwrap();
    stage(&mut project, &right, c, "别部草稿", &command()).unwrap();
    let view = project.view().unwrap();
    assert_eq!(view.drafts.len(), 3);
    let draft = view
        .drafts
        .iter()
        .find(|draft| draft.chapter_id == *a)
        .unwrap();
    let sibling = view
        .drafts
        .iter()
        .find(|draft| draft.chapter_id == *b)
        .unwrap();
    let other = view
        .drafts
        .iter()
        .find(|draft| draft.chapter_id == *c)
        .unwrap();
    assert!(view.drafts.iter().all(|draft| draft.can_restore));
    assert_eq!(sibling.text, "右章草稿");
    assert_eq!(other.text, "别部草稿");

    let db = f.database(OpenFlags::SQLITE_OPEN_READ_ONLY);
    let before = database_state(&db);
    assert_eq!(
        stage(&mut project, &left, b, &draft.text, &left_key).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    assert!(stage(&mut project, &right, a, "跨作品草稿", &command()).is_err());
    for mode in [ResolveMode::Recover, ResolveMode::Disk, ResolveMode::Copy] {
        let mut wrong = request(draft, left.revision, mode);
        wrong.hash = sibling.hash.clone();
        assert!(project.resolve_draft(&wrong).is_err());
        let mut wrong = request(draft, left.revision, mode);
        wrong.chapter_id = b.clone();
        assert!(project.resolve_draft(&wrong).is_err());
        let mut wrong = request(draft, right.revision, mode);
        wrong.document_id = right.document_id.clone();
        wrong.chapter_id = c.clone();
        assert!(project.resolve_draft(&wrong).is_err());
    }
    check_database(&db, &before);

    let advanced = save(&mut project, &left, b, "右章已另存");
    check_expiry(&db, sibling, "saved");
    let view = project.view().unwrap();
    assert_eq!(view.drafts.len(), 2);
    let stale = view
        .drafts
        .iter()
        .find(|value| value.id == draft.id)
        .unwrap();
    assert!(!stale.can_restore);
    assert_eq!(stale.hash, draft.hash);
    assert_eq!(stale.text, draft.text);
    assert!(
        view.drafts
            .iter()
            .any(|value| value.id == other.id && value.can_restore)
    );
    let still_stale = database_state(&db);
    assert!(stage(&mut project, &advanced, a, "拒绝替代旧草稿", &command()).is_err());
    assert_eq!(
        project
            .resolve_draft(&request(stale, advanced.revision, ResolveMode::Recover))
            .unwrap_err(),
        "REVISION_CONFLICT"
    );
    assert_eq!(
        project
            .resolve_draft(&request(stale, left.revision, ResolveMode::Copy))
            .unwrap_err(),
        "REVISION_CONFLICT"
    );
    check_database(&db, &still_stale);

    let already_exported = request(stale, advanced.revision, ResolveMode::Copy);
    let unchanged = project.resolve_draft(&already_exported).unwrap();
    assert_eq!(unchanged.revision, advanced.revision);
    assert_eq!(unchanged.chapters, advanced.chapters);
    let keep_disk = request(other, right.revision, ResolveMode::Disk);
    let unchanged = project.resolve_draft(&keep_disk).unwrap();
    assert_eq!(unchanged.revision, right.revision);
    assert_eq!(unchanged.chapters, right.chapters);
    for sealed in [stale, other] {
        let row = read_checkpoint(&db, &sealed.id);
        assert_eq!(row.status, "discarded");
        assert!(row.slot.is_none());
        assert!(row.recovery_transaction.is_none());
        assert_eq!(row.hash, sealed.hash);
        let buffer: Value = serde_json::from_str(&row.raw).unwrap();
        assert_eq!(buffer["text"], sealed.text);
    }
    assert!(project.view().unwrap().drafts.is_empty());
    drop(project);

    let mut project = f.open().unwrap();
    let resolved = database_state(&db);
    project.resolve_draft(&already_exported).unwrap();
    project.resolve_draft(&keep_disk).unwrap();
    let mut changed_choice = request(other, right.revision, ResolveMode::Copy);
    changed_choice.command_id = keep_disk.command_id.clone();
    assert_eq!(
        project.resolve_draft(&changed_choice).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    check_database(&db, &resolved);
    let later = save(&mut project, &right, c, "别部后续正文");
    let after_edit = database_state(&db);
    assert_eq!(
        project.resolve_draft(&keep_disk).unwrap_err(),
        "REVISION_CONFLICT"
    );
    assert_eq!(
        project.current_work(&right.document_id).unwrap().chapters,
        later.chapters
    );
    check_database(&db, &after_edit);
}

#[test]
fn locked_or_aborted_transactions_leave_the_last_durable_draft_retryable() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("暂存故障", &command()).unwrap();
    let chapter = &work.chapters[0].id;
    let second = project
        .create_work("同事务架构的另一部作品", &command())
        .unwrap();
    let other = &second.chapters[0].id;
    let draft_text = "上一份暂存稿\r\n🌙 ";
    stage(&mut project, &work, chapter, draft_text, &command()).unwrap();
    let original = pending(&project);
    let replacement_key = command();
    let replacement = "更新的暂存稿\n🎬 ";
    let recover = request(&original, work.revision, ResolveMode::Recover);
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
    let before = database_state(&db);
    db.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert_eq!(
        stage(&mut project, &second, other, replacement, &replacement_key).unwrap_err(),
        "PROJECT_BUSY"
    );
    assert_eq!(project.resolve_draft(&recover).unwrap_err(), "PROJECT_BUSY");
    db.execute_batch("ROLLBACK").unwrap();
    check_database(&db, &before);

    db.execute_batch(
        "CREATE TRIGGER test_abort_checkpoint AFTER UPDATE OF status ON edit_sessions
         WHEN OLD.status='open' AND NEW.status='closed'
         BEGIN SELECT RAISE(ABORT, 'synthetic checkpoint failure'); END;",
    )
    .unwrap();
    let failing = database_state(&db);
    assert_eq!(
        stage(&mut project, &work, chapter, replacement, &command()).unwrap_err(),
        "MIGRATION_SQL_FAILED"
    );
    check_database(&db, &failing);
    assert_eq!(
        stage(&mut project, &second, other, replacement, &replacement_key).unwrap_err(),
        "MIGRATION_SQL_FAILED"
    );
    check_database(&db, &failing);
    assert_eq!(
        project.resolve_draft(&recover).unwrap_err(),
        "MIGRATION_SQL_FAILED"
    );
    check_database(&db, &failing);
    db.execute_batch("DROP TRIGGER test_abort_checkpoint")
        .unwrap();
    check_database(&db, &before);
    drop(project);

    let mut project = f.open().unwrap();
    let draft = pending(&project);
    assert_eq!(draft.id, original.id);
    assert_eq!(draft.hash, original.hash);
    assert_eq!(draft.text, draft_text);
    let recovered = project.resolve_draft(&recover).unwrap();
    assert_eq!(recovered.revision, work.revision + 1);
    assert_eq!(recovered.chapters[0].text, draft_text);
    stage(&mut project, &second, other, replacement, &replacement_key).unwrap();
    let new_draft = pending(&project);
    assert_eq!(new_draft.chapter_id, *other);
    assert_eq!(new_draft.text, replacement);
}

#[test]
fn tampered_payload_rejects_reads_and_resolution_until_the_fixture_is_repaired() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("受损草稿", &command()).unwrap();
    let chapter = &work.chapters[0].id;
    stage(&mut project, &work, chapter, "需要保留的原草稿", &command()).unwrap();
    let draft = pending(&project);
    let db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
    let original = read_checkpoint(&db, &draft.id);
    let clean = database_state(&db);

    // Trailing whitespace keeps valid, equivalent JSON but invalidates the digest.
    assert_eq!(
        db.execute(
            "UPDATE save_checkpoints SET buffer_json=buffer_json || ' ' WHERE id=?1",
            [&draft.id]
        )
        .unwrap(),
        1
    );
    let damaged = database_state(&db);
    assert!(project.view().is_err());
    for mode in [ResolveMode::Recover, ResolveMode::Disk, ResolveMode::Copy] {
        assert!(
            project
                .resolve_draft(&request(&draft, work.revision, mode))
                .is_err()
        );
    }
    assert!(stage(&mut project, &work, chapter, "不能覆盖", &command()).is_err());
    assert!(
        project
            .save_chapter(
                &work.document_id,
                chapter,
                work.revision,
                "不能绕过校验",
                &command()
            )
            .is_err()
    );
    check_database(&db, &damaged);

    // A self-consistent payload still needs to match the current chapter baseline.
    let mut buffer: Value = serde_json::from_str(&original.raw).unwrap();
    buffer["base_text_hash"] = Value::String("0".repeat(64));
    let wrong_base = buffer.to_string();
    assert_eq!(
        db.execute(
            "UPDATE save_checkpoints SET buffer_json=?1, buffer_hash=?2 WHERE id=?3",
            params![wrong_base, digest(&wrong_base), draft.id],
        )
        .unwrap(),
        1
    );
    let mismatched = pending(&project);
    assert_eq!(mismatched.text, draft.text);
    assert_eq!(mismatched.base_revision, work.revision);
    assert!(!mismatched.can_restore);
    let wrong_baseline = database_state(&db);
    assert_eq!(
        project
            .resolve_draft(&request(&mismatched, work.revision, ResolveMode::Recover))
            .unwrap_err(),
        "REVISION_CONFLICT"
    );
    check_database(&db, &wrong_baseline);

    assert_eq!(
        db.execute(
            "UPDATE save_checkpoints SET buffer_json=?1, buffer_hash=?2 WHERE id=?3",
            params![original.raw, original.hash, draft.id],
        )
        .unwrap(),
        1
    );
    check_database(&db, &clean);
    drop(project);
    let reopened = f.open().unwrap();
    let repaired = pending(&reopened);
    assert_eq!(repaired.id, draft.id);
    assert_eq!(repaired.hash, draft.hash);
    assert_eq!(repaired.text, draft.text);
}

fn without_receipt(db: &mut Connection, key: &str, try_replay: impl FnOnce() -> String) {
    let before = database_state(db);
    db.execute_batch(
        "CREATE TEMP TABLE qa_saved_receipt AS SELECT * FROM command_receipts WHERE 0",
    )
    .unwrap();
    assert_eq!(
        db.execute(
            "INSERT INTO temp.qa_saved_receipt SELECT * FROM command_receipts WHERE command_id=?1",
            [key],
        )
        .unwrap(),
        1
    );
    inject_damage(
        db,
        "trg_command_receipt_immutable_delete",
        "DELETE FROM command_receipts WHERE command_id=?1",
        key,
    );
    let missing = database_state(db);
    assert_eq!(try_replay(), "HISTORY_INVALID");
    check_database(db, &missing);
    assert_eq!(
        db.execute(
            "INSERT INTO command_receipts SELECT * FROM temp.qa_saved_receipt",
            []
        )
        .unwrap(),
        1
    );
    db.execute_batch("DROP TABLE temp.qa_saved_receipt")
        .unwrap();
    check_database(db, &before);
}

#[test]
fn existing_checkpoint_operations_cannot_be_reapplied_without_original_receipts() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("暂存收据", &command()).unwrap();
    let chapter = &work.chapters[0].id;
    let text = "收据对应的暂存稿";
    let key = command();
    stage(&mut project, &work, chapter, text, &key).unwrap();
    let mut db = f.database(OpenFlags::SQLITE_OPEN_READ_WRITE);
    without_receipt(&mut db, &key, || {
        stage(&mut project, &work, chapter, text, &key).unwrap_err()
    });
    let draft = pending(&project);
    let recover = request(&draft, work.revision, ResolveMode::Recover);
    let recovered = project.resolve_draft(&recover).unwrap();
    without_receipt(&mut db, &recover.command_id, || {
        project.resolve_draft(&recover).unwrap_err()
    });
    drop(project);

    let mut project = f.open().unwrap();
    let stable = database_state(&db);
    stage(&mut project, &work, chapter, text, &key).unwrap();
    let replayed = project.resolve_draft(&recover).unwrap();
    assert_eq!(replayed.revision, recovered.revision);
    assert_eq!(replayed.chapters, recovered.chapters);
    assert!(project.view().unwrap().drafts.is_empty());
    check_database(&db, &stable);
}

#[test]
fn consecutive_recoveries_preserve_both_previous_texts_and_replay_the_live_work() {
    let f = Fixture::new();
    let mut project = f.create().unwrap();
    let work = project.create_work("接连恢复", &command()).unwrap();
    let doc = &work.document_id;
    let chapter = &work.chapters[0].id;
    let disk = "原磁盘稿\r\n🛶 ";
    let work = save(&mut project, &work, chapter, disk);
    let first_text = "找回第一稿\r\n🌙\t ";
    let second_text = "立即找回下一稿\n🎬 ";
    stage(&mut project, &work, chapter, first_text, &command()).unwrap();
    let first = pending(&project);
    let first_request = request(&first, work.revision, ResolveMode::Recover);
    let first_saved = project.resolve_draft(&first_request).unwrap();
    assert_eq!(first_saved.revision, work.revision + 1);
    assert_eq!(first_saved.chapters[0].text, first_text);
    stage(&mut project, &first_saved, chapter, second_text, &command()).unwrap();
    let second = pending(&project);
    assert_ne!(second.id, first.id);
    let second_request = request(&second, first_saved.revision, ResolveMode::Recover);
    let second_saved = project.resolve_draft(&second_request).unwrap();
    assert_eq!(second_saved.revision, first_saved.revision + 1);
    assert_eq!(second_saved.chapters[0].text, second_text);
    assert!(project.view().unwrap().drafts.is_empty());
    drop(project);

    let db = f.database(OpenFlags::SQLITE_OPEN_READ_ONLY);
    check_checkpoint_count(&db, 2, 0);
    for recovered in [&first, &second] {
        let row = read_checkpoint(&db, &recovered.id);
        assert_eq!(row.status, "consumed");
        assert_eq!(row.hash, recovered.hash);
        assert!(row.slot.is_none());
        assert!(ids::valid_id(row.recovery_transaction.as_deref().unwrap()));
    }
    let mut project = f.open().unwrap();
    let rows = project.history_list(doc, chapter).unwrap();
    let snapshot = |kind: &str, revision| {
        &rows
            .iter()
            .find(|row| row.entry.kind == kind && row.entry.revision == revision)
            .unwrap()
            .entry
            .id
    };
    for kind in ["pre_restore", "post_restore"] {
        assert_eq!(rows.iter().filter(|row| row.entry.kind == kind).count(), 2);
    }
    let first_pre = snapshot("pre_restore", work.revision);
    let second_pre = snapshot("pre_restore", first_saved.revision);
    for (id, text) in [
        (first_pre, disk),
        (snapshot("post_restore", first_saved.revision), first_text),
        (second_pre, first_text),
        (snapshot("post_restore", second_saved.revision), second_text),
    ] {
        assert_eq!(project.history_preview(doc, chapter, id).unwrap(), text);
    }
    let stable = database_state(&db);
    let replayed = project.resolve_draft(&first_request).unwrap();
    assert_eq!(replayed.revision, second_saved.revision);
    assert_eq!(replayed.chapters, second_saved.chapters);
    project.resolve_draft(&second_request).unwrap();
    check_database(&db, &stable);

    let back = project
        .restore_version(
            doc,
            chapter,
            second_saved.revision,
            second_pre,
            first_text,
            &command(),
        )
        .unwrap();
    assert_eq!(back.revision, second_saved.revision + 1);
    assert_eq!(back.chapters[0].text, first_text);
}
