//! Headless migration of a database already bound by the trusted project host.

mod backup;
mod checks;
mod lineage;
mod paths;
mod policy;
mod scope;
mod shape;

// The schema identifier is also used by portable service checks. It never
// grants the ability to migrate or to activate a project.
#[cfg(all(
    feature = "desktop-development-d09",
    not(feature = "desktop-development-006")
))]
pub const DESKTOP_MAXIMUM_SCHEMA: i64 = lineage::D09_SCHEMA;
#[cfg(all(
    feature = "desktop-development-006",
    not(feature = "desktop-development-story")
))]
pub const DESKTOP_MAXIMUM_SCHEMA: i64 = lineage::WORK_METADATA_SCHEMA;
#[cfg(feature = "desktop-development-story")]
pub const DESKTOP_MAXIMUM_SCHEMA: i64 =
    lineage::WORK_METADATA_SCHEMA + lineage::STORY_MIGRATIONS.len() as i64;

// This opt-in route does not change stable product or managed-host admission.
#[cfg(all(
    any(windows, test, feature = "desktop-service-tests"),
    feature = "desktop-development-d09"
))]
pub mod desktop_development;

#[cfg(windows)]
pub mod windows_host;

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, TransactionBehavior};
use semver::Version;

pub use backup::{Backup, RestoreService};
pub use lineage::{MIGRATIONS, Migration};
pub use policy::{ProductCapability, product_preflight};
pub use scope::{ScopeViolation, ScopeViolationKind};

type SourceCheck<'a> = &'a dyn Fn(&Connection) -> Result<()>;

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    ProjectBusy,
    DatabaseNotFound,
    DatabasePathInvalid,
    DatabaseIdentityMismatch,
    DatabaseRecoveryRequired,
    SqliteVersionUnsupported,
    DatabaseSchemaNewerThanApp,
    MigrationGap,
    MigrationSchemaMismatch,
    MigrationChecksumMismatch,
    MigrationContextInvalid,
    MigrationFkCheckFailed,
    MigrationIntegrityFailed,
    MigrationBackupFailed,
    MigrationCommitUnknown,
    MigrationRollbackFailed,
    MigrationSqlFailed,
    DocumentWorkScopeInvalid,
    RestoreFailed,
    #[cfg(all(test, windows, feature = "command-preview"))]
    CommandInvalid,
    #[cfg(all(test, windows, feature = "command-preview"))]
    CommandPermissionDenied,
    #[cfg(all(test, windows, feature = "command-preview"))]
    EnvironmentMismatch,
    #[cfg(all(test, windows, feature = "command-preview"))]
    TargetScopeMismatch,
    #[cfg(all(test, windows, feature = "command-preview"))]
    IdempotencyKeyReused,
    #[cfg(all(test, windows, feature = "command-preview"))]
    SessionNotOpen,
    #[cfg(all(test, windows, feature = "command-preview"))]
    TargetNotFound,
    #[cfg(all(test, windows, feature = "command-preview"))]
    RevisionConflict,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProjectBusy => "PROJECT_BUSY",
            Self::DatabaseNotFound => "DATABASE_NOT_FOUND",
            Self::DatabasePathInvalid => "DATABASE_PATH_INVALID",
            Self::DatabaseIdentityMismatch => "DATABASE_IDENTITY_MISMATCH",
            Self::DatabaseRecoveryRequired => "DATABASE_RECOVERY_REQUIRED",
            Self::SqliteVersionUnsupported => "SQLITE_VERSION_UNSUPPORTED",
            Self::DatabaseSchemaNewerThanApp => "DATABASE_SCHEMA_NEWER_THAN_APP",
            Self::MigrationGap => "MIGRATION_GAP",
            Self::MigrationSchemaMismatch => "MIGRATION_SCHEMA_MISMATCH",
            Self::MigrationChecksumMismatch => "MIGRATION_CHECKSUM_MISMATCH",
            Self::MigrationContextInvalid => "MIGRATION_CONTEXT_INVALID",
            Self::MigrationFkCheckFailed => "MIGRATION_FK_CHECK_FAILED",
            Self::MigrationIntegrityFailed => "MIGRATION_INTEGRITY_FAILED",
            Self::MigrationBackupFailed => "MIGRATION_BACKUP_FAILED",
            Self::MigrationCommitUnknown => "MIGRATION_COMMIT_UNKNOWN",
            Self::MigrationRollbackFailed => "MIGRATION_ROLLBACK_FAILED",
            Self::MigrationSqlFailed => "MIGRATION_SQL_FAILED",
            Self::DocumentWorkScopeInvalid => "DOCUMENT_WORK_SCOPE_INVALID",
            Self::RestoreFailed => "RESTORE_FAILED",
            #[cfg(all(test, windows, feature = "command-preview"))]
            Self::CommandInvalid => "COMMAND_INVALID",
            #[cfg(all(test, windows, feature = "command-preview"))]
            Self::CommandPermissionDenied => "COMMAND_PERMISSION_DENIED",
            #[cfg(all(test, windows, feature = "command-preview"))]
            Self::EnvironmentMismatch => "ENVIRONMENT_MISMATCH",
            #[cfg(all(test, windows, feature = "command-preview"))]
            Self::TargetScopeMismatch => "TARGET_SCOPE_MISMATCH",
            #[cfg(all(test, windows, feature = "command-preview"))]
            Self::IdempotencyKeyReused => "IDEMPOTENCY_KEY_REUSED",
            #[cfg(all(test, windows, feature = "command-preview"))]
            Self::SessionNotOpen => "SESSION_NOT_OPEN",
            #[cfg(all(test, windows, feature = "command-preview"))]
            Self::TargetNotFound => "TARGET_NOT_FOUND",
            #[cfg(all(test, windows, feature = "command-preview"))]
            Self::RevisionConflict => "REVISION_CONFLICT",
        }
    }
}

#[derive(Debug)]
pub struct MigrationError {
    pub code: ErrorCode,
    pub detail: String,
    pub scope_violations: Vec<ScopeViolation>,
    /// Present if an upgrade published its backup before failing.
    pub backup: Option<Box<Backup>>,
    /// Schema version captured by the published pre-migration backup.
    pub backup_version: Option<i64>,
    /// Last version this call confirmed as durable. Indeterminate outcomes still
    /// require diagnose-and-reopen before use.
    pub last_confirmed_version: Option<i64>,
}

impl MigrationError {
    fn new(code: ErrorCode, detail: impl std::fmt::Display) -> Self {
        Self {
            code,
            detail: detail.to_string(),
            scope_violations: Vec::new(),
            backup: None,
            backup_version: None,
            last_confirmed_version: None,
        }
    }
}

impl std::fmt::Display for MigrationError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{}: {}", self.code.as_str(), self.detail)
    }
}

impl std::error::Error for MigrationError {}

type Result<T> = std::result::Result<T, MigrationError>;

trait WithCode<T> {
    fn code(self, code: ErrorCode) -> Result<T>;
}

impl<T, E: std::fmt::Display> WithCode<T> for std::result::Result<T, E> {
    fn code(self, code: ErrorCode) -> Result<T> {
        self.map_err(|e| MigrationError::new(code, e))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Environment {
    Development,
    Staging,
    Production,
}

impl Environment {
    pub fn id(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::Staging => "staging",
            Self::Production => "production",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum JournalPolicy {
    Preserve,
    EnableWal,
}

/// Created from the host's environment and trusted project registration.
/// The host must exclude other package writers, keep the binding stable for
/// the call, and supply the trusted release version. Product IDs use the
/// immutable product policy. The three minimum values apply only to legacy
/// nonproduction maintenance.
pub struct MigrationContext {
    pub environment: Environment,
    pub environment_id: String,
    pub project_id: String,
    pub project_root: PathBuf,
    pub database_path: PathBuf,
    pub expected_application_id: i32,
    pub app_version: Version,
    pub minimum_app_versions: [Version; 3],
    pub journal_policy: JournalPolicy,
}

impl MigrationContext {
    fn validate(&self) -> Result<()> {
        if self.environment_id != self.environment.id()
            || self.project_id.is_empty()
            || self.project_id.trim() != self.project_id
            || self.expected_application_id == 0
            || (0x5653_5301..=0x5653_5303).contains(&self.expected_application_id)
            || (!self.is_product()
                && !self
                    .minimum_app_versions
                    .is_sorted_by(|a, b| a.cmp_precedence(b).is_le()))
        {
            return Err(MigrationError::new(
                ErrorCode::MigrationContextInvalid,
                "invalid environment, project, application ID or app-version policy",
            ));
        }
        if self.is_product()
            && self.expected_application_id != self.environment.product_application_id()
        {
            return Err(MigrationError::new(
                ErrorCode::DatabaseIdentityMismatch,
                "registered application ID does not match the product environment",
            ));
        }
        self.schema_limit()?;
        if self.is_product() {
            lineage::validate_manifest()?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchemaState {
    pub version: i64,
}

#[derive(Debug)]
pub struct MigrationPlan {
    pub from_version: i64,
    pub to_version: i64,
    pub pending: Vec<&'static Migration>,
}

#[derive(Debug)]
pub struct IntegrityReport {
    pub version: i64,
}

#[derive(Debug)]
pub struct AppliedMigration {
    pub migration: &'static Migration,
    pub reconciled_commit: bool,
}

#[derive(Debug)]
pub struct MigrationReport {
    pub from_version: i64,
    pub to_version: i64,
    pub applied: Vec<AppliedMigration>,
    pub backup: Option<Backup>,
    pub integrity: IntegrityReport,
}

#[derive(Default)]
pub struct MigrationRunner {
    // Hooks live only in the test build and run on the real migration connection.
    #[cfg(test)]
    hook: Option<tests::Hook>,
}

impl MigrationRunner {
    pub fn inspect(&self, ctx: &MigrationContext) -> Result<SchemaState> {
        let project = paths::LockedProject::open(ctx, ctx.can_create_read_lock())?;
        let db = connect_for_inspection(&project, ctx)?;
        lineage::read_state(&db, ctx)
    }

    pub fn plan(&self, ctx: &MigrationContext) -> Result<MigrationPlan> {
        lineage::plan(self.inspect(ctx)?, ctx)
    }

    pub fn verify(&self, ctx: &MigrationContext) -> Result<IntegrityReport> {
        let project = paths::LockedProject::open(ctx, ctx.can_create_read_lock())?;
        let db = connect_for_inspection(&project, ctx)?;
        let state = lineage::read_state(&db, ctx)?;
        checks::verify(&db, ctx, state.version)
    }

    pub fn migrate(&self, ctx: &MigrationContext) -> Result<MigrationReport> {
        ctx.validate_write()?;
        let project = paths::LockedProject::open(ctx, true)?;

        self.migrate_at(
            ctx,
            &project.root,
            &project.database,
            ctx.schema_limit()?,
            || Ok(()),
            None,
        )
    }

    #[cfg(windows)]
    fn migrate_managed(
        &self,
        project: &windows_host::ManagedProject<'_>,
        limit: i64,
    ) -> Result<MigrationReport> {
        let ctx = project.context();
        ctx.validate_write()?;
        project.check_schema_capability(limit)?;
        self.migrate_at(
            ctx,
            &ctx.project_root,
            &ctx.database_path,
            limit,
            || project.revalidate(),
            None,
        )
    }

    fn migrate_at(
        &self,
        ctx: &MigrationContext,
        root: &Path,
        database: &Path,
        limit: i64,
        revalidate: impl Fn() -> Result<()>,
        source_check: Option<SourceCheck<'_>>,
    ) -> Result<MigrationReport> {
        revalidate()?;
        let preflight = connect(database, true).and_then(|db| {
            let state = lineage::read_state_at(&db, ctx, limit)?;
            Ok((db, state))
        });
        let (db, state) = match preflight {
            Err(error)
                if source_check.is_none() && error.code == ErrorCode::DatabaseRecoveryRequired =>
            {
                paths::check_recovery_header(database, ctx.expected_application_id)?;
                // Reading through SQLite on a read-write handle lets SQLite
                // roll back its hot journal while the same project lock is held.
                let db = connect(database, false)?;
                let state = lineage::read_state_at(&db, ctx, limit)?;
                (db, state)
            }
            state => state?,
        };
        let plan = lineage::plan_at(state, limit)?;
        let integrity = checks::verify(&db, ctx, state.version)?;
        if let Some(check) = source_check {
            check(&db)?;
        }
        let mut report = MigrationReport {
            from_version: plan.from_version,
            to_version: state.version,
            applied: Vec::new(),
            backup: None,
            integrity,
        };
        if plan.pending.is_empty() {
            return Ok(report);
        }

        #[cfg(all(
            any(windows, test, feature = "desktop-service-tests"),
            feature = "desktop-development-006"
        ))]
        let candidate = (lineage::WORK_METADATA_SCHEMA..=DESKTOP_MAXIMUM_SCHEMA).contains(&limit);
        #[cfg(not(all(
            any(windows, test, feature = "desktop-service-tests"),
            feature = "desktop-development-006"
        )))]
        let candidate = false;
        // Generate only trusted, synthetic reference catalogs in one pass.
        // Every live schema is still read and compared inside its own transaction.
        if candidate && ctx.is_product() && plan.pending.len() > 1 {
            shape::prepare_references(state.version, limit)?;
        }
        report.backup = Some(if candidate {
            #[cfg(all(
                any(windows, test, feature = "desktop-service-tests"),
                feature = "desktop-development-006"
            ))]
            {
                backup::create_desktop(root, &db, ctx, state.version)?
            }
            #[cfg(not(all(
                any(windows, test, feature = "desktop-service-tests"),
                feature = "desktop-development-006"
            )))]
            {
                unreachable!("desktop candidate is not enabled")
            }
        } else {
            backup::create(root, &db, ctx, state.version)?
        });
        drop(db);
        let result = (|| {
            revalidate()?;
            let mut db = connect(database, false)?;
            if matches!(ctx.journal_policy, JournalPolicy::EnableWal) {
                let mode: String = db
                    .query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))
                    .code(ErrorCode::MigrationSqlFailed)?;
                if !mode.eq_ignore_ascii_case("wal") {
                    return Err(MigrationError::new(
                        ErrorCode::MigrationSqlFailed,
                        format!("SQLite selected journal mode {mode}"),
                    ));
                }
            }
            for migration in plan.pending {
                revalidate()?;
                let tx = db
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .code(ErrorCode::MigrationSqlFailed)?;
                let previous = lineage::read_state_at(&tx, ctx, limit).and_then(|current| {
                    if current.version == report.to_version {
                        Ok(())
                    } else {
                        Err(MigrationError::new(
                            ErrorCode::MigrationGap,
                            "schema changed after backup",
                        ))
                    }
                });
                let outcome = previous.and_then(|()| {
                    if report.applied.is_empty()
                        && let Some(check) = source_check
                    {
                        // BEGIN IMMEDIATE prevents another SQLite writer from
                        // changing these bytes before the confirmed first step.
                        revalidate()?;
                        check(&tx)?;
                    }
                    self.apply(&tx, ctx, migration)
                });
                let integrity = match outcome {
                    Ok(integrity) => integrity,
                    Err(error) => {
                        tx.rollback().map_err(|rollback| {
                            MigrationError::new(
                                ErrorCode::MigrationRollbackFailed,
                                format!("{error}; rollback: {rollback}"),
                            )
                        })?;
                        return Err(error);
                    }
                };
                let commit = tx.commit().code(ErrorCode::MigrationSqlFailed);
                #[cfg(test)]
                let commit = commit.and_then(|()| {
                    self.test_hook(&db, migration.version, tests::Phase::CommitResult)
                });
                let (reconciled_commit, integrity) = match commit {
                    Ok(()) => (false, integrity),
                    Err(commit) => {
                        drop(db);
                        let recovery = (|| {
                            revalidate()?;
                            let reopened = connect(database, false)?;
                            let state = lineage::read_state_at(&reopened, ctx, limit)?;
                            let integrity = checks::verify(&reopened, ctx, state.version)?;
                            Ok::<_, MigrationError>((reopened, state, integrity))
                        })();
                        match recovery {
                            Ok((reopened, state, integrity))
                                if state.version == migration.version =>
                            {
                                db = reopened;
                                (true, integrity)
                            }
                            Ok((_, state, _)) if state.version == report.to_version => {
                                return Err(MigrationError::new(
                                    ErrorCode::MigrationSqlFailed,
                                    format!(
                                        "commit failed and reopening confirmed rollback: {commit}"
                                    ),
                                ));
                            }
                            Ok((_, state, _)) => {
                                return Err(MigrationError::new(
                                    ErrorCode::MigrationCommitUnknown,
                                    format!(
                                        "commit: {commit}; unexpected reopened version {}",
                                        state.version
                                    ),
                                ));
                            }
                            Err(recovery) => {
                                return Err(MigrationError::new(
                                    ErrorCode::MigrationCommitUnknown,
                                    format!("commit: {commit}; reopening: {recovery}"),
                                ));
                            }
                        }
                    }
                };
                report.to_version = migration.version;
                report.integrity = integrity;
                report.applied.push(AppliedMigration {
                    migration,
                    reconciled_commit,
                });
                #[cfg(test)]
                self.test_hook(&db, migration.version, tests::Phase::AfterCommit)?;
            }
            Ok::<(), MigrationError>(())
        })();
        if let Err(mut error) = result {
            error.backup_version = report.backup.as_ref().map(|_| report.from_version);
            error.backup = report.backup.map(Box::new);
            error.last_confirmed_version = Some(report.to_version);
            return Err(error);
        }
        Ok(report)
    }

    fn apply(
        &self,
        tx: &Connection,
        ctx: &MigrationContext,
        migration: &'static Migration,
    ) -> Result<IntegrityReport> {
        if migration.version == 2 {
            tx.execute_batch(
                "CREATE TEMP TABLE vss_migration_context(
                    singleton INTEGER PRIMARY KEY CHECK(singleton=1), environment_id TEXT NOT NULL)"
            ).code(ErrorCode::MigrationSqlFailed)?;
            tx.execute(
                "INSERT INTO temp.vss_migration_context VALUES(1, ?1)",
                [&ctx.environment_id],
            )
            .code(ErrorCode::MigrationSqlFailed)?;
        }
        if migration.version == 4 {
            checks::verify(tx, ctx, 3)?;
        }
        #[cfg(test)]
        self.test_hook(tx, migration.version, tests::Phase::BeforeSql)?;
        tx.execute_batch(migration.sql)
            .code(ErrorCode::MigrationSqlFailed)?;
        if migration.version == 2 {
            checks::hash_legacy(tx)?;
            tx.execute_batch("DROP TABLE temp.vss_migration_context")
                .code(ErrorCode::MigrationSqlFailed)?;
        }
        #[cfg(test)]
        self.test_hook(tx, migration.version, tests::Phase::BeforeChecks)?;
        let integrity = checks::verify(tx, ctx, migration.version)?;
        let app = if migration.version == lineage::D09_SCHEMA {
            Version::parse(lineage::D09_LABEL).expect("embedded D09 candidate marker is valid")
        } else {
            ctx.app_version.clone()
        };
        #[cfg(feature = "desktop-development-006")]
        let app = if migration.version >= lineage::WORK_METADATA_SCHEMA {
            Version::parse(lineage::WORK_METADATA_LABEL)
                .expect("embedded desktop candidate marker is valid")
        } else {
            app
        };
        lineage::register(tx, migration, &app)?;
        if lineage::read_state_at(tx, ctx, migration.version)?.version != migration.version {
            return Err(MigrationError::new(
                ErrorCode::MigrationGap,
                "transaction did not register the target version",
            ));
        }
        #[cfg(test)]
        self.test_hook(tx, migration.version, tests::Phase::BeforeCommit)?;
        Ok(integrity)
    }
}

fn connect_for_inspection(
    project: &paths::LockedProject,
    ctx: &MigrationContext,
) -> Result<Connection> {
    if !ctx.can_create_read_lock() {
        paths::check_legacy_read_journal(&project.database)?;
    }
    connect(&project.database, true)
}

fn database_read_error(error: rusqlite::Error, fallback: ErrorCode) -> MigrationError {
    if error.sqlite_extended_error_code() == Some(rusqlite::ffi::SQLITE_READONLY_ROLLBACK) {
        MigrationError::new(
            ErrorCode::DatabaseRecoveryRequired,
            "SQLite requires a writable connection to recover a hot rollback journal",
        )
    } else {
        MigrationError::new(fallback, error)
    }
}

fn connect(path: &Path, read_only: bool) -> Result<Connection> {
    if rusqlite::version_number() < policy::LEGACY_SQLITE_MIN {
        return Err(MigrationError::new(
            ErrorCode::SqliteVersionUnsupported,
            rusqlite::version(),
        ));
    }
    let mode = if read_only {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    } else {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    };
    let db = Connection::open_with_flags(path, mode | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .map_err(|error| database_read_error(error, ErrorCode::MigrationSqlFailed))?;
    db.busy_timeout(Duration::from_millis(500))
        .map_err(|error| database_read_error(error, ErrorCode::MigrationSqlFailed))?;
    db.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON; PRAGMA synchronous=FULL;",
    )
    .map_err(|error| database_read_error(error, ErrorCode::MigrationSqlFailed))?;
    Ok(db)
}
