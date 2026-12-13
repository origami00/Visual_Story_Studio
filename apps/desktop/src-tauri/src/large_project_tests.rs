//! Synthetic on-disk project shared by the native and renderer load tests.
//! The bulk prose seed mimics a local import. Measured edits use production
//! D10 commands, not timed fixture inserts or a simulated storage service.
use crate::{bootstrap, ids, manuscripts, project, save, screenplay, studio_tests};
use rusqlite::{
    Connection, params,
    trace::{TraceEvent, TraceEventCodes},
};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Instant,
};

fn id() -> String {
    ids::new_id().unwrap()
}
fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}
fn load_shape() -> (usize, usize, usize) {
    match std::env::var("VSS_LARGE_PROJECT_SCALE").as_deref() {
        Err(_) | Ok("standard") => (8, 36, 6),
        Ok("extended") => (12, 80, 8),
        Ok(_) => panic!("VSS_LARGE_PROJECT_SCALE must be standard or extended"),
    }
}
const LINES: usize = 12;
struct Fixture {
    _dir: tempfile::TempDir,
    path: PathBuf,
    db: Connection,
    project: String,
    actor: String,
    document: String,
    first: String,
    body_bytes: usize,
}
impl Fixture {
    fn new(works: usize, chapters: usize, scripts: usize, large: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("data")).unwrap();
        let path = dir.path().join("data/project.sqlite3");
        let project = id();
        let actor = id();
        bootstrap::initialize(dir.path(), &path, &project, "合成事件项目").unwrap();
        let mut db = studio_tests::migrate_and_connect(dir.path(), &path, &project);
        let mut document = String::new();
        let mut first = String::new();
        let mut body_bytes = 0;
        for w in 0..works {
            let work = save::create_work(
                &mut db,
                &project,
                &actor,
                &format!("合成卷 {:02}", w + 1),
                &id(),
            )
            .unwrap();
            document = work.document_id.clone();
            first = work.chapters[0].id.clone();
            let tx = db.transaction().unwrap();
            let now = ids::now_ms();
            for c in 0..chapters {
                let section = id();
                let long = w + 1 == works && c == 0;
                let repeated = if !large {
                    10
                } else if long {
                    20000
                } else {
                    135
                };
                let body = format!(
                    "合成检索标记 {w}/{c} {}",
                    if long {
                        "山川映雪🌊".repeat(repeated)
                    } else {
                        "山下看潮声，纸上记星河。\r\n".repeat(repeated)
                    }
                );
                body_bytes += body.len();
                tx.execute("INSERT INTO document_sections(id,document_id,title,sort_order,metadata_json,created_at,updated_at)
                    VALUES(?1,?2,?3,?4,'{\"vssChapter\":1,\"archived\":false}',?5,?5)",
                    params![section,document,format!("合成章 {:03}",c+1),c as i64,now]).unwrap();
                let block = if c == 0 {
                    work.chapters[0].block_id.clone()
                } else {
                    id()
                };
                if c == 0 {
                    tx.execute(
                        "UPDATE document_items SET section_id=? WHERE id=?",
                        params![section, first],
                    )
                    .unwrap();
                    tx.execute(
                        "UPDATE content_blocks SET content_json=? WHERE id=?",
                        params![json!({"text":body}).to_string(), block],
                    )
                    .unwrap();
                } else {
                    tx.execute("INSERT INTO content_blocks(id,origin_document_id,owner_document_id,block_type,content_json,created_at,updated_at)
                        VALUES(?1,?2,?2,'vss.plain_text.v1',?3,?4,?4)",params![block,document,json!({"text":body}).to_string(),now]).unwrap();
                    tx.execute("INSERT INTO document_items(id,document_id,section_id,item_type,standalone_content_block_id,sort_order,created_at,updated_at)
                        VALUES(?1,?2,?3,'standalone_content',?4,0,?5,?5)",params![id(),document,section,block,now]).unwrap();
                }
            }
            tx.commit().unwrap();
            for s in 0..scripts {
                let script = screenplay::create(
                    &mut db,
                    &project,
                    &actor,
                    &work.id,
                    &format!("合成剧本 {w:02}-{s:02}"),
                    &id(),
                )
                .unwrap();
                let mut lines = script.lines;
                lines[0].text = "外景 合成山路 清晨".into();
                for n in 1..LINES {
                    lines.push(screenplay::Line {
                        key: format!("synthetic-{n}"),
                        kind: "action".into(),
                        text: format!("走过第 {n} 个山口。"),
                        scene: None,
                        speech: None,
                        source_keys: None,
                        read_only: None,
                    })
                }
                let request = screenplay::Request {
                    project_id: project.clone(),
                    work_id: work.id.clone(),
                    document_id: script.document_id,
                    kind: "screenplay".into(),
                    command_id: id(),
                    expected_revision: script.revision,
                    lines,
                };
                screenplay::save(&mut db, &project, &actor, &request).unwrap();
            }
        }
        // Create a recoverable real history entry in the active long chapter.
        let work = manuscripts::get(&db, &project, &document).unwrap();
        let text = work.chapters[0].text.clone() + "史";
        body_bytes += "史".len();
        save::save(
            &mut db,
            &project,
            &actor,
            save::Edit {
                document: &document,
                chapter: Some(&first),
                expected: work.revision,
                text: &text,
                command: &id(),
            },
        )
        .unwrap();
        Self {
            _dir: dir,
            path,
            db,
            project,
            actor,
            document,
            first,
            body_bytes,
        }
    }
    /// Hash the placement identity, order and raw stored JSON of every prose
    /// chapter outside the active edit. CRLF and non-BMP text remain exact.
    fn untouched_prose(&self) -> Vec<u8> {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        let mut stmt=self.db.prepare(
            "SELECT i.document_id,i.id,s.sort_order,b.content_json FROM document_items i
             JOIN document_sections s ON s.id=i.section_id AND s.document_id=i.document_id
             JOIN content_blocks b ON b.id=i.standalone_content_block_id AND b.owner_document_id=i.document_id
             JOIN documents d ON d.id=i.document_id JOIN works w ON w.id=d.work_id
             WHERE w.project_id=?1 AND b.block_type='vss.plain_text.v1' AND i.id<>?2
             ORDER BY i.document_id,s.sort_order,i.id"
        ).unwrap();
        let mut rows = stmt.query(params![self.project, self.first]).unwrap();
        while let Some(row) = rows.next().unwrap() {
            for column in [0, 1, 3] {
                let value = row.get_ref(column).unwrap().as_str().unwrap().as_bytes();
                hash.update((value.len() as u64).to_le_bytes());
                hash.update(value);
            }
            hash.update(row.get::<_, i64>(2).unwrap().to_le_bytes());
        }
        hash.finalize().to_vec()
    }
    fn summary(&self) -> project::Summary {
        project::Summary {
            id: self.project.clone(),
            title: "合成事件项目".into(),
            path: "Synthetic".into(),
        }
    }
    fn project_view(&self) -> Result<project::ProjectView, String> {
        project::project_view(&self.db, self.summary(), &self.actor)
    }
    fn reopen(&mut self) -> (f64, f64) {
        // Release the file connection before verifying lineage and opening a new one.
        drop(std::mem::replace(
            &mut self.db,
            Connection::open_in_memory().unwrap(),
        ));
        let start = Instant::now();
        let ctx = bootstrap::context(self._dir.path(), &self.path, &self.project).unwrap();
        vss_migration_runner::desktop_development::verify(&ctx, || Ok(())).unwrap();
        let verified = ms(start);
        let start = Instant::now();
        self.db = studio_tests::connect(&self.path);
        (verified, ms(start))
    }
    fn trace_catalog(&mut self) -> Arc<AtomicUsize> {
        let count = Arc::new(AtomicUsize::new(0));
        let observed = count.clone();
        self.db
            .trace_v2(
                TraceEventCodes::SQLITE_TRACE_STMT,
                Some(move |event: TraceEvent<'_>| {
                    if let TraceEvent::Stmt(_, query) = event
                        && query.contains(
                            "d.title,d.document_type,d.format,d.editor_type,d.assembly_mode",
                        )
                    {
                        observed.fetch_add(1, Ordering::Relaxed);
                    }
                }),
            )
            .unwrap();
        count
    }
}
fn peak_kib() -> Option<usize> {
    std::fs::read_to_string("/proc/self/status")
        .ok()?
        .lines()
        .find_map(|line| {
            line.strip_prefix("VmHWM:")?
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
}
#[test]
fn snapshot_validates_the_catalog_and_every_script_and_preserves_prose() {
    let mut f = Fixture::new(2, 3, 2, false);
    let reads = f.trace_catalog();
    let view = f.project_view().unwrap();
    assert_eq!(view.works.len(), 2);
    assert_eq!(view.scripts.len(), 4);
    assert_eq!(
        view.works.iter().map(|w| w.chapters.len()).sum::<usize>(),
        6
    );
    assert_eq!(
        reads.load(Ordering::Relaxed),
        1,
        "every script uses the same validated catalog"
    );
    let broken = &view.scripts.last().unwrap().document_id;
    f.db.execute(
        "UPDATE documents SET settings_json='{}' WHERE id=?",
        [broken],
    )
    .unwrap();
    assert!(f.project_view().is_err());
    f.db.execute(
        "UPDATE documents SET settings_json='{\"vss_screenplay\":1}' WHERE id=?",
        [broken],
    )
    .unwrap();
    let tx = f.db.transaction().unwrap();
    tx.execute(
        "UPDATE content_blocks SET content_json='{}' WHERE owner_document_id=?",
        [broken],
    )
    .unwrap();
    tx.commit().unwrap();
    assert!(f.project_view().is_err());
    f.db.execute(
        "UPDATE documents SET editor_type='unknown' WHERE id=?",
        [broken],
    )
    .unwrap();
    assert_eq!(
        f.project_view().err().as_deref(),
        Some(crate::documents::UNSUPPORTED)
    );
}
#[test]
#[ignore = "on-disk large project profile, run explicitly with --ignored --nocapture --exact"]
fn native_profile() {
    let setup = Instant::now();
    let (works, chapters, scripts) = load_shape();
    let mut f = Fixture::new(works, chapters, scripts, true);
    let setup_ms = ms(setup);
    let mut verify_samples = vec![];
    let mut connection_samples = vec![];
    let mut view_samples = vec![];
    let mut catalog = vec![];
    let mut reference = None;
    for _ in 0..5 {
        let (verified, connected) = f.reopen();
        verify_samples.push(verified);
        connection_samples.push(connected);
        let counter = f.trace_catalog();
        let t = Instant::now();
        let v = f.project_view().unwrap();
        view_samples.push(ms(t));
        assert_eq!(v.works.len(), works);
        assert_eq!(v.scripts.len(), works * scripts);
        catalog.push(counter.load(Ordering::Relaxed));
        let bytes = serde_json::to_vec(&v).unwrap();
        if let Some(baseline) = &reference {
            assert!(
                bytes == *baseline,
                "every reopen returns the same project snapshot"
            );
        } else {
            reference = Some(bytes);
        }
    }
    let t = Instant::now();
    let _ = crate::history::list(&f.db, &f.project, &f.document, &f.first).unwrap();
    println!(
        "LARGE_PROJECT {}",
        json!({"works":works,"chapters":works*chapters,"screenplays":works*scripts,"linesPerScript":LINES,
        "proseBytes":f.body_bytes,"dbBytes":f.path.metadata().unwrap().len(),"setupMs":setup_ms,"nativeViewMs":view_samples,
        "lineageAndIntegrityMs":verify_samples,"connectionMs":connection_samples,
        "catalogClassificationsPerOpen":catalog,"responseBytes":reference.unwrap().len(),"historyMs":ms(t),"processPeakKiB":peak_kib()})
    );
    assert!(
        !f.db
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}
#[test]
#[ignore = "test-only pipe for large-project-flow.mjs"]
fn chromium_transport() {
    let (works, chapters, scripts) = load_shape();
    let mut f = Fixture::new(works, chapters, scripts, true);
    let untouched = f.untouched_prose();
    let reply = |v: Value| {
        println!("VSS_TEST {v}");
        io::stdout().flush().unwrap()
    };
    reply(
        json!({"ready":true,"schema":vss_migration_runner::desktop_development::MAXIMUM_SCHEMA,"works":works,"chaptersPerWork":chapters,
        "scripts":works*scripts,"longDocument":f.document,"firstChapter":f.first,"proseBytes":f.body_bytes}),
    );
    let mut picker = crate::asset_library::fixture::Picker::default();
    for line in io::stdin().lock().lines() {
        let msg: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let cmd = msg["command"].as_str().unwrap();
        let start = Instant::now();
        if cmd == "open_recent" {
            picker.release();
            f.reopen();
        }
        let result = studio_tests::invoke(
            f._dir.path(),
            &mut picker,
            &mut f.db,
            &f.project,
            &f.actor,
            cmd,
            &msg["args"],
        );
        let mut out = match result {
            Ok(v) => json!({"value":v}),
            Err(e) => json!({"error":e}),
        };
        out["id"] = msg["id"].clone();
        out["nativeMs"] = json!(ms(start));
        reply(out);
    }
    f.reopen();
    assert_eq!(
        f.untouched_prose(),
        untouched,
        "untouched chapter bytes or placements changed"
    );
    assert!(
        !f.db
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}
