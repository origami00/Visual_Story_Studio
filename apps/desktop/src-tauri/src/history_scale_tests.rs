//! P0-06-VERSION-HISTORY F03: opt-in load evidence against real Development services.
//!
//! Parent registration (by the integrating owner):
//! #[path = "history_scale_tests.rs"] mod history_scale_tests;
//! Run the ignored test explicitly, with --ignored --nocapture --test-threads=1.
//! No latency threshold is asserted. This is not a renderer or process-startup test.
use super::*;
use crate::chapters::ChapterAction;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env,
    path::Path,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const CHAPTERS: usize = 120;
const LONG_CHINESE_CHARACTERS: usize = 100_000;
const SMALL_EDITS: usize = 500;
const NAMED_VERSIONS: usize = 50;

fn log(event: &str, scope: &str, data: Value) {
    eprintln!(
        "{}",
        json!({
            "schema":"vss.history_scale.v1", "taskId":"P0-06-VERSION-HISTORY", "role":"F03",
            "event":event, "scope":scope,
            "unixMs":SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis(),
            "data":data,
        })
    );
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

fn hash(text: &[u8]) -> String {
    format!("{:x}", Sha256::digest(text))
}

fn same_body(actual: &str, expected: &str, label: &str) {
    // Never let an assertion failure dump a manuscript into a test log.
    assert_eq!(actual.len(), expected.len(), "{label}: UTF-8 length");
    assert_eq!(
        hash(actual.as_bytes()),
        hash(expected.as_bytes()),
        "{label}: SHA-256"
    );
    assert!(
        actual.as_bytes() == expected.as_bytes(),
        "{label}: body bytes"
    );
}

fn stats(samples: &[f64]) -> Value {
    assert!(!samples.is_empty());
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let percentile = |p: f64| sorted[((sorted.len() as f64 * p).ceil() as usize).saturating_sub(1)];
    json!({
        "count":sorted.len(), "minMs":sorted[0], "p50Ms":percentile(0.5),
        "p95Ms":percentile(0.95), "maxMs":sorted[sorted.len()-1],
        "meanMs":sorted.iter().sum::<f64>() / sorted.len() as f64,
        "samplesMs":samples,
    })
}

fn native<T>(label: &str, samples: &mut Vec<f64>, action: impl FnOnce() -> Result<T, String>) -> T {
    let started = Instant::now();
    let result = action();
    let elapsed = ms(started);
    samples.push(elapsed);
    match result {
        Ok(value) => value,
        Err(_) => {
            log(
                "service_failed",
                "native_project_service",
                json!({"label":label,"wallMs":elapsed}),
            );
            panic!("{label} failed; see the retained synthetic fixture path in the JSON log")
        }
    }
}

struct ScaleFixture {
    retained: PathBuf,
    profile: PathBuf,
    root: PathBuf,
}

fn regular_directory(path: &Path) {
    let meta = fs::symlink_metadata(path).expect("scale output ancestor must exist");
    assert!(
        meta.is_dir() && !meta.file_type().is_symlink(),
        "scale output must be an ordinary directory"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        assert_eq!(
            meta.file_attributes() & 0x400,
            0,
            "scale output must not traverse a reparse point"
        );
    }
}

impl ScaleFixture {
    fn new() -> Self {
        let explicit = env::var_os("VSS_HISTORY_SCALE_OUTPUT").map(PathBuf::from);
        let temp = if let Some(parent) = &explicit {
            assert!(
                parent.is_absolute(),
                "VSS_HISTORY_SCALE_OUTPUT must be an absolute existing empty directory"
            );
            for ancestor in parent.ancestors() {
                regular_directory(ancestor);
            }
            assert!(
                fs::read_dir(parent).unwrap().next().is_none(),
                "VSS_HISTORY_SCALE_OUTPUT must already be empty"
            );
            let canonical = fs::canonicalize(parent).unwrap();
            tempfile::Builder::new()
                .prefix("vss-history-scale-")
                .tempdir_in(canonical)
                .unwrap()
        } else {
            tempfile::Builder::new()
                .prefix("vss-history-scale-")
                .tempdir()
                .unwrap()
        };
        // Keep immediately: assertions, panics, interrupted services and a failed
        // load must all leave the database and profile available for inspection.
        // The test never recursively deletes or moves any output directory.
        let retained = temp.keep();
        log(
            "fixture_allocated",
            "fixture",
            json!({"retainedPath":retained,"retained":true}),
        );
        let profile = retained.join("synthetic-bindings");
        let root = retained.join("合成负载项目");
        fs::create_dir(&profile).unwrap();
        fs::create_dir(&root).unwrap();
        log(
            "fixture_retained",
            "fixture",
            json!({
                "retainedPath":retained, "projectPath":root, "profilePath":profile,
                "explicitOutputParent":explicit.is_some(), "retained":true,
                "note":"Always retained, including on failure. No existing project or user profile is opened.",
            }),
        );
        Self {
            retained,
            profile,
            root,
        }
    }

    fn create(&self) -> Result<Project, String> {
        Project::create(
            &self.profile,
            FolderGuard::open(&self.root)?,
            "F03 合成历史负载",
        )
    }

    fn open(&self) -> Result<Project, String> {
        Project::open(&self.profile, FolderGuard::open(&self.root)?, None)
    }

    fn database(&self) -> Connection {
        Connection::open_with_flags(
            self.root.join("data/project.sqlite3"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap()
    }

    fn sizes(&self) -> Value {
        let mut sizes = serde_json::Map::new();
        for name in [
            "project.sqlite3",
            "project.sqlite3-wal",
            "project.sqlite3-shm",
            "project.sqlite3-journal",
        ] {
            match fs::metadata(self.root.join("data").join(name)) {
                Ok(meta) => {
                    sizes.insert(name.into(), json!({"bytes":meta.len()}));
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    sizes.insert(name.into(), json!({"absent":true}));
                }
                Err(_) => panic!("cannot inspect retained synthetic database file size"),
            }
        }
        Value::Object(sizes)
    }
}

struct ExpectedChapter {
    id: String,
    title: String,
    body: String,
}

fn inspect_bodies(db: &Connection, document: &str, expected: &[ExpectedChapter]) -> Value {
    let started = Instant::now();
    let mut statement = db.prepare(
        "SELECT i.id,COALESCE(s.title,'第一章'),CAST(json_extract(b.content_json,'$.text') AS BLOB)
         FROM document_items i
         LEFT JOIN document_sections s ON s.id=i.section_id AND s.document_id=i.document_id
         JOIN content_blocks b ON b.id=i.standalone_content_block_id AND b.owner_document_id=i.document_id
         WHERE i.document_id=?1 AND b.deleted_at IS NULL ORDER BY COALESCE(s.sort_order,0)"
    ).unwrap();
    let mut rows = statement.query([document]).unwrap();
    let mut aggregate = Sha256::new();
    let mut total_bytes = 0_usize;
    for chapter in expected {
        let row = rows
            .next()
            .unwrap()
            .expect("expected synthetic chapter is missing on disk");
        let id: String = row.get(0).unwrap();
        let title: String = row.get(1).unwrap();
        let body: Vec<u8> = row.get(2).unwrap();
        assert!(id == chapter.id, "chapter ordering or identity changed");
        assert!(title == chapter.title, "synthetic chapter title changed");
        assert_eq!(body.len(), chapter.body.len(), "disk body UTF-8 length");
        assert_eq!(
            hash(&body),
            hash(chapter.body.as_bytes()),
            "disk body SHA-256"
        );
        assert!(
            body.as_slice() == chapter.body.as_bytes(),
            "disk body differs"
        );
        aggregate.update(id.as_bytes());
        aggregate.update((body.len() as u64).to_le_bytes());
        aggregate.update(&body);
        total_bytes += body.len();
    }
    assert!(
        rows.next().unwrap().is_none(),
        "unexpected extra synthetic chapter"
    );
    json!({"chapters":expected.len(),"utf8Bytes":total_bytes,
        "orderedBodySha256":format!("{:x}",aggregate.finalize()),"wallMs":ms(started),
        "timingScope":"SQL read, decoding, comparison, SHA-256 and aggregate digest; not isolated SQLite execution."})
}

fn inspect_stage(
    f: &ScaleFixture,
    label: &str,
    committed: i64,
    documents: &[(&str, &[ExpectedChapter])],
) {
    let started = Instant::now();
    let db = f.database();
    let application_id: i64 = db
        .query_row("PRAGMA application_id", [], |row| row.get(0))
        .unwrap();
    assert_eq!(application_id, 0x56535344);
    let integrity_started = Instant::now();
    let integrity: String = db
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    let integrity_ms = ms(integrity_started);
    let foreign_started = Instant::now();
    let mut fk = db.prepare("PRAGMA foreign_key_check").unwrap();
    assert!(
        fk.query([]).unwrap().next().unwrap().is_none(),
        "foreign key violations in synthetic database"
    );
    let foreign_ms = ms(foreign_started);
    let primitive_started = Instant::now();
    let (receipts, operations, sessions, linked, wrong_environment): (i64,i64,i64,i64,i64) = db.query_row(
        "SELECT (SELECT count(*) FROM command_receipts),(SELECT count(*) FROM edit_operations),
          (SELECT count(*) FROM edit_sessions),
          (SELECT count(*) FROM command_receipts r JOIN edit_operations o ON o.id=r.operation_id
            AND o.command_id=r.command_id AND o.operation_type=r.command_type
            AND o.project_id=r.project_id AND o.environment_id=r.environment_id
            AND o.transaction_id=r.transaction_id AND o.operation_group_id=r.operation_group_id
            AND o.session_id=r.session_id
            JOIN edit_sessions s ON s.id=r.session_id AND s.id=o.session_id
            AND s.project_id=r.project_id AND s.environment_id=r.environment_id AND s.status='closed'),
          (SELECT count(*) FROM command_receipts WHERE environment_id!='development')",
        [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?))
    ).unwrap();
    let receipt_primitive_ms = ms(primitive_started);
    assert_eq!(
        (receipts, operations, sessions, linked),
        (committed, committed, committed, committed),
        "complete sealed native commands"
    );
    assert_eq!(wrong_environment, 0);
    let page_count: i64 = db
        .query_row("PRAGMA page_count", [], |row| row.get(0))
        .unwrap();
    let page_size: i64 = db
        .query_row("PRAGMA page_size", [], |row| row.get(0))
        .unwrap();
    let free_pages: i64 = db
        .query_row("PRAGMA freelist_count", [], |row| row.get(0))
        .unwrap();
    let schema: i64 = db
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    let journal: String = db
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    let (snapshot_rows, snapshot_json_bytes, operation_json_bytes): (i64,i64,i64) = db.query_row(
        "SELECT (SELECT count(*) FROM revisions),
          (SELECT COALESCE(sum(length(CAST(snapshot_json AS BLOB))),0) FROM revisions),
          (SELECT COALESCE(sum(length(CAST(operation_data_json AS BLOB))+length(CAST(inverse_data_json AS BLOB))),0) FROM edit_operations)",
        [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))
    ).unwrap();
    let bodies: Vec<_> = documents
        .iter()
        .map(|(doc, expected)| inspect_bodies(&db, doc, expected))
        .collect();
    log(
        "disk_stage",
        "sqlite_read_only_validation",
        json!({
            "stage":label,"files":f.sizes(),"schemaVersion":schema,"journalMode":journal,
            "pageCount":page_count,"pageSize":page_size,"freePages":free_pages,
            "logicalAllocatedBytes":page_count*page_size,"receiptCount":receipts,"linkedClosedCommands":linked,
            "snapshotRows":snapshot_rows,"snapshotJsonBytes":snapshot_json_bytes,"operationJsonBytes":operation_json_bytes,
            "integrity":"ok","foreignKeyViolations":0,"integrityPrimitiveMs":integrity_ms,
            "foreignKeyPrimitiveMs":foreign_ms,"receiptJoinPrimitiveMs":receipt_primitive_ms,
            "bodyReads":bodies,"inspectionWallMs":ms(started),
            "note":"Independent read-only SQL; these durations are not Project native-service timings. No VACUUM/checkpoint/cache-reset is run.",
        }),
    );
}

fn long_body(base: &str, edits: usize) -> String {
    let mut text = base.to_owned();
    text.extend("甲乙丙丁戊己庚辛壬癸".chars().cycle().take(edits));
    text
}

fn check_work_view(work: &Work, revision: i64, expected: &[ExpectedChapter]) {
    assert_eq!(work.revision, revision);
    assert_eq!(work.chapters.len(), expected.len());
    for (chapter, expected) in work.chapters.iter().zip(expected) {
        assert!(
            chapter.id == expected.id && chapter.title == expected.title && !chapter.archived,
            "chapter identity/order/status"
        );
        same_body(&chapter.text, &expected.body, "native service chapter body");
    }
}

#[test]
#[ignore = "explicit Windows synthetic load: 120 chapters, 100000 Chinese characters, 500 edits and 50 named versions; retains fixture"]
fn history_scale_native_project_120_chapters_500_edits_50_named_versions() {
    let whole_run = Instant::now();
    log(
        "started",
        "methodology",
        json!({
            "status":"in_progress","chapters":CHAPTERS,"initialLongChapterChineseCharacters":LONG_CHINESE_CHARACTERS,
            "smallEdits":SMALL_EDITS,"namedVersions":NAMED_VERSIONS,"minimumRestoreCommands":3,
            "nativeTiming":"Project service call wall clock: authentication/file verification, decoding, command receipt, transaction and synchronous commit; excludes command-id/text construction and later independent inspection.",
            "sqliteTiming":"Read-only SQL primitives are separately labelled; no primitive write loop substitutes for the complete Project service.",
            "lifecycle":"Drop/reopen Project native handles, including recent binding. No OS process is spawned or exited here; window/process relaunch is covered separately by history-performance.mjs.",
            "cache":"OS and SQLite caches are not reset. Ordered samples are procedural warm-load evidence, not controlled cold-cache or release-build benchmarks.",
            "thresholds":"No absolute latency or database-size threshold. Assertions check fixture size, exact bodies, receipt semantics, history reachability and disk consistency.",
            "logging":"Structured JSON on stderr; no body, actor, credential, command payload or user profile content is logged.",
        }),
    );
    let f = ScaleFixture::new();
    let mut lifecycle_ms = Vec::new();
    let mut project = native("create synthetic Project", &mut lifecycle_ms, || f.create());
    let project_id = project.id().to_owned();
    let mut create_ms = Vec::new();
    let mut seed_ms = Vec::new();
    let create_key = command();
    let work = native("create large work", &mut create_ms, || {
        project.create_work("F03 百二十章", &create_key)
    });
    let doc = work.document_id.clone();
    let mut revision = work.revision;
    let mut committed = 1_i64;
    let mut expected = vec![ExpectedChapter {
        id: work.chapters[0].id.clone(),
        title: "第一章".into(),
        body: String::new(),
    }];
    inspect_stage(&f, "one_empty_work", committed, &[(&doc, &expected)]);
    for index in 1..CHAPTERS {
        let key = command();
        let action = ChapterAction::Create {
            title: format!("合成章 {:03}", index + 1),
        };
        let result = native("create chapter", &mut create_ms, || {
            project.edit_chapters(&doc, revision, &expected[index - 1].id, &action, &key)
        });
        assert_eq!(result.work.revision, revision + 1);
        revision += 1;
        committed += 1;
        expected.push(ExpectedChapter {
            id: result.selected_id,
            title: format!("合成章 {:03}", index + 1),
            body: String::new(),
        });
    }
    let base = "潮".repeat(LONG_CHINESE_CHARACTERS);
    assert_eq!(base.chars().count(), LONG_CHINESE_CHARACTERS);
    for (index, chapter) in expected.iter_mut().enumerate() {
        chapter.body = if index == 0 {
            base.clone()
        } else {
            format!("　合成章 {index:03}。\r\n\nUnicode 𠮷 e\u{301} 👩‍💻\t  ")
        };
        let key = command();
        let next = native("seed chapter body", &mut seed_ms, || {
            project.save_chapter(&doc, &chapter.id, revision, &chapter.body, &key)
        });
        assert_eq!(next, revision + 1);
        revision = next;
        committed += 1;
    }
    check_work_view(&project.current_work(&doc).unwrap(), revision, &expected);
    inspect_stage(
        &f,
        "120_chapters_seeded_100000_chinese",
        committed,
        &[(&doc, &expected)],
    );
    log(
        "chapter_creation_and_seed",
        "native_project_service",
        json!({"createCalls":stats(&create_ms),"saveCalls":stats(&seed_ms)}),
    );

    let long_chapter = expected[0].id.clone();
    let small_start_revision = revision;
    let mut edit_ms = Vec::new();
    let mut replay_ms = Vec::new();
    let mut last_save_command = String::new();
    for index in 1..=SMALL_EDITS {
        let body = long_body(&base, index);
        let key = command();
        let next = native("one-character edit of long chapter", &mut edit_ms, || {
            project.save_chapter(&doc, &long_chapter, revision, &body, &key)
        });
        assert_eq!(next, revision + 1);
        revision = next;
        committed += 1;
        expected[0].body = body;
        last_save_command = key;
        if index % 50 == 0 {
            log(
                "small_edit_progress",
                "native_project_service",
                json!({"completed":index,"documentRevision":revision,"lastWallMs":edit_ms.last()}),
            );
        }
    }
    let repeated = native("replay latest save receipt", &mut replay_ms, || {
        project.save_chapter(
            &doc,
            &long_chapter,
            revision - 1,
            &expected[0].body,
            &last_save_command,
        )
    });
    assert_eq!(repeated, revision);
    inspect_stage(
        &f,
        "500_small_edits_and_receipt_replay",
        committed,
        &[(&doc, &expected)],
    );
    log(
        "small_edit_summary",
        "native_project_service",
        json!({"calls":stats(&edit_ms),"receiptReplay":stats(&replay_ms)}),
    );

    let mut secondary_create_ms = Vec::new();
    let second_create_key = command();
    let second = native(
        "create independent naming work",
        &mut secondary_create_ms,
        || project.create_work("F03 独立命名样本", &second_create_key),
    );
    committed += 1;
    let second_doc = second.document_id.clone();
    let second_chapter = second.chapters[0].id.clone();
    let mut second_revision = second.revision;
    let mut second_expected = vec![ExpectedChapter {
        id: second_chapter.clone(),
        title: "第一章".into(),
        body: String::new(),
    }];
    let mut named = Vec::new();
    let mut named_save_ms = Vec::new();
    let mut named_ms = Vec::new();
    for index in 1..=NAMED_VERSIONS {
        let body = format!("　独立版本 {index:03}。\n保存边界与 Unicode 𠮷 e\u{301} 👩‍💻\r\n\t  ");
        let save_key = command();
        let next = native("save independent naming work", &mut named_save_ms, || {
            project.save_chapter(
                &second_doc,
                &second_chapter,
                second_revision,
                &body,
                &save_key,
            )
        });
        assert_eq!(next, second_revision + 1);
        second_revision = next;
        committed += 1;
        let key = command();
        let title = format!("合成命名版本 {index:03}");
        let id = native("create named version", &mut named_ms, || {
            project.name_version(
                &second_doc,
                &second_chapter,
                second_revision,
                &title,
                "F03 synthetic load",
                &key,
            )
        });
        committed += 1;
        if index == NAMED_VERSIONS {
            let replayed = native("replay named-version receipt", &mut replay_ms, || {
                project.name_version(
                    &second_doc,
                    &second_chapter,
                    second_revision,
                    &title,
                    "F03 synthetic load",
                    &key,
                )
            });
            assert_eq!(replayed, id);
        }
        second_expected[0].body = body.clone();
        named.push((id, body));
    }
    inspect_stage(
        &f,
        "50_named_versions_on_independent_work",
        committed,
        &[(&doc, &expected), (&second_doc, &second_expected)],
    );
    log(
        "named_version_summary",
        "native_project_service",
        json!({"workCreate":stats(&secondary_create_ms),"saveCalls":stats(&named_save_ms),"nameCalls":stats(&named_ms)}),
    );

    let mut list_ms = Vec::new();
    let mut list = Vec::new();
    for _ in 0..5 {
        list = native("load long-chapter history list", &mut list_ms, || {
            project.history_list(&doc, &long_chapter)
        });
    }
    let mut automatic: Vec<_> = list
        .iter()
        .flat_map(|row| std::iter::once(&row.entry).chain(row.edits.iter()))
        .filter(|entry| {
            entry.kind == "automatic"
                && entry.id.starts_with("op:")
                && entry.revision > small_start_revision
                && entry.revision <= revision
        })
        .map(|entry| (entry.id.clone(), entry.revision))
        .collect();
    automatic.sort_by_key(|(_, revision)| *revision);
    assert!(
        automatic.len() >= 4,
        "expected independently previewable automatic delta history"
    );
    let named_list = native("load fifty named versions", &mut list_ms, || {
        project.history_list(&second_doc, &second_chapter)
    });
    assert_eq!(
        named_list
            .iter()
            .flat_map(|row| std::iter::once(&row.entry).chain(row.edits.iter()))
            .filter(|entry| entry.kind == "manual")
            .count(),
        NAMED_VERSIONS
    );
    log(
        "history_list_summary",
        "native_project_service",
        json!({
            "calls":stats(&list_ms),"mainGroupedRows":list.len(),"mainFlattenedEntries":list.iter().map(|row|1+row.edits.len()).sum::<usize>(),
            "mainAutomaticDeltaEntries":automatic.len(),"namedWorkRows":named_list.len(),
            "note":"Grouping is expanded before choosing the oldest/latest op: delta. A materialized automatic checkpoint may replace the same-revision op in the list.",
        }),
    );
    let oldest = automatic.first().unwrap().clone();
    let latest = automatic.last().unwrap().clone();
    let mut preview_ms = Vec::new();
    for (label, (id, version_revision)) in [
        ("oldest automatic delta", &oldest),
        ("latest automatic delta", &latest),
    ] {
        let edit_count = usize::try_from(version_revision - small_start_revision).unwrap();
        let expected_preview = long_body(&base, edit_count);
        for sample in 0..3 {
            let text = native(label, &mut preview_ms, || {
                project.history_preview(&doc, &long_chapter, id)
            });
            same_body(&text, &expected_preview, label);
            log(
                "automatic_preview",
                "native_project_service",
                json!({"label":label,"sample":sample+1,"versionRevision":version_revision,
                "editCount":edit_count,"utf8Bytes":text.len(),"sha256":hash(text.as_bytes()),"wallMs":preview_ms.last()}),
            );
        }
    }
    for index in [0, NAMED_VERSIONS / 2, NAMED_VERSIONS - 1] {
        let (id, expected_preview) = &named[index];
        let text = native(
            "named oldest/middle/latest preview",
            &mut preview_ms,
            || project.history_preview(&second_doc, &second_chapter, id),
        );
        same_body(&text, expected_preview, "independent named preview");
    }
    log(
        "history_preview_summary",
        "native_project_service",
        json!({"calls":stats(&preview_ms)}),
    );

    let recent: Vec<_> = automatic
        .iter()
        .rev()
        .filter(|(_, r)| *r < revision)
        .take(3)
        .cloned()
        .collect();
    assert_eq!(recent.len(), 3);
    let mut restore_ms = Vec::new();
    for (id, version_revision) in recent {
        let preview = long_body(
            &base,
            usize::try_from(version_revision - small_start_revision).unwrap(),
        );
        let key = command();
        let before = revision;
        let restored = native(
            "consecutive recent-version restore",
            &mut restore_ms,
            || project.restore_version(&doc, &long_chapter, before, &id, &preview, &key),
        );
        assert_eq!(restored.revision, before + 1);
        revision = restored.revision;
        committed += 1;
        expected[0].body = preview.clone();
        check_work_view(&restored, revision, &expected);
        let replayed = native("replay restore receipt", &mut replay_ms, || {
            project.restore_version(&doc, &long_chapter, before, &id, &preview, &key)
        });
        check_work_view(&replayed, revision, &expected);
        log(
            "restored_recent_version",
            "native_project_service",
            json!({"sourceRevision":version_revision,"newRevision":revision,
            "utf8Bytes":preview.len(),"sha256":hash(preview.as_bytes()),"restoreWallMs":restore_ms.last()}),
        );
    }
    check_work_view(
        &project.current_work(&second_doc).unwrap(),
        second_revision,
        &second_expected,
    );
    inspect_stage(
        &f,
        "three_consecutive_restores_and_receipt_replays",
        committed,
        &[(&doc, &expected), (&second_doc, &second_expected)],
    );
    log(
        "restore_summary",
        "native_project_service",
        json!({"restoreCalls":stats(&restore_ms),"allReceiptReplays":stats(&replay_ms)}),
    );

    let close_started = Instant::now();
    drop(project);
    log(
        "closed_project_handles",
        "native_lifecycle",
        json!({"wallMs":ms(close_started),"processExit":false,"files":f.sizes()}),
    );
    inspect_stage(
        &f,
        "closed_before_reopen",
        committed,
        &[(&doc, &expected), (&second_doc, &second_expected)],
    );
    let reopened = native(
        "open Project after releasing native handles",
        &mut lifecycle_ms,
        || f.open(),
    );
    assert_eq!(reopened.id(), project_id);
    let mut view_ms = Vec::new();
    let view = native("complete Project view after reopen", &mut view_ms, || {
        reopened.view()
    });
    assert_eq!(view.works.len(), 2);
    check_work_view(
        view.works
            .iter()
            .find(|work| work.document_id == doc)
            .unwrap(),
        revision,
        &expected,
    );
    check_work_view(
        view.works
            .iter()
            .find(|work| work.document_id == second_doc)
            .unwrap(),
        second_revision,
        &second_expected,
    );
    let preview = native(
        "oldest automatic delta after restore and reopen",
        &mut preview_ms,
        || reopened.history_preview(&doc, &long_chapter, &oldest.0),
    );
    same_body(
        &preview,
        &long_body(
            &base,
            usize::try_from(oldest.1 - small_start_revision).unwrap(),
        ),
        "oldest retained automatic delta after reopen",
    );
    drop(reopened);
    let recent_binding = Binding::read(&f.profile, &project_id).unwrap();
    let recent_opened = native(
        "open Project using its synthetic recent binding",
        &mut lifecycle_ms,
        || {
            Project::open(
                &f.profile,
                FolderGuard::open(&recent_binding.path)?,
                Some(&project_id),
            )
        },
    );
    recent_opened.authorize(&f.profile).unwrap();
    check_work_view(
        &recent_opened.current_work(&doc).unwrap(),
        revision,
        &expected,
    );
    check_work_view(
        &recent_opened.current_work(&second_doc).unwrap(),
        second_revision,
        &second_expected,
    );
    let reopened_named = native(
        "named list after second native reopen",
        &mut list_ms,
        || recent_opened.history_list(&second_doc, &second_chapter),
    );
    assert_eq!(
        reopened_named
            .iter()
            .filter(|row| row.entry.kind == "manual")
            .count(),
        NAMED_VERSIONS
    );
    drop(recent_opened);
    inspect_stage(
        &f,
        "final_after_two_native_reopens",
        committed,
        &[(&doc, &expected), (&second_doc, &second_expected)],
    );
    log(
        "completed",
        "load_evidence",
        json!({
            "status":"validation","retainedPath":f.retained,"retained":true,"wallMs":ms(whole_run),
            "mainChapters":expected.len(),"longChapterUnicodeCharacters":expected[0].body.chars().count(),
            "smallEdits":SMALL_EDITS,"namedVersions":NAMED_VERSIONS,"restoreCommands":restore_ms.len(),
            "committedSealedCommands":committed,"nativeLifecycleCalls":stats(&lifecycle_ms),"reopenViewCalls":stats(&view_ms),
            "historyListCalls":stats(&list_ms),"historyPreviewCalls":stats(&preview_ms),"receiptReplayCalls":stats(&replay_ms),
            "processExitCount":0,"nativeHandleReopenCount":2,"files":f.sizes(),
            "note":"Functional assertions and ignored load completed; independent review remains required. No release latency, OS process restart or UI performance claim.",
        }),
    );
}
