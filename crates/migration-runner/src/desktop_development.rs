//! Explicit Development desktop candidate migration. Never used by ordinary
//! stable opens, managed packages, Staging or Production. The native desktop
//! owns registration, NTFS pins and the user's selected operation; it supplies
//! revalidation of that same registration throughout the locked operation.
use crate::*;
use std::{
    fs,
    io::{ErrorKind, Read},
};

pub const MAXIMUM_SCHEMA: i64 = lineage::D09_SCHEMA;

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

/// Inspect only. Requires an existing migration lock and never repairs journals.
pub fn verify(
    ctx: &MigrationContext,
    revalidate: impl Fn() -> Result<()>,
) -> Result<IntegrityReport> {
    admit(ctx)?;
    revalidate()?;
    clean_database(ctx)?;
    let project = paths::LockedProject::open(ctx, false)?;
    clean_database(ctx)?;
    revalidate()?;
    let db = connect(&project.database, true)?;
    let report = state(&db, ctx)?;
    revalidate()?;
    Ok(report)
}

/// Explicit migration of an already-bound, closed desktop Development project.
/// Uses the normal pre-migration backup, transaction, FK/shape checks and commit
/// reconciliation. Never down-migrates, replaces a database, or enrolls a copy.
pub fn migrate(
    ctx: &MigrationContext,
    revalidate: impl Fn() -> Result<()>,
) -> Result<MigrationReport> {
    migrate_with_runner(&MigrationRunner::default(), ctx, revalidate)
}

fn migrate_with_runner(
    runner: &MigrationRunner,
    ctx: &MigrationContext,
    revalidate: impl Fn() -> Result<()>,
) -> Result<MigrationReport> {
    admit(ctx)?;
    revalidate()?;
    clean_database(ctx)?;
    let project = paths::LockedProject::open(ctx, false)?;
    let validate = || {
        revalidate()?;
        clean_database(ctx)
    };
    validate()?;
    let db = connect(&project.database, true)?;
    state(&db, ctx)?;
    drop(db);
    let report = runner.migrate_at(
        ctx,
        &project.root,
        &project.database,
        MAXIMUM_SCHEMA,
        validate,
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

#[cfg(test)]
mod tests;
