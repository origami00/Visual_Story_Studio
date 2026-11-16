use std::fs;
use std::process::{Child, Command, ExitStatus};
use std::time::{Duration, Instant};

use rusqlite::params;

use super::*;

const APPLICATION_ID: i32 = 0x71ab_0230;
const SNAPSHOT: &str = "{ \"original\" : \"原文\\n\", \"b\":2, \"a\":1 }\n";

struct Fixture {
    space: tempfile::TempDir,
    ctx: MigrationContext,
}

fn context(root: PathBuf) -> MigrationContext {
    MigrationContext {
        environment: Environment::Staging,
        environment_id: "staging".into(),
        project_id: "test-project".into(),
        database_path: root.join("test.sqlite"),
        project_root: root,
        expected_application_id: APPLICATION_ID,
        app_version: Version::new(0, 3, 0),
        minimum_app_versions: std::array::from_fn(|index| Version::new(0, index as u64 + 1, 0)),
        journal_policy: JournalPolicy::Preserve,
    }
}

impl Fixture {
    fn new() -> Self {
        let space = tempfile::tempdir().unwrap();
        let root = space.path().join("project");
        fs::create_dir(&root).unwrap();
        let ctx = context(root);
        let db = Connection::open(&ctx.database_path).unwrap();
        db.execute_batch(MIGRATIONS[0].sql).unwrap();
        db.execute(
            "INSERT INTO projects VALUES (?1,'Synthetic',1,1,NULL)",
            [&ctx.project_id],
        )
        .unwrap();
        db.pragma_update(None, "application_id", APPLICATION_ID)
            .unwrap();
        lineage::register(&db, &MIGRATIONS[0], &ctx.minimum_app_versions[0]).unwrap();
        Self { space, ctx }
    }

    fn db(&self) -> Connection {
        connect(&self.ctx.database_path, false).unwrap()
    }

    fn legacy_snapshot(&self, entity_type: &str) {
        self.db().execute(
            "INSERT INTO revisions(id,entity_type,entity_id,revision_number,checkpoint_type,snapshot_json,created_at)
             VALUES ('rev-1', ?1, ?2, 1, 'manual', ?3, 1)",
            params![entity_type, self.ctx.project_id, SNAPSHOT],
        ).unwrap();
    }

    fn state(&self) -> i64 {
        MigrationRunner::default()
            .inspect(&self.ctx)
            .unwrap()
            .version
    }

    fn assert_baseline(&self) {
        let db = self.db();
        assert_eq!(self.state(), 1);
        assert!(!exists(&db, "revision_subjects"));
        assert_eq!(
            db.query_row("SELECT count(*) FROM schema_migrations", [], |row| row
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
}

fn exists(db: &Connection, name: &str) -> bool {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name=?1)",
        [name],
        |row| row.get(0),
    )
    .unwrap()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    BeforeSql,
    BeforeChecks,
    BeforeCommit,
    AfterCommit,
    CommitResult,
}

pub(super) type Hook = fn(&Connection, i64, Phase) -> Result<()>;

impl MigrationRunner {
    pub(super) fn test_hook(&self, db: &Connection, version: i64, phase: Phase) -> Result<()> {
        if let Some(hook) = self.hook {
            hook(db, version, phase)?;
        }
        Ok(())
    }
}

#[test]
fn mr01_registered_baseline_to_v3_and_original_utf8_snapshot() {
    let f = Fixture::new();
    f.legacy_snapshot("project");
    assert_eq!(
        MigrationRunner::default()
            .plan(&f.ctx)
            .unwrap()
            .pending
            .len(),
        2
    );
    let result = MigrationRunner::default().migrate(&f.ctx).unwrap();
    assert_eq!((result.from_version, result.to_version), (1, 3));
    assert_eq!(
        result
            .applied
            .iter()
            .map(|entry| entry.migration.version)
            .collect::<Vec<_>>(),
        [2, 3]
    );
    let db = f.db();
    assert!(exists(&db, "command_receipts"));
    let actual = db.query_row("SELECT snapshot_json,snapshot_hash,integrity_status,environment_id FROM revisions WHERE id='rev-1'", [], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?, row.get::<_, String>(3)?))
    }).unwrap();
    assert_eq!(
        actual,
        (
            SNAPSHOT.into(),
            lineage::sha256(SNAPSHOT.as_bytes()),
            "verified".into(),
            "staging".into()
        )
    );
    assert_eq!(
        MigrationRunner::default().verify(&f.ctx).unwrap().version,
        3
    );
}

#[test]
fn mr02_upgrade_only_v3_from_registered_v2() {
    let mut f = Fixture::new();
    f.ctx.app_version = Version::new(0, 2, 0);
    let runner = MigrationRunner::default();
    assert_eq!(runner.migrate(&f.ctx).unwrap().to_version, 2);
    f.ctx.app_version = Version::new(0, 3, 0);
    let report = runner.migrate(&f.ctx).unwrap();
    assert_eq!((report.from_version, report.to_version), (2, 3));
    assert_eq!(report.applied.len(), 1);
    assert_eq!(report.applied[0].migration.version, 3);
}

#[test]
fn mr03_noop_has_no_backup_and_leaves_bytes_unchanged() {
    let f = Fixture::new();
    let runner = MigrationRunner::default();
    runner.migrate(&f.ctx).unwrap();
    let bytes = fs::read(&f.ctx.database_path).unwrap();
    let report = runner.migrate(&f.ctx).unwrap();
    assert!(report.applied.is_empty());
    assert!(report.backup.is_none());
    assert_eq!(fs::read(&f.ctx.database_path).unwrap(), bytes);
}

#[test]
fn mr04_checksum_and_registry_gap_are_rejected() {
    let f = Fixture::new();
    let db = f.db();
    db.execute_batch("UPDATE schema_migrations SET checksum='wrong'")
        .unwrap();
    let runner = MigrationRunner::default();
    assert_eq!(
        runner.migrate(&f.ctx).unwrap_err().code,
        ErrorCode::MigrationChecksumMismatch
    );
    db.execute_batch("DELETE FROM schema_migrations").unwrap();
    assert_eq!(
        runner.migrate(&f.ctx).unwrap_err().code,
        ErrorCode::MigrationGap
    );
    assert!(!f.ctx.project_root.join("backups").exists());
}

#[test]
fn mr05_no_schema_downgrade() {
    let f = Fixture::new();
    f.db().pragma_update(None, "user_version", 4).unwrap();
    assert_eq!(
        MigrationRunner::default().migrate(&f.ctx).unwrap_err().code,
        ErrorCode::DatabaseSchemaNewerThanApp
    );
}

#[test]
fn mr06_empty_or_mismatched_environment_is_rejected() {
    let mut f = Fixture::new();
    f.ctx.environment_id.clear();
    let runner = MigrationRunner::default();
    assert_eq!(
        runner.migrate(&f.ctx).unwrap_err().code,
        ErrorCode::MigrationContextInvalid
    );
    f.ctx.environment_id = "production".into();
    assert_eq!(
        runner.migrate(&f.ctx).unwrap_err().code,
        ErrorCode::MigrationContextInvalid
    );
    f.ctx.environment_id = "staging".into();
    f.assert_baseline();
    assert!(!f.ctx.project_root.join("backups").exists());
}

#[test]
fn mr07_unmapped_legacy_revision_rolls_back_and_preserves_backup() {
    let f = Fixture::new();
    f.legacy_snapshot("unknown");
    let err = MigrationRunner::default().migrate(&f.ctx).unwrap_err();
    assert_eq!(err.code, ErrorCode::MigrationSqlFailed);
    assert_eq!(err.last_confirmed_version, Some(1));
    assert!(err.backup.unwrap().backup_path.is_file());
    f.assert_baseline();
    let preserved: String = f
        .db()
        .query_row("SELECT snapshot_json FROM revisions", [], |row| row.get(0))
        .unwrap();
    assert_eq!(preserved, SNAPSHOT);
}

#[test]
fn mr08_online_backup_captures_uncheckpointed_committed_wal() {
    let f = Fixture::new();
    let sentinel = f.db();
    sentinel.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0; PRAGMA wal_checkpoint(TRUNCATE);").unwrap();
    let before = fs::read(&f.ctx.database_path).unwrap();
    sentinel
        .execute("UPDATE projects SET name='committed in WAL'", [])
        .unwrap();
    assert_eq!(fs::read(&f.ctx.database_path).unwrap(), before);
    let backup = MigrationRunner::default()
        .migrate(&f.ctx)
        .unwrap()
        .backup
        .unwrap();
    let db = connect(&backup.backup_path, true).unwrap();
    let name: String = db
        .query_row("SELECT name FROM projects", [], |row| row.get(0))
        .unwrap();
    assert_eq!(name, "committed in WAL");
}

#[test]
fn mr09_process_kill_before_commit_and_after_durable_commit() {
    for (mode, expected) in [("before", 1), ("after", 2)] {
        let f = Fixture::new();
        f.legacy_snapshot("project");
        let mut child = subprocess(&f, mode);
        child.ready(&f);
        assert!(!child.kill().success());
        assert_eq!(f.state(), expected);
        let report = MigrationRunner::default().migrate(&f.ctx).unwrap();
        assert_eq!((report.from_version, report.to_version), (expected, 3));
        assert_eq!(report.applied.len() as i64, 3 - expected);
    }
}

#[test]
fn mr10_foreign_key_violation_rolls_back_before_applied() {
    let f = Fixture::new();
    let runner = MigrationRunner {
        hook: Some(|db, _, phase| {
            if phase == Phase::BeforeChecks {
                db.execute_batch("PRAGMA defer_foreign_keys=ON;
                INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES('orphan','absent','Bad',1,1)").unwrap();
            }
            Ok(())
        }),
    };
    assert_eq!(
        runner.migrate(&f.ctx).unwrap_err().code,
        ErrorCode::MigrationFkCheckFailed
    );
    f.assert_baseline();
}

#[test]
fn mr11_integrity_check_reports_actual_check_failure_and_rolls_back() {
    let f = Fixture::new();
    let runner = MigrationRunner {
        hook: Some(|db, _, phase| {
            if phase == Phase::BeforeChecks {
                db.execute_batch(
                    "PRAGMA ignore_check_constraints=ON;
                UPDATE projects SET name=''; PRAGMA ignore_check_constraints=OFF",
                )
                .unwrap();
            }
            Ok(())
        }),
    };
    assert_eq!(
        runner.migrate(&f.ctx).unwrap_err().code,
        ErrorCode::MigrationIntegrityFailed
    );
    f.assert_baseline();
}

#[test]
fn mr12_003_collision_leaves_v2_enables_retry() {
    let f = Fixture::new();
    let db = f.db();
    db.execute_batch("CREATE TABLE command_receipts(test_collision)")
        .unwrap();
    let runner = MigrationRunner::default();
    let error = runner.migrate(&f.ctx).unwrap_err();
    assert_eq!(error.code, ErrorCode::MigrationSqlFailed);
    assert_eq!(error.last_confirmed_version, Some(2));
    assert_eq!(runner.verify(&f.ctx).unwrap().version, 2);
    db.execute_batch("DROP TABLE command_receipts").unwrap();
    assert_eq!(
        runner.migrate(&f.ctx).unwrap().applied[0].migration.version,
        3
    );
}

#[test]
fn mr13_restores_verified_pair_to_new_offline_path() {
    let f = Fixture::new();
    f.legacy_snapshot("project");
    let backup = MigrationRunner::default()
        .migrate(&f.ctx)
        .unwrap()
        .backup
        .unwrap();
    let original = fs::read(&f.ctx.database_path).unwrap();
    let destination = f.space.path().join("offline.sqlite");
    let restored = RestoreService
        .restore(&f.ctx, &backup, &destination)
        .unwrap();
    assert_eq!(
        fs::read(restored).unwrap(),
        fs::read(&backup.backup_path).unwrap()
    );
    assert_eq!(fs::read(&f.ctx.database_path).unwrap(), original);
    assert_eq!(
        RestoreService
            .restore(&f.ctx, &backup, &destination)
            .unwrap_err()
            .code,
        ErrorCode::RestoreFailed
    );
    fs::write(&backup.backup_path, b"corrupted").unwrap();
    let second = f.space.path().join("other.sqlite");
    assert_eq!(
        RestoreService
            .restore(&f.ctx, &backup, &second)
            .unwrap_err()
            .code,
        ErrorCode::RestoreFailed
    );
    assert!(!second.exists());
}

#[test]
fn mr14_second_process_gets_project_busy_and_lock_releases_when_killed() {
    let f = Fixture::new();
    let mut child = subprocess(&f, "before");
    child.ready(&f);
    assert!(subprocess(&f, "busy").finish().success());
    assert!(!child.kill().success());
    assert_eq!(
        MigrationRunner::default()
            .migrate(&f.ctx)
            .unwrap()
            .to_version,
        3
    );
}

#[test]
fn subprocess_entry() {
    let Some(mode) = std::env::var_os("VSS_TEST_CHILD_MODE") else {
        return;
    };
    let mut ctx = context(std::env::var_os("VSS_TEST_CHILD_ROOT").unwrap().into());
    if mode.to_string_lossy().starts_with("product-") {
        ctx.environment = Environment::Production;
        ctx.environment_id = ctx.environment.id().into();
        ctx.expected_application_id = ctx.environment.product_application_id();
        ctx.app_version = Version::new(0, 1, 0);
    }
    if mode == "busy" {
        assert_eq!(
            MigrationRunner::default().migrate(&ctx).unwrap_err().code,
            ErrorCode::ProjectBusy
        );
        return;
    }
    let runner = MigrationRunner {
        hook: Some(|db, version, phase| {
            let mode = std::env::var("VSS_TEST_CHILD_MODE").unwrap();
            let (target, mode) = match mode.strip_prefix("product-") {
                Some(mode) => (4, mode),
                None => (2, mode.as_str()),
            };
            if version == target
                && (matches!(mode, "before" | "spill") && phase == Phase::BeforeCommit
                    || mode == "after" && phase == Phase::AfterCommit)
            {
                if mode == "spill" {
                    db.execute_batch("PRAGMA cache_size=8; PRAGMA cache_spill=ON;
                        UPDATE projects SET name=hex(zeroblob(32768));
                        WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<64)
                        INSERT INTO works(id,project_id,name,created_at,updated_at)
                        SELECT printf('spill-%d',i),'test-project',hex(zeroblob(32768)),1,1 FROM n;").unwrap();
                }
                let root = PathBuf::from(std::env::var_os("VSS_TEST_CHILD_ROOT").unwrap());
                fs::write(root.join("child-ready"), b"ready").unwrap();
                loop {
                    std::thread::park();
                }
            }
            Ok(())
        }),
    };
    runner.migrate(&ctx).unwrap();
    panic!("child did not reach phase");
}

struct TestProcess(Child);

impl TestProcess {
    fn ready(&mut self, f: &Fixture) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !f.ctx.project_root.join("child-ready").is_file() {
            assert!(
                self.0.try_wait().unwrap().is_none(),
                "test process exited before barrier"
            );
            assert!(
                Instant::now() < deadline,
                "test process did not reach barrier"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn kill(&mut self) -> ExitStatus {
        self.0.kill().unwrap();
        self.0.wait().unwrap()
    }

    fn finish(&mut self) -> ExitStatus {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < deadline, "competing process did not exit");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for TestProcess {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn subprocess(f: &Fixture, mode: &str) -> TestProcess {
    TestProcess(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::subprocess_entry", "--nocapture"])
            .env("VSS_TEST_CHILD_MODE", mode)
            .env("VSS_TEST_CHILD_ROOT", &f.ctx.project_root)
            .spawn()
            .unwrap(),
    )
}

#[test]
fn adr010_standalone_document_owned_by_work_can_migrate() {
    let f = Fixture::new();
    f.db().execute_batch("INSERT INTO works(id,project_id,name,created_at,updated_at) VALUES('w','test-project','W',1,1);
        INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES('d','w','Independent',1,1);").unwrap();
    assert_eq!(
        MigrationRunner::default()
            .migrate(&f.ctx)
            .unwrap()
            .to_version,
        3
    );
}

#[test]
fn adr010_null_work_rejected_before_backup_and_rows_preserved() {
    let f = Fixture::new();
    f.db()
        .execute_batch(
            "INSERT INTO documents(id,title,created_at,updated_at) VALUES('no-work','Legacy',1,1);",
        )
        .unwrap();
    let error = MigrationRunner::default().migrate(&f.ctx).unwrap_err();
    assert_eq!(error.code, ErrorCode::DocumentWorkScopeInvalid);
    assert!(error.detail.contains("no-work"));
    assert!(error.backup.is_none());
    f.assert_baseline();
    assert_eq!(
        f.db()
            .query_row(
                "SELECT title FROM documents WHERE id='no-work'",
                [],
                |row| row.get::<_, String>(0)
            )
            .unwrap(),
        "Legacy"
    );
}

#[test]
fn adr010_cross_work_link_rejected_before_backup() {
    let f = Fixture::new();
    f.db().execute_batch("INSERT INTO works(id,project_id,name,created_at,updated_at) VALUES
        ('w1','test-project','W1',1,1),('w2','test-project','W2',1,1);
        INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES('d','w1','D',1,1);
        INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES('t','test-project','T',1,1);
        INSERT INTO structure_levels(id,template_id,level_index,level_name,created_at,updated_at) VALUES('l','t',0,'root',1,1);
        INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at)
            VALUES('n','w2','t','l','N',0,1,1);
        INSERT INTO content_variants(id,node_id,name,created_at,updated_at) VALUES('v','n','V',1,1);
        INSERT INTO document_node_links(id,document_id,node_id,content_variant_id,created_at,updated_at)
            VALUES('cross-work','d','n','v',1,1);").unwrap();
    let error = MigrationRunner::default().migrate(&f.ctx).unwrap_err();
    assert_eq!(error.code, ErrorCode::DocumentWorkScopeInvalid);
    assert!(error.detail.contains("cross-work"));
    f.assert_baseline();
}

#[test]
fn adr010_invalid_legacy_reference_rolls_back_postflight_and_can_restore() {
    let f = Fixture::new();
    let runner = MigrationRunner {
        hook: Some(|db, version, phase| {
            if version == 2 && phase == Phase::BeforeChecks {
                db.execute_batch("PRAGMA defer_foreign_keys=ON;
                INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES('bad','absent','D',1,1);").unwrap();
            }
            Ok(())
        }),
    };
    let error = runner.migrate(&f.ctx).unwrap_err();
    assert_eq!(error.code, ErrorCode::DocumentWorkScopeInvalid);
    assert!(error.detail.contains("bad"));
    f.assert_baseline();
    let backup = error.backup.unwrap();
    RestoreService
        .restore(
            &f.ctx,
            &backup,
            &f.space.path().join("adr-010-restored.sqlite"),
        )
        .unwrap();
}

#[test]
fn identity_and_missing_path_fail_closed() {
    let mut f = Fixture::new();
    let runner = MigrationRunner::default();
    f.ctx.expected_application_id += 1;
    assert_eq!(
        runner.migrate(&f.ctx).unwrap_err().code,
        ErrorCode::DatabaseIdentityMismatch
    );
    f.ctx.database_path = f.ctx.project_root.join("missing.sqlite");
    assert_eq!(
        runner.migrate(&f.ctx).unwrap_err().code,
        ErrorCode::DatabaseNotFound
    );
    assert!(!f.ctx.database_path.exists());
}

#[test]
fn backup_failure_aborts_before_002() {
    let f = Fixture::new();
    fs::write(
        f.ctx.project_root.join("backups"),
        "fixture blocks backup directory",
    )
    .unwrap();
    assert_eq!(
        MigrationRunner::default().migrate(&f.ctx).unwrap_err().code,
        ErrorCode::MigrationBackupFailed
    );
    f.assert_baseline();
}

#[test]
fn reconcile_commit_acknowledgment_loss_without_replaying_002() {
    let f = Fixture::new();
    let runner = MigrationRunner {
        hook: Some(|_, version, phase| {
            if version == 2 && phase == Phase::CommitResult {
                return Err(MigrationError::new(
                    ErrorCode::MigrationCommitUnknown,
                    "simulated loss of acknowledgment after commit",
                ));
            }
            Ok(())
        }),
    };
    let report = runner.migrate(&f.ctx).unwrap();
    assert_eq!(report.to_version, 3);
    assert!(report.applied[0].reconciled_commit);
    assert!(!report.applied[1].reconciled_commit);
}

#[test]
fn reconcile_real_deferred_constraint_commit_error_and_rollback() {
    let f = Fixture::new();
    let runner = MigrationRunner {
        hook: Some(|db, version, phase| {
            if version == 2 && phase == Phase::BeforeCommit {
                db.execute_batch("PRAGMA defer_foreign_keys=ON;
                INSERT INTO works(id,project_id,name,created_at,updated_at) VALUES('orphan','absent','Bad',1,1)").unwrap();
            }
            Ok(())
        }),
    };
    let error = runner.migrate(&f.ctx).unwrap_err();
    assert_eq!(error.code, ErrorCode::MigrationSqlFailed);
    assert!(error.detail.contains("reopening confirmed rollback"));
    f.assert_baseline();
}

#[test]
fn rejects_database_escape_and_multiple_hard_links() {
    let mut f = Fixture::new();
    let runner = MigrationRunner::default();
    let original = f.ctx.database_path.clone();
    let outside = f.space.path().join("outside.sqlite");
    fs::copy(&original, &outside).unwrap();
    f.ctx.database_path = outside.clone();
    assert_eq!(
        runner.inspect(&f.ctx).unwrap_err().code,
        ErrorCode::DatabasePathInvalid
    );
    let alias = f.ctx.project_root.join("alias.sqlite");
    fs::hard_link(outside, &alias).unwrap();
    f.ctx.database_path = alias;
    assert_eq!(
        runner.inspect(&f.ctx).unwrap_err().code,
        ErrorCode::DatabasePathInvalid
    );
}

#[test]
fn deliberate_wal_upgrade_leaves_source_wal_and_backup_standalone() {
    let mut f = Fixture::new();
    f.ctx.journal_policy = JournalPolicy::EnableWal;
    let report = MigrationRunner::default().migrate(&f.ctx).unwrap();
    let mode = |db: &Connection| {
        db.query_row("PRAGMA journal_mode", [], |row| row.get::<_, String>(0))
            .unwrap()
    };
    assert_eq!(mode(&f.db()), "wal");
    assert_eq!(
        mode(&connect(&report.backup.unwrap().backup_path, true).unwrap()),
        "delete"
    );
}

fn leave_hot_delete_journal(f: &Fixture) -> (PathBuf, Vec<u8>, Vec<u8>) {
    let mode: String = f
        .db()
        .query_row("PRAGMA journal_mode=DELETE", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "delete");
    let before = fs::read(&f.ctx.database_path).unwrap();
    let mut child = subprocess(f, "spill");
    child.ready(f);
    assert!(!child.kill().success());
    let database = fs::read(&f.ctx.database_path).unwrap();
    assert_ne!(
        database, before,
        "cache spill must have reached the main database"
    );
    let journal = f.ctx.project_root.join("test.sqlite-journal");
    let journal_bytes = fs::read(&journal).unwrap();
    assert_eq!(
        &journal_bytes[..8],
        &[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7]
    );
    let ro = Connection::open_with_flags(&f.ctx.database_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap();
    let error = ro
        .pragma_query_value::<i32, _>(None, "application_id", |row| row.get(0))
        .unwrap_err();
    assert_eq!(
        error.sqlite_extended_error_code(),
        Some(rusqlite::ffi::SQLITE_READONLY_ROLLBACK)
    );
    (journal, journal_bytes, database)
}

#[test]
fn mr09_recovers_hot_delete_journal_before_validated_backup_and_retry() {
    let f = Fixture::new();
    f.legacy_snapshot("project");
    let (journal, journal_bytes, database) = leave_hot_delete_journal(&f);
    let runner = MigrationRunner::default();
    assert_eq!(
        runner.inspect(&f.ctx).unwrap_err().code,
        ErrorCode::DatabaseRecoveryRequired
    );
    assert_eq!(
        runner.plan(&f.ctx).unwrap_err().code,
        ErrorCode::DatabaseRecoveryRequired
    );
    assert_eq!(
        runner.verify(&f.ctx).unwrap_err().code,
        ErrorCode::DatabaseRecoveryRequired
    );
    assert_eq!(fs::read(&journal).unwrap(), journal_bytes);
    assert_eq!(fs::read(&f.ctx.database_path).unwrap(), database);

    let report = runner.migrate(&f.ctx).unwrap();
    assert_eq!((report.from_version, report.to_version), (1, 3));
    assert_eq!(report.applied.len(), 2);
    let backup = report.backup.unwrap();
    let recovered = RestoreService
        .restore(&f.ctx, &backup, &f.space.path().join("recovered.sqlite"))
        .unwrap();
    let db = connect(&recovered, true).unwrap();
    assert_eq!(lineage::read_state(&db, &f.ctx).unwrap().version, 1);
    assert!(!exists(&db, "revision_subjects"));
    let backup_state = db.query_row(
        "SELECT name, (SELECT count(*) FROM works), (SELECT snapshot_json FROM revisions) FROM projects",
        [], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, String>(2)?)),
    ).unwrap();
    assert_eq!(backup_state, ("Synthetic".into(), 0, SNAPSHOT.into()));
    assert!(!journal.exists());
    assert_eq!(runner.verify(&f.ctx).unwrap().version, 3);
}

#[test]
fn hot_journal_with_wrong_registered_application_id_is_left_untouched() {
    let mut f = Fixture::new();
    let (journal, journal_bytes, database) = leave_hot_delete_journal(&f);
    f.ctx.expected_application_id += 1;
    let error = MigrationRunner::default().migrate(&f.ctx).unwrap_err();
    assert_eq!(error.code, ErrorCode::DatabaseIdentityMismatch);
    assert!(error.detail.contains("on-disk SQLite header"));
    assert_eq!(fs::read(&journal).unwrap(), journal_bytes);
    assert_eq!(fs::read(&f.ctx.database_path).unwrap(), database);
    // The crashed attempt already published one pair. Denial adds no backup.
    assert_eq!(
        fs::read_dir(f.ctx.project_root.join("backups/pre-migration"))
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn mr13_restore_rejects_valid_staged_pair() {
    let f = Fixture::new();
    let backup = MigrationRunner::default()
        .migrate(&f.ctx)
        .unwrap()
        .backup
        .unwrap();
    let published = backup.backup_path.parent().unwrap();
    let unpublished = published.with_file_name(".partial-synthetic");
    fs::create_dir(&unpublished).unwrap();
    let staged = Backup {
        backup_path: unpublished.join(backup.backup_path.file_name().unwrap()),
        manifest_path: unpublished.join(backup.manifest_path.file_name().unwrap()),
    };
    fs::copy(backup.backup_path, &staged.backup_path).unwrap();
    fs::copy(backup.manifest_path, &staged.manifest_path).unwrap();
    let destination = f.space.path().join("unpublished.sqlite");
    let error = RestoreService
        .restore(&f.ctx, &staged, &destination)
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::RestoreFailed);
    assert!(error.detail.contains("trusted backup directory"));
    assert!(!destination.exists());
}

#[path = "product_tests.rs"]
mod product;
