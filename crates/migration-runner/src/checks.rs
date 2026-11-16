use rusqlite::{Connection, OptionalExtension, params};

use crate::{
    ErrorCode, IntegrityReport, MigrationContext, MigrationError, Result, WithCode, lineage::sha256,
};

const DOCUMENT_SCOPE: &str = "
    SELECT 'document ' || quote(d.id) || ' has no valid Work'
      FROM documents d LEFT JOIN works w ON w.id=d.work_id WHERE w.id IS NULL
    UNION ALL
    SELECT 'document-node link ' || quote(l.id) || ' crosses Work'
      FROM document_node_links l JOIN documents d ON d.id=l.document_id
      JOIN story_nodes n ON n.id=l.node_id WHERE n.work_id IS NOT d.work_id
    UNION ALL
    SELECT 'document item ' || quote(i.id) || ' crosses Work'
      FROM document_items i JOIN documents d ON d.id=i.document_id
      JOIN content_variants v ON v.id=i.variant_id JOIN story_nodes n ON n.id=v.node_id
      WHERE n.work_id IS NOT d.work_id
    LIMIT 1";

const SESSION_SCOPE: &str = "
    SELECT 'edit session ' || quote(s.id) || ' crosses Work or Project'
      FROM edit_sessions s
      LEFT JOIN documents d ON d.id=s.document_id
      LEFT JOIN works dw ON dw.id=d.work_id
      LEFT JOIN content_variants v ON v.id=s.variant_id
      LEFT JOIN story_nodes n ON n.id=v.node_id
      LEFT JOIN works vw ON vw.id=n.work_id
      WHERE (s.document_id IS NOT NULL AND dw.project_id IS NOT s.project_id)
         OR (s.variant_id IS NOT NULL AND vw.project_id IS NOT s.project_id)
         OR (s.document_id IS NOT NULL AND s.variant_id IS NOT NULL AND d.work_id IS NOT n.work_id)
      LIMIT 1";

pub(crate) fn verify(
    db: &Connection,
    ctx: &MigrationContext,
    version: i64,
) -> Result<IntegrityReport> {
    // Check Document ownership before generic FK diagnostics so invalid legacy
    // Work references produce an actionable record identifier.
    check_scope(db, DOCUMENT_SCOPE)?;
    if version >= 2 {
        check_scope(db, SESSION_SCOPE)?;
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

fn check_scope(db: &Connection, sql: &str) -> Result<()> {
    let detail: Option<String> = db
        .query_row(sql, [], |row| row.get(0))
        .optional()
        .code(ErrorCode::MigrationIntegrityFailed)?;
    if let Some(detail) = detail {
        return Err(MigrationError::new(
            ErrorCode::DocumentWorkScopeInvalid,
            detail,
        ));
    }
    Ok(())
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
