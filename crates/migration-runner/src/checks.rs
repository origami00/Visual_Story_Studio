use rusqlite::{Connection, OptionalExtension, params};

use crate::{
    ErrorCode, IntegrityReport, MigrationContext, MigrationError, Result, WithCode, lineage::sha256,
};

pub(crate) fn verify(
    db: &Connection,
    ctx: &MigrationContext,
    version: i64,
) -> Result<IntegrityReport> {
    crate::scope::verify(db, ctx, version)?;
    #[cfg(all(
        any(windows, test, feature = "desktop-service-tests"),
        feature = "desktop-development-006"
    ))]
    if version >= crate::lineage::WORK_METADATA_SCHEMA {
        crate::desktop_development::verify_work_metadata(db)?;
    }
    let failure = db
        .query_row("PRAGMA foreign_key_check", [], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<i64>>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .optional()
        .code(ErrorCode::MigrationFkCheckFailed)?;
    if let Some((table, rowid, parent)) = failure {
        return Err(MigrationError::new(
            ErrorCode::MigrationFkCheckFailed,
            format!("table {table}, rowid {rowid:?}, references {parent}"),
        ));
    }

    let mut stmt = db
        .prepare("PRAGMA integrity_check")
        .code(ErrorCode::MigrationIntegrityFailed)?;
    let mut rows = stmt.query([]).code(ErrorCode::MigrationIntegrityFailed)?;
    let first: Option<String> = rows
        .next()
        .code(ErrorCode::MigrationIntegrityFailed)?
        .map(|row| row.get(0))
        .transpose()
        .code(ErrorCode::MigrationIntegrityFailed)?;
    if first.as_deref() != Some("ok")
        || rows
            .next()
            .code(ErrorCode::MigrationIntegrityFailed)?
            .is_some()
    {
        return Err(MigrationError::new(
            ErrorCode::MigrationIntegrityFailed,
            format!("integrity_check: {first:?}"),
        ));
    }

    if version >= 2 {
        for table in [
            "revisions",
            "edit_sessions",
            "edit_operations",
            "save_checkpoints",
        ] {
            check_environment(db, ctx, table)?;
        }
    }
    if version >= 3 {
        check_environment(db, ctx, "command_receipts")?;
    }
    Ok(IntegrityReport { version })
}

fn check_environment(db: &Connection, ctx: &MigrationContext, table: &str) -> Result<()> {
    let mismatch = db.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE environment_id IS NOT ?1 OR project_id IS NOT ?2)"),
        params![ctx.environment_id, ctx.project_id], |row| row.get::<_, bool>(0),
    ).code(ErrorCode::MigrationIntegrityFailed)?;
    if mismatch {
        return Err(MigrationError::new(
            ErrorCode::DatabaseIdentityMismatch,
            format!("{table} contains a different environment or project"),
        ));
    }
    Ok(())
}

pub(crate) fn hash_legacy(db: &Connection) -> Result<()> {
    // Page the legacy rows by rowid and finish each query before updating.
    // SQLite does not define what a live cursor sees if its own table changes.
    let mut last_rowid = None;
    let mut select = db
        .prepare(
            "SELECT rowid, snapshot_json FROM revisions
         WHERE integrity_status='legacy_unverified'
           AND rowid>=coalesce(?1, -9223372036854775808) AND rowid IS NOT ?1
         ORDER BY rowid LIMIT 1",
        )
        .code(ErrorCode::MigrationSqlFailed)?;
    let mut update = db
        .prepare(
            "UPDATE revisions SET snapshot_hash=?1, integrity_status='verified'
         WHERE rowid=?2 AND integrity_status='legacy_unverified'",
        )
        .code(ErrorCode::MigrationSqlFailed)?;
    loop {
        let row = select
            .query_row([last_rowid], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })
            .optional()
            .code(ErrorCode::MigrationSqlFailed)?;
        let Some((rowid, snapshot)) = row else {
            return Ok(());
        };
        let changed = update
            .execute(params![sha256(snapshot.as_bytes()), rowid])
            .code(ErrorCode::MigrationSqlFailed)?;
        if changed != 1 {
            return Err(MigrationError::new(
                ErrorCode::MigrationIntegrityFailed,
                format!("Revision rowid {rowid} was not verified"),
            ));
        }
        last_rowid = Some(rowid);
    }
}
