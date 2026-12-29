//! Explicit Development desktop candidate migration. Never used by ordinary
//! stable opens, managed packages, Staging or Production. The native desktop
//! owns registration, NTFS pins and the user's selected operation; it supplies
//! revalidation of that same registration throughout the locked operation.
use crate::*;
use std::{
    fs,
    io::{ErrorKind, Read},
};

pub use crate::DESKTOP_MAXIMUM_SCHEMA as MAXIMUM_SCHEMA;

fn invalid(message: &str) -> MigrationError {
    MigrationError::new(ErrorCode::MigrationContextInvalid, message)
}

fn admit(ctx: &MigrationContext) -> Result<()> {
    ctx.validate_write()?;
    if ctx.environment != Environment::Development
        || ctx.expected_application_id != Environment::Development.product_application_id()
        || ctx.app_version != Version::new(0, 1, 0)
        || !matches!(ctx.journal_policy, JournalPolicy::Preserve)
    {
        return Err(invalid(
            "desktop candidate requires the fixed Development release and preserved DELETE journal mode",
        ));
    }
    // No caller-supplied target, manifest or release label can extend this
    // ceiling. A subsequent migration requires fixed SQL and a code review.
    lineage::validate_through(MAXIMUM_SCHEMA)?;
    if lineage::scripts().take(MAXIMUM_SCHEMA as usize).count() != MAXIMUM_SCHEMA as usize {
        return Err(invalid("desktop candidate lineage is incomplete"));
    }
    Ok(())
}

fn clean_database(ctx: &MigrationContext) -> Result<()> {
    // The separate installed/managed host remains the sole owner of its format.
    for marker in ["project.vss.json", "project.vss"] {
        match fs::symlink_metadata(ctx.project_root.join(marker)) {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            _ => {
                return Err(invalid(
                    "managed packages are outside the desktop candidate route",
                ));
            }
        }
    }
    for suffix in ["-journal", "-wal", "-shm"] {
        let mut path = ctx.database_path.as_os_str().to_owned();
        path.push(suffix);
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            _ => {
                return Err(MigrationError::new(
                    ErrorCode::DatabaseRecoveryRequired,
                    "existing journal or WAL evidence must be preserved and resolved separately",
                ));
            }
        }
    }
    let mut header = [0u8; 72];
    fs::File::open(&ctx.database_path)
        .and_then(|mut f| f.read_exact(&mut header))
        .code(ErrorCode::DatabasePathInvalid)?;
    if &header[..16] != b"SQLite format 3\0"
        || header[18..20] != [1, 1]
        || header[68..72] != ctx.expected_application_id.to_be_bytes()
    {
        return Err(MigrationError::new(
            ErrorCode::DatabaseIdentityMismatch,
            "candidate source must be a standalone Development database",
        ));
    }
    Ok(())
}

fn state(db: &Connection, ctx: &MigrationContext) -> Result<IntegrityReport> {
    let state = lineage::read_state_at(db, ctx, MAXIMUM_SCHEMA)?;
    if !(4..=MAXIMUM_SCHEMA).contains(&state.version) {
        return Err(invalid(
            "desktop candidate source must already have the approved 004 lineage",
        ));
    }
    checks::verify(db, ctx, state.version)
}

/// Verify a pinned, separately opened backup using the same fixed lineage,
/// shape, scope, FK and integrity checks as the live candidate. No database
/// writes, activation or registration are performed.
pub fn verify_snapshot(db: &Connection, ctx: &MigrationContext, expected: i64) -> Result<()> {
    admit(ctx)?;
    let report = state(db, ctx)?;
    if report.version != expected || !(4..=MAXIMUM_SCHEMA).contains(&expected) {
        return Err(invalid("bundle version differs from the checked database"));
    }
    verify_records(db, expected)
}

fn verify_records(db: &Connection, expected: i64) -> Result<()> {
    for migration in lineage::scripts().take(expected as usize) {
        let found:bool=db.query_row(
          "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=?1 AND migration_name=?2 AND checksum=?3 AND execution_state='applied')",
          rusqlite::params![migration.version,migration.name,migration.sha256],|r|r.get(0)
        ).code(ErrorCode::MigrationSchemaMismatch)?;
        if !found {
            return Err(invalid("unexpected migration name or script identity"));
        }
    }
    Ok(())
}

/// Inspect only. Requires an existing migration lock and never repairs journals.
pub fn verify(
    ctx: &MigrationContext,
    revalidate: impl Fn() -> Result<()>,
) -> Result<IntegrityReport> {
    inspect(ctx, revalidate, |db, _| state(db, ctx))
}

fn inspect<T>(
    ctx: &MigrationContext,
    revalidate: impl Fn() -> Result<()>,
    read: impl FnOnce(&Connection, &Path) -> Result<T>,
) -> Result<T> {
    admit(ctx)?;
    revalidate()?;
    clean_database(ctx)?;
    let project = paths::LockedProject::open(ctx, false)?;
    clean_database(ctx)?;
    revalidate()?;
    let db = connect(&project.database, true)?;
    let report = read(&db, &project.database)?;
    revalidate()?;
    Ok(report)
}

/// Read-only evidence for one explicit desktop confirmation. The native host
/// pins the registration, directory, marker and database against replacement
/// and writes for this call. The digest stays in the host, never in WebView.
#[derive(Debug)]
pub struct UpgradeSource {
    pub version: i64,
    pub bytes: u64,
    pub sha256: String,
}

pub fn prepare_upgrade(
    ctx: &MigrationContext,
    registered_title: &str,
    revalidate: impl Fn() -> Result<()>,
) -> Result<UpgradeSource> {
    inspect(ctx, revalidate, |db, path| {
        // Keep the SQLite read lock through the fingerprint. A change after
        // this call still requires fresh confirmation in migrate_confirmed.
        let tx = db
            .unchecked_transaction()
            .code(ErrorCode::MigrationSqlFailed)?;
        let version = state(&tx, ctx)?.version;
        if version == MAXIMUM_SCHEMA {
            return Err(invalid("no pending desktop upgrade"));
        }
        // Activation requires the registered name as well as the project ID.
        // Refuse this mismatch before creating a backup or migrating any step.
        let matched: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1 AND name=?2 AND deleted_at IS NULL)",
            rusqlite::params![ctx.project_id, registered_title],
            |row| row.get(0),
        ).code(ErrorCode::DatabaseIdentityMismatch)?;
        if !matched {
            return Err(MigrationError::new(
                ErrorCode::DatabaseIdentityMismatch,
                "project title differs from the native registration",
            ));
        }
        // An eligible source must also qualify as a future offline snapshot.
        verify_records(&tx, version)?;
        #[cfg(feature = "desktop-development-006")]
        if version < 6 {
            refuse_implicit_template_binding(&tx)?;
        }
        let bytes = fs::metadata(path)
            .code(ErrorCode::DatabasePathInvalid)?
            .len();
        let sha256 = backup::digest_file(path)?;
        clean_database(ctx)?;
        Ok(UpgradeSource {
            version,
            bytes,
            sha256,
        })
    })
}

/// Explicit migration of an already-bound, closed desktop Development project.
/// Uses the normal pre-migration backup, transaction, FK/shape checks and commit
/// reconciliation. Never down-migrates, replaces a database, or enrolls a copy.
pub fn migrate(
    ctx: &MigrationContext,
    revalidate: impl Fn() -> Result<()>,
) -> Result<MigrationReport> {
    migrate_with_runner(&MigrationRunner::default(), ctx, revalidate, None)
}

/// Explicitly apply only the version and database bytes presented at confirmation.
pub fn migrate_confirmed(
    ctx: &MigrationContext,
    version: i64,
    sha256: &str,
    revalidate: impl Fn() -> Result<()>,
) -> Result<MigrationReport> {
    migrate_with_runner(
        &MigrationRunner::default(),
        ctx,
        revalidate,
        Some((version, sha256)),
    )
}

fn migrate_with_runner(
    runner: &MigrationRunner,
    ctx: &MigrationContext,
    revalidate: impl Fn() -> Result<()>,
    confirmed: Option<(i64, &str)>,
) -> Result<MigrationReport> {
    admit(ctx)?;
    revalidate()?;
    clean_database(ctx)?;
    let project = paths::LockedProject::open(ctx, false)?;
    let validate = || {
        revalidate()?;
        clean_database(ctx)
    };
    let check_source = |db: &Connection| {
        let source = lineage::read_state_at(db, ctx, MAXIMUM_SCHEMA)?;
        if !(4..=MAXIMUM_SCHEMA).contains(&source.version) {
            return Err(invalid(
                "desktop candidate source must already have the approved 004 lineage",
            ));
        }
        if let Some((version, digest)) = confirmed
            && (source.version != version || backup::digest_file(&project.database)? != digest)
        {
            return Err(MigrationError::new(
                ErrorCode::DatabaseIdentityMismatch,
                "database changed since the user reviewed the upgrade",
            ));
        }
        #[cfg(feature = "desktop-development-006")]
        if source.version < 6 {
            refuse_implicit_template_binding(db)?;
        }
        Ok(())
    };
    let report = runner.migrate_at(
        ctx,
        &project.root,
        &project.database,
        MAXIMUM_SCHEMA,
        validate,
        Some(&check_source),
    )?;
    if let Err(mut error) = revalidate().and_then(|()| clean_database(ctx)) {
        error.code = ErrorCode::MigrationCommitUnknown;
        error.backup_version = report.backup.as_ref().map(|_| report.from_version);
        error.last_confirmed_version = Some(report.to_version);
        error.backup = report.backup.map(Box::new);
        return Err(error);
    }
    Ok(report)
}

#[cfg(feature = "desktop-development-006")]
fn refuse_implicit_template_binding(db: &Connection) -> Result<()> {
    use rusqlite::OptionalExtension;
    let node: Option<(String, String)> = db
        .query_row("SELECT id,template_id FROM story_nodes LIMIT 1", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()
        .code(ErrorCode::MigrationIntegrityFailed)?;
    if let Some((id, template)) = node {
        let mut error = MigrationError::new(
            ErrorCode::DocumentWorkScopeInvalid,
            "006 cannot infer Work template assignment from existing StoryNodes; explicit mapping is required before upgrade",
        );
        error.scope_violations.push(ScopeViolation {
            entity: "story_node".into(),
            record_id: Some(id),
            kind: ScopeViolationKind::Link,
            related_id: Some(template),
        });
        return Err(error);
    }
    Ok(())
}

/// Restore a migration backup as a new offline database outside the original
/// project. This grants no registration or file-identity replacement authority.
#[cfg(feature = "desktop-development-006")]
pub fn restore_backup(
    ctx: &MigrationContext,
    backup: &Backup,
    destination: &Path,
    revalidate: impl Fn() -> Result<()>,
) -> Result<PathBuf> {
    admit(ctx)?;
    revalidate()?;
    clean_database(ctx)?;
    let result = RestoreService.restore_desktop(ctx, backup, destination)?;
    revalidate()?;
    Ok(result)
}

#[cfg(feature = "desktop-development-006")]
pub(crate) fn verify_work_metadata(db: &Connection) -> Result<()> {
    let invalid: bool = db.query_row("SELECT EXISTS(
        SELECT 1 FROM works w LEFT JOIN structure_templates t ON t.id=w.structure_template_id
        WHERE w.structure_template_id IS NOT NULL AND (t.id IS NULL OR t.project_id IS NOT w.project_id OR t.deleted_at IS NOT NULL)
        UNION ALL
        SELECT 1 FROM story_nodes n JOIN works w ON w.id=n.work_id WHERE n.template_id IS NOT w.structure_template_id
        UNION ALL
        SELECT 1 FROM works w LEFT JOIN revision_subjects s ON s.subject_type='work' AND s.subject_id=w.id
        WHERE s.lifecycle_state IS NOT CASE WHEN w.deleted_at IS NOT NULL THEN 'deleted' WHEN w.archived_at IS NOT NULL THEN 'archived' ELSE 'active' END
    )", [], |r|r.get(0)).code(ErrorCode::MigrationIntegrityFailed)?;
    if invalid {
        return Err(MigrationError::new(
            ErrorCode::DocumentWorkScopeInvalid,
            "006 Work template or D10 lifecycle binding is inconsistent",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
#[cfg(all(test, feature = "desktop-development-006"))]
mod tests006;

#[cfg(all(test, feature = "desktop-development-story"))]
mod tests025;

#[cfg(all(test, feature = "desktop-development-story"))]
mod tests026;

#[cfg(all(test, feature = "desktop-development-story"))]
mod tests027;

#[cfg(all(test, feature = "desktop-development-story"))]
mod tests028;
