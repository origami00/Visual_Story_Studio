use rusqlite::Connection;

use crate::{ErrorCode, MigrationContext, MigrationError, Result, WithCode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeViolationKind {
    NullWork,
    MissingWork,
    CrossWork,
    Project,
    Environment,
    Link,
    HistoricalSubject,
    HistoricalParent,
    SessionBaseRevision,
}

#[derive(Debug)]
pub struct ScopeViolation {
    pub entity: String,
    pub record_id: Option<String>,
    pub kind: ScopeViolationKind,
    pub related_id: Option<String>,
}

const DOCUMENT_SCOPE: &str = "
  SELECT 'document', d.id, CASE WHEN d.work_id IS NULL THEN 1 ELSE 2 END, d.work_id
    FROM documents d LEFT JOIN works w ON w.id=d.work_id WHERE w.id IS NULL
  UNION ALL
  SELECT 'document', d.id, 4, w.project_id
    FROM documents d JOIN works w ON w.id=d.work_id WHERE w.project_id IS NOT ?1
  UNION ALL
  SELECT 'story_node', n.id, 4, n.template_id
    FROM story_nodes n JOIN works w ON w.id=n.work_id
    LEFT JOIN structure_templates t ON t.id=n.template_id
    WHERE t.project_id IS NOT w.project_id OR w.project_id IS NOT ?1
  UNION ALL
  SELECT 'document_node_link', l.id,
         CASE WHEN d.id IS NULL OR n.id IS NULL OR v.id IS NULL OR v.node_id IS NOT l.node_id THEN 6
              WHEN dw.project_id IS NOT nw.project_id THEN 4 ELSE 3 END,
         l.document_id
    FROM document_node_links l LEFT JOIN documents d ON d.id=l.document_id
    LEFT JOIN story_nodes n ON n.id=l.node_id
    LEFT JOIN content_variants v ON v.id=l.content_variant_id
    LEFT JOIN works dw ON dw.id=d.work_id LEFT JOIN works nw ON nw.id=n.work_id
    WHERE d.id IS NULL OR n.id IS NULL OR v.id IS NULL OR v.node_id IS NOT l.node_id
       OR n.work_id IS NOT d.work_id
  UNION ALL
  SELECT 'document_item', i.id,
         CASE WHEN d.id IS NULL OR n.id IS NULL OR l.id IS NULL THEN 6
              WHEN dw.project_id IS NOT nw.project_id THEN 4 ELSE 3 END,
         i.variant_id
    FROM document_items i LEFT JOIN documents d ON d.id=i.document_id
    LEFT JOIN content_variants v ON v.id=i.variant_id
    LEFT JOIN story_nodes n ON n.id=v.node_id
    LEFT JOIN document_node_links l ON l.id=i.document_node_link_id
      AND l.document_id=i.document_id AND l.content_variant_id=i.variant_id
    LEFT JOIN works dw ON dw.id=d.work_id LEFT JOIN works nw ON nw.id=n.work_id
    WHERE i.variant_id IS NOT NULL AND (d.id IS NULL OR n.id IS NULL OR l.id IS NULL
            OR n.work_id IS NOT d.work_id)
  UNION ALL
  SELECT 'document_item', i.id, 6, i.standalone_content_block_id
    FROM document_items i LEFT JOIN content_blocks b
      ON b.id=i.standalone_content_block_id AND b.owner_document_id=i.document_id
    WHERE i.item_type='standalone_content' AND b.id IS NULL";

const SESSION_SCOPE: &str = "
  SELECT 'edit_session', s.id,
         CASE WHEN s.project_id IS NOT ?1
              OR (s.document_id IS NOT NULL AND dw.project_id IS NOT s.project_id)
              OR (s.variant_id IS NOT NULL AND vw.project_id IS NOT s.project_id)
          THEN 4 WHEN s.environment_id IS NOT ?2 THEN 5 ELSE 3 END,
         COALESCE(s.document_id,s.variant_id)
    FROM edit_sessions s
    LEFT JOIN documents d ON d.id=s.document_id
    LEFT JOIN works dw ON dw.id=d.work_id
    LEFT JOIN content_variants v ON v.id=s.variant_id
    LEFT JOIN story_nodes n ON n.id=v.node_id
    LEFT JOIN works vw ON vw.id=n.work_id
    WHERE s.project_id IS NOT ?1 OR s.environment_id IS NOT ?2
       OR (s.document_id IS NOT NULL AND dw.project_id IS NOT s.project_id)
       OR (s.variant_id IS NOT NULL AND vw.project_id IS NOT s.project_id)
       OR (s.document_id IS NOT NULL AND s.variant_id IS NOT NULL AND d.work_id IS NOT n.work_id)
  UNION ALL
  SELECT 'edit_session', s.id, 9, s.base_revision_id
    FROM edit_sessions s LEFT JOIN revisions r ON r.id=s.base_revision_id
    WHERE s.base_revision_id IS NOT NULL
      AND (r.id IS NULL OR r.project_id IS NOT s.project_id
        OR r.environment_id IS NOT s.environment_id)";

const LEGACY_HISTORY: &str = "
  SELECT 'legacy_revision', r.id, 7, r.entity_id
    FROM revisions r
    LEFT JOIN works w ON r.entity_type='work' AND w.id=r.entity_id
    LEFT JOIN documents d ON r.entity_type='document' AND d.id=r.entity_id
    LEFT JOIN content_variants v ON r.entity_type='content_variant' AND v.id=r.entity_id
    LEFT JOIN story_nodes n ON n.id=v.node_id OR (r.entity_type='story_node' AND n.id=r.entity_id)
    LEFT JOIN works ancestor ON ancestor.id=COALESCE(d.work_id,n.work_id)
    WHERE CASE r.entity_type
      WHEN 'project' THEN r.entity_id WHEN 'work' THEN w.project_id
      ELSE ancestor.project_id END IS NOT ?1";

const HISTORY_SCOPE: &str = "
  WITH current_subjects(type, id, project_id) AS (
    SELECT 'project', id, NULL FROM projects
    UNION ALL SELECT 'work', id, project_id FROM works
    UNION ALL SELECT 'document', d.id, w.project_id FROM documents d JOIN works w ON w.id=d.work_id
    UNION ALL SELECT 'story_node', n.id, w.project_id FROM story_nodes n JOIN works w ON w.id=n.work_id
    UNION ALL SELECT 'content_variant', v.id, w.project_id FROM content_variants v
      JOIN story_nodes n ON n.id=v.node_id JOIN works w ON w.id=n.work_id
  )
  SELECT 'revision_subject', c.id, 7, c.type FROM current_subjects c
    LEFT JOIN revision_subjects s ON s.subject_type=c.type AND s.subject_id=c.id
    WHERE s.subject_type IS NULL OR s.project_id IS NOT c.project_id
  UNION ALL
  SELECT 'revision_subject', s.subject_id, 7, s.subject_type
    FROM revision_subjects s
    LEFT JOIN current_subjects c ON c.type=s.subject_type AND c.id=s.subject_id
    WHERE s.subject_type IN ('project','work','document','story_node','content_variant')
      AND c.type IS NULL AND s.lifecycle_state='active'
  UNION ALL
  SELECT 'revision_subject', s.subject_id, 4, s.subject_type
    FROM revision_subjects s
    WHERE (s.subject_type='project' AND s.subject_id IS NOT ?1)
       OR (s.subject_type<>'project' AND s.project_id IS NOT ?1)
  UNION ALL
  SELECT 'revision', r.id,
         CASE WHEN r.project_id IS NOT ?1 THEN 4 WHEN r.environment_id IS NOT ?2 THEN 5 ELSE 7 END,
         r.subject_id
    FROM revisions r
    LEFT JOIN revision_subjects s ON s.subject_type=r.subject_type AND s.subject_id=r.subject_id
    LEFT JOIN current_subjects c ON c.type=r.subject_type AND c.id=r.subject_id
    WHERE r.project_id IS NOT ?1 OR r.environment_id IS NOT ?2 OR s.subject_type IS NULL
       OR (r.subject_type='project' AND (s.project_id IS NOT NULL OR r.subject_id IS NOT r.project_id))
       OR (r.subject_type<>'project' AND s.project_id IS NOT r.project_id)
       OR (r.subject_type IN ('project','work','document','story_node','content_variant')
         AND c.type IS NULL AND s.lifecycle_state='active')
  UNION ALL
  SELECT 'revision', r.id, 8, r.parent_revision_id
    FROM revisions r LEFT JOIN revisions p ON p.id=r.parent_revision_id
    WHERE r.parent_revision_id IS NOT NULL
      AND (p.id IS NULL OR p.project_id IS NOT r.project_id OR p.environment_id IS NOT r.environment_id
        OR p.subject_type IS NOT r.subject_type OR p.subject_id IS NOT r.subject_id)";

pub(crate) fn verify(db: &Connection, ctx: &MigrationContext, version: i64) -> Result<()> {
    let mut problems = Vec::new();
    read(db, DOCUMENT_SCOPE, [&ctx.project_id], &mut problems)?;
    if ctx.is_product() {
        read(
            db,
            "SELECT 'work', id, 4, project_id FROM works WHERE project_id IS NOT ?1",
            [&ctx.project_id],
            &mut problems,
        )?;
    }
    if version >= 2 {
        read(
            db,
            SESSION_SCOPE,
            [&ctx.project_id, &ctx.environment_id],
            &mut problems,
        )?;
        read(
            db,
            HISTORY_SCOPE,
            [&ctx.project_id, &ctx.environment_id],
            &mut problems,
        )?;
    } else if ctx.is_product() {
        read(db, LEGACY_HISTORY, [&ctx.project_id], &mut problems)?;
    }
    #[cfg(feature = "desktop-development-story")]
    verify_story_subjects(db, ctx, version, &mut problems)?;
    if problems.is_empty() {
        return Ok(());
    }
    let first = &problems[0];
    let mut error = MigrationError::new(
        ErrorCode::DocumentWorkScopeInvalid,
        format!(
            "{} scope violation(s); first: {} {:?} {:?}, related {:?}",
            problems.len(),
            first.entity,
            first.record_id,
            first.kind,
            first.related_id
        ),
    );
    error.scope_violations = problems;
    Err(error)
}

fn read(
    db: &Connection,
    sql: &str,
    bindings: impl rusqlite::Params,
    problems: &mut Vec<ScopeViolation>,
) -> Result<()> {
    let mut statement = db.prepare(sql).code(ErrorCode::MigrationIntegrityFailed)?;
    let results = statement
        .query_map(bindings, |row| {
            let kind = match row.get::<_, u8>(2)? {
                1 => ScopeViolationKind::NullWork,
                2 => ScopeViolationKind::MissingWork,
                3 => ScopeViolationKind::CrossWork,
                4 => ScopeViolationKind::Project,
                5 => ScopeViolationKind::Environment,
                6 => ScopeViolationKind::Link,
                7 => ScopeViolationKind::HistoricalSubject,
                8 => ScopeViolationKind::HistoricalParent,
                9 => ScopeViolationKind::SessionBaseRevision,
                value => {
                    return Err(rusqlite::Error::IntegralValueOutOfRange(
                        2,
                        i64::from(value),
                    ));
                }
            };
            Ok(ScopeViolation {
                entity: row.get(0)?,
                record_id: row.get(1)?,
                kind,
                related_id: row.get(3)?,
            })
        })
        .code(ErrorCode::MigrationIntegrityFailed)?;
    for problem in results {
        problems.push(problem.code(ErrorCode::MigrationIntegrityFailed)?);
    }
    Ok(())
}

// A syntactically valid typed subject can still point at no canonical fact, or
// mark an archived fact as active. Check only domains installed at this step.
// All table names and subject kinds come from this compiled list.
#[cfg(feature = "desktop-development-story")]
fn verify_story_subjects(
    db: &Connection,
    ctx: &MigrationContext,
    version: i64,
    problems: &mut Vec<ScopeViolation>,
) -> Result<()> {
    for (introduced, table, kind, has_archive_status) in [
        (7, "story_events", "story_event", true),
        (8, "characters", "character", true),
        (10, "lore_entities", "lore_entity", true),
        (14, "character_arcs", "character_arc", false),
    ] {
        if version < introduced {
            continue;
        }
        let archive = if has_archive_status {
            "WHEN c.status='archived' THEN 'archived'"
        } else {
            ""
        };
        let sql = format!(
            "SELECT 'revision_subject', c.id, 7, ?2 FROM {table} c
             LEFT JOIN revision_subjects s ON s.subject_type=?2 AND s.subject_id=c.id
             WHERE c.project_id IS NOT ?1 OR s.project_id IS NOT c.project_id
                OR s.lifecycle_state IS NOT CASE WHEN c.deleted_at IS NOT NULL THEN 'deleted'
                   {archive} ELSE 'active' END
             UNION ALL
             SELECT 'revision_subject', s.subject_id, 7, ?2 FROM revision_subjects s
             LEFT JOIN {table} c ON c.id=s.subject_id AND c.project_id=s.project_id
             WHERE s.subject_type=?2 AND s.lifecycle_state='active' AND c.id IS NULL"
        );
        read(db, &sql, [ctx.project_id.as_str(), kind], problems)?;
    }
    Ok(())
}
