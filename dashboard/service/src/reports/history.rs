//! Immutable, project-scoped history. All multi-query reads share a SQLite snapshot.
//!
//! Sessions use descending session-number keysets (exclusive `before`, 1..=100).
//! Session detail exposes the latest 100 revision references, newest first. Compare
//! the oldest returned revision with 1 to detect older history; every older revision
//! remains available through `report(..., Some(revision))`. No history is deleted.
//! Archived projects are hidden just like missing projects. Legacy JSON shapes are
//! explicitly unsupported, never reconstructed from today's task/evidence state.

use sqlx::{Connection, Row, SqliteConnection};

use super::{
    AgentSessionRef, Binding, CoverageIndex, ReportError, RevisionRef, Sealed, Section,
    SessionDetail, SessionRow,
};
use crate::RoundStore;

const PAGE_LIMIT: u32 = 100;
const TASK_LIMIT: usize = 1_000;
const JSON_LIMIT: usize = 1_048_576;

pub(crate) fn safe_id(id: &str) -> bool {
    !matches!(id, "" | "." | "..")
        && id.len() <= 256
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
}

fn identity(project: &str, session: Option<&str>) -> Result<(), ReportError> {
    if !super::safe_id(project) || session.is_some_and(|id| !safe_id(id)) {
        return Err(ReportError::Invalid);
    }
    Ok(())
}

async fn project_exists(db: &mut SqliteConnection, project: &str) -> Result<(), ReportError> {
    if sqlx::query_scalar::<_, i64>(
        "SELECT 1 FROM projects WHERE project_id = ? AND archived_at IS NULL",
    )
    .bind(project)
    .fetch_optional(db)
    .await?
    .is_none()
    {
        return Err(ReportError::NotFound);
    }
    Ok(())
}

fn session_row(row: &sqlx::sqlite::SqliteRow) -> Result<SessionRow, ReportError> {
    let id: String = row.try_get("session_id")?;
    if !safe_id(&id) {
        return Err(ReportError::Unsupported);
    }
    Ok(SessionRow {
        session_id: id,
        session_number: row.try_get::<i64, _>("session_number")?.to_string(),
        session_status: row.try_get("session_status")?,
        started_at: row.try_get("started_at")?,
        latest_revision: u32::try_from(row.try_get::<i64, _>("latest_revision")?)
            .map_err(|_| ReportError::Unsupported)?,
    })
}

/// Return a bounded page; pass the last row's session_number as exclusive before.
pub async fn sessions(
    store: &mut RoundStore,
    project: &str,
    before: Option<i64>,
    limit: u32,
) -> Result<Vec<SessionRow>, ReportError> {
    identity(project, None)?;
    if limit == 0 || limit > PAGE_LIMIT || before.is_some_and(|number| number <= 0) {
        return Err(ReportError::Invalid);
    }
    let mut tx = store.connection.begin().await?;
    project_exists(&mut tx, project).await?;
    let rows = sqlx::query(
        "SELECT s.session_id, s.session_number, s.session_status, s.started_at,
         COALESCE((SELECT MAX(r.revision) FROM development_reports r
           WHERE r.project_id = s.project_id AND r.development_session_id = s.session_id), 0)
           AS latest_revision
         FROM development_sessions s WHERE s.project_id = ?
           AND (? IS NULL OR s.session_number < ?)
         ORDER BY s.session_number DESC LIMIT ?",
    )
    .bind(project)
    .bind(before)
    .bind(before)
    .bind(i64::from(limit))
    .fetch_all(&mut *tx)
    .await?;
    let result = rows.iter().map(session_row).collect::<Result<_, _>>()?;
    tx.commit().await?;
    Ok(result)
}

/// Latest 100 immutable revision references, newest first; explicit report revision
/// lookup supports older revisions without depending on this bounded discovery page.
pub async fn session(
    store: &mut RoundStore,
    project: &str,
    session_id: &str,
) -> Result<SessionDetail, ReportError> {
    identity(project, Some(session_id))?;
    let mut tx = store.connection.begin().await?;
    project_exists(&mut tx, project).await?;
    let row = sqlx::query(
        "SELECT s.session_id, s.session_number, s.session_status, s.started_at,
         COALESCE((SELECT MAX(r.revision) FROM development_reports r
           WHERE r.project_id = s.project_id AND r.development_session_id = s.session_id), 0)
           AS latest_revision
         FROM development_sessions s WHERE s.project_id = ? AND s.session_id = ?",
    )
    .bind(project)
    .bind(session_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ReportError::NotFound)?;
    let session = session_row(&row)?;
    let task_uuids = sqlx::query_scalar::<_, String>(
        "SELECT task_uuid FROM development_session_tasks
         WHERE project_id = ? AND development_session_id = ? ORDER BY task_uuid LIMIT ?",
    )
    .bind(project)
    .bind(session_id)
    .bind((TASK_LIMIT + 1) as i64)
    .fetch_all(&mut *tx)
    .await?;
    if task_uuids.len() > TASK_LIMIT {
        return Err(ReportError::Limit);
    }
    if task_uuids.iter().any(|id| !crate::store::is_uuid(id)) {
        return Err(ReportError::Unsupported);
    }
    // Only immutable stored metadata is exposed here. The typed report endpoint
    // verifies shape/hash before returning any paragraphs or public sources.
    let rows = sqlx::query(
        "SELECT report_id, revision, cutoff_sequence, content_hash FROM development_reports
         WHERE project_id = ? AND development_session_id = ? ORDER BY revision DESC LIMIT ?",
    )
    .bind(project)
    .bind(session_id)
    .bind(i64::from(PAGE_LIMIT))
    .fetch_all(&mut *tx)
    .await?;
    let mut revisions = Vec::with_capacity(rows.len());
    for row in rows {
        let id: String = row.try_get("report_id")?;
        if !safe_id(&id) {
            return Err(ReportError::Unsupported);
        }
        revisions.push(RevisionRef {
            report_id: id,
            revision: u32::try_from(row.try_get::<i64, _>("revision")?)
                .map_err(|_| ReportError::Unsupported)?,
            cutoff_sequence: row.try_get::<i64, _>("cutoff_sequence")?.to_string(),
            content_hash: hex::encode(row.try_get::<Vec<u8>, _>("content_hash")?),
        });
    }
    let agents = sqlx::query(
        "SELECT s.agent_session_id, a.agent_id FROM agent_sessions s
         JOIN agents a ON a.agent_uuid = s.agent_uuid
         WHERE s.project_id = ? AND s.development_session_id = ?
         ORDER BY s.agent_session_id LIMIT ?",
    )
    .bind(project)
    .bind(session_id)
    .bind((TASK_LIMIT + 1) as i64)
    .fetch_all(&mut *tx)
    .await?;
    if agents.len() > TASK_LIMIT {
        return Err(ReportError::Limit);
    }
    let mut agent_sessions = Vec::with_capacity(agents.len());
    for row in agents {
        let id: String = row.try_get("agent_session_id")?;
        let agent_id: String = row.try_get("agent_id")?;
        if !crate::store::is_uuid(&id) || !safe_id(&agent_id) {
            return Err(ReportError::Unsupported);
        }
        agent_sessions.push(AgentSessionRef {
            agent_session_id: id,
            agent_id,
        });
    }
    let event_watermark = sqlx::query_scalar::<_, i64>(
        "SELECT COALESCE(MAX(sequence_number), 0) FROM development_events
         WHERE project_id = ? AND development_session_id = ?",
    )
    .bind(project)
    .bind(session_id)
    .fetch_one(&mut *tx)
    .await?
    .to_string();
    tx.commit().await?;
    Ok(SessionDetail {
        session,
        task_uuids,
        revisions,
        agent_sessions,
        event_watermark,
    })
}

fn fields(value: &serde_json::Value, expected: &[&str]) -> bool {
    value.as_object().is_some_and(|object| {
        object.len() == expected.len() && expected.iter().all(|field| object.contains_key(*field))
    })
}

fn decode(
    sections_json: &str,
    coverage_json: &str,
) -> Result<(Vec<Section>, CoverageIndex), ReportError> {
    if sections_json.len() > JSON_LIMIT || coverage_json.len() > JSON_LIMIT {
        return Err(ReportError::Limit);
    }
    let sections: serde_json::Value =
        serde_json::from_str(sections_json).map_err(|_| ReportError::Unsupported)?;
    let coverage: serde_json::Value =
        serde_json::from_str(coverage_json).map_err(|_| ReportError::Unsupported)?;
    // Exact whitelists exclude unknown locator/argv/credential/link fields even
    // when Serde would otherwise ignore them. Legacy v1 object sections fail here.
    if !sections.as_array().is_some_and(|sections| {
        sections.len() == 7
            && sections
                .iter()
                .zip(["A", "B", "C", "D", "E", "F", "G"])
                .all(|(s, code)| {
                    fields(s, &["code", "title", "entries"])
                        && s["code"].as_str() == Some(code)
                        && s["entries"].as_array().is_some_and(|entries| {
                            entries.iter().all(|e| {
                                fields(e, &["kind", "text", "source_ids", "cutoff_sequence"])
                            })
                        })
                })
    }) || !fields(&coverage, &["sources", "gaps"])
        || !coverage["sources"]
            .as_array()
            .is_some_and(|sources| sources.iter().all(|s| fields(s, &["id", "kind", "label"])))
    {
        return Err(ReportError::Unsupported);
    }
    Ok((
        serde_json::from_value(sections).map_err(|_| ReportError::Unsupported)?,
        serde_json::from_value(coverage).map_err(|_| ReportError::Unsupported)?,
    ))
}

fn public_report(sections: &[Section], coverage: &CoverageIndex) -> bool {
    coverage
        .gaps
        .iter()
        .all(|gap| super::public_text(gap, 16_384))
        && coverage.sources.iter().all(|source| {
            super::public_text(&source.kind, 256) && super::public_text(&source.label, 4_096)
        })
        && sections.iter().all(|section| {
            super::public_text(&section.title, 512)
                && section.entries.iter().all(|entry| {
                    super::public_text(&entry.text, 16_384)
                        && (!matches!(entry.kind, super::EntryKind::Declaration)
                            || !entry.source_ids.iter().any(|id| {
                                coverage.sources.iter().any(|source| {
                                    &source.id == id
                                        && (source.kind == "operator_declaration"
                                            || matches!(
                                                source.label.as_str(),
                                                "Authenticated session initiator submission"
                                                    | "Operator session creation"
                                            ))
                                })
                            })
                            || super::public_declaration(&entry.text, 16_384))
                })
        })
}

/// Read sealed bytes only, verify the supported public shape and its stored hash.
/// A missing revision is NotFound; an incompatible shape is Unsupported, while
/// a known-format hash or sealed evidence-link mismatch is Integrity.
pub async fn report(
    store: &mut RoundStore,
    project: &str,
    session_id: &str,
    revision: Option<u32>,
) -> Result<Sealed, ReportError> {
    report_query(project, session_id, revision)?;
    let mut tx = store.connection.begin().await?;
    project_exists(&mut tx, project).await?;
    let sealed = sealed_in(&mut tx, project, session_id, revision).await?;
    tx.commit().await?;
    Ok(sealed)
}

/// Return the same public revision available in history, scoped to the current
/// native operator grant. Authorize and load the revision in one read snapshot.
pub(crate) async fn operator_report(
    store: &mut RoundStore,
    binding: &Binding,
    session_id: &str,
    revision: Option<u32>,
) -> Result<Sealed, ReportError> {
    report_query(&binding.project_id, session_id, revision)?;
    let mut tx = store.connection.begin().await?;
    super::authorized_session(&mut tx, binding, session_id).await?;
    let sealed = sealed_in(&mut tx, &binding.project_id, session_id, revision).await?;
    tx.commit().await?;
    Ok(sealed)
}

fn report_query(project: &str, session_id: &str, revision: Option<u32>) -> Result<(), ReportError> {
    identity(project, Some(session_id))?;
    if revision == Some(0) {
        return Err(ReportError::Invalid);
    }
    Ok(())
}

// Both historical reads and the next revision verify the same immutable predecessor.
pub(super) async fn sealed_in(
    db: &mut SqliteConnection,
    project: &str,
    session_id: &str,
    revision: Option<u32>,
) -> Result<Sealed, ReportError> {
    let row = sqlx::query(
        "SELECT report_id, revision, cutoff_sequence, CASE WHEN length(CAST(sections_json AS BLOB)) <= ? THEN sections_json END AS sections_json,
                CASE WHEN length(CAST(coverage_json AS BLOB)) <= ? THEN coverage_json END AS coverage_json, content_hash
         FROM development_reports WHERE project_id = ? AND development_session_id = ?
           AND (? IS NULL OR revision = ?) ORDER BY revision DESC LIMIT 1",
    )
    .bind(JSON_LIMIT as i64)
    .bind(JSON_LIMIT as i64)
    .bind(project)
    .bind(session_id)
    .bind(revision.map(i64::from))
    .bind(revision.map(i64::from))
    .fetch_optional(&mut *db)
    .await?
    .ok_or(ReportError::NotFound)?;
    let id: String = row.try_get("report_id")?;
    if !safe_id(&id) {
        return Err(ReportError::Unsupported);
    }
    let rev =
        u32::try_from(row.try_get::<i64, _>("revision")?).map_err(|_| ReportError::Unsupported)?;
    let cutoff = row.try_get::<i64, _>("cutoff_sequence")?.to_string();
    let (sections, coverage) = decode(
        row.try_get::<Option<&str>, _>("sections_json")?
            .ok_or(ReportError::Limit)?,
        row.try_get::<Option<&str>, _>("coverage_json")?
            .ok_or(ReportError::Limit)?,
    )?;
    let hash = super::report_hash(project, session_id, &id, rev, &cutoff, &sections, &coverage)?;
    if hash != hex::encode(row.try_get::<Vec<u8>, _>("content_hash")?) {
        return Err(ReportError::Integrity);
    }
    // Matching hashes prove immutability, not suitability for a browser. Earlier
    // writers may have sealed private prose; refuse it without echoing contents.
    if !public_report(&sections, &coverage) {
        return Err(ReportError::Unsupported);
    }
    let source_ids: std::collections::BTreeSet<_> =
        coverage.sources.iter().map(|s| &s.id).collect();
    if source_ids.len() != coverage.sources.len()
        || coverage.sources.iter().any(|source| {
            let Some((kind, id)) = source.id.split_once(':') else {
                return true;
            };
            match kind {
                "event" | "task" | "session" | "agent-session" => !crate::store::is_uuid(id),
                "evidence" => {
                    id.is_empty()
                        || id.len() > 256
                        || !id
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
                }
                _ => true,
            }
        })
        || sections.iter().flat_map(|s| &s.entries).any(|entry| {
            entry.source_ids.iter().any(|id| !source_ids.contains(id))
                || entry.cutoff_sequence.parse::<i64>().map_or(true, |n| {
                    n < 0
                        || n.to_string() != entry.cutoff_sequence
                        || n > cutoff.parse::<i64>().unwrap_or(-1)
                })
        })
    {
        return Err(ReportError::Unsupported);
    }
    // The SQL evidence links and the hashed frozen source index must describe
    // precisely the same evidence set. Never substitute today's evidence rows.
    let expected_evidence: std::collections::BTreeSet<String> = coverage
        .sources
        .iter()
        .filter_map(|source| source.id.strip_prefix("evidence:").map(str::to_owned))
        .collect();
    let evidence_links = sqlx::query_scalar::<_, String>(
        "SELECT evidence_id FROM report_sources
         WHERE project_id = ? AND report_id = ? AND revision = ?
         ORDER BY evidence_id LIMIT ?",
    )
    .bind(project)
    .bind(&id)
    .bind(i64::from(rev))
    .bind((expected_evidence.len() + 1) as i64)
    .fetch_all(&mut *db)
    .await?;
    if evidence_links
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>()
        != expected_evidence
    {
        return Err(ReportError::Integrity);
    }
    Ok(Sealed {
        report_id: id,
        session_id: session_id.to_owned(),
        revision: rev,
        cutoff_sequence: cutoff,
        content_hash: hash,
        sections,
        sources: coverage.sources,
        gaps: coverage.gaps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Connection;

    const PROJECT: &str = "10000000-0000-4000-8000-000000000001";
    const OTHER: &str = "10000000-0000-4000-8000-000000000002";
    const SESSION: &str = "30000000-0000-4000-8000-000000000001";

    async fn fixture() -> RoundStore {
        let mut db = SqliteConnection::connect(":memory:").await.unwrap();
        sqlx::raw_sql(include_str!("../../migrations/0001_round.sql"))
            .execute(&mut db)
            .await
            .unwrap();
        for project in [PROJECT, OTHER] {
            sqlx::query(
                "INSERT INTO projects(project_id, repository_id, name) VALUES(?, ?, 'Synthetic')",
            )
            .bind(project)
            .bind(project)
            .execute(&mut db)
            .await
            .unwrap();
            sqlx::query("INSERT INTO development_sessions(project_id, session_id, session_number, initiator) VALUES(?, ?, 1, 'private-principal')")
                .bind(project).bind(SESSION).execute(&mut db).await.unwrap();
        }
        RoundStore::from_connection(db)
    }

    async fn sealed(store: &mut RoundStore, revision: u32, text: &str, corrupt: bool) {
        let sections: Vec<Section> = ["A", "B", "C", "D", "E", "F", "G"]
            .iter()
            .map(|code| Section {
                code: code.to_string(),
                title: text.to_owned(),
                entries: vec![],
            })
            .collect();
        let coverage = CoverageIndex {
            sources: vec![],
            gaps: vec!["Not observed".to_owned()],
        };
        let hash = super::super::report_hash(
            PROJECT,
            SESSION,
            "sealed-report",
            revision,
            "0",
            &sections,
            &coverage,
        )
        .unwrap();
        sqlx::query("INSERT INTO development_reports(project_id, report_id, development_session_id, revision, cutoff_sequence, sections_json, coverage_json, content_hash) VALUES(?, 'sealed-report', ?, ?, 0, ?, ?, ?)")
            .bind(PROJECT).bind(SESSION).bind(i64::from(revision))
            .bind(serde_json::to_string(&sections).unwrap())
            .bind(serde_json::to_string(&coverage).unwrap())
            .bind(if corrupt { vec![0; 32] } else { hex::decode(hash).unwrap() })
            .execute(&mut store.connection).await.unwrap();
    }

    #[tokio::test]
    async fn keyset_is_project_scoped_exclusive_and_validated() {
        let mut store = fixture().await;
        for number in 2..=3 {
            sqlx::query("INSERT INTO development_sessions(project_id, session_id, session_number, initiator) VALUES(?, ?, ?, 'private')")
                .bind(PROJECT).bind(format!("30000000-0000-4000-8000-{number:012}"))
                .bind(number).execute(&mut store.connection).await.unwrap();
        }
        let page = sessions(&mut store, PROJECT, None, 2).await.unwrap();
        assert_eq!(
            page.iter()
                .map(|s| s.session_number.as_str())
                .collect::<Vec<_>>(),
            ["3", "2"]
        );
        let page = sessions(&mut store, PROJECT, Some(2), 2).await.unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].session_number, "1");
        assert!(matches!(
            sessions(&mut store, PROJECT, None, 101).await,
            Err(ReportError::Invalid)
        ));
        assert!(matches!(
            sessions(&mut store, PROJECT, Some(0), 1).await,
            Err(ReportError::Invalid)
        ));
        assert!(matches!(
            sessions(&mut store, PROJECT, None, 0).await,
            Err(ReportError::Invalid)
        ));
    }

    #[tokio::test]
    async fn stable_old_revision_survives_new_revision_and_current_changes() {
        let mut store = fixture().await;
        sealed(&mut store, 1, "Original", false).await;
        let old = report(&mut store, PROJECT, SESSION, Some(1)).await.unwrap();
        sealed(&mut store, 2, "Late facts", false).await;
        sqlx::query("UPDATE projects SET name = 'Changed current name' WHERE project_id = ?")
            .bind(PROJECT)
            .execute(&mut store.connection)
            .await
            .unwrap();
        let again = report(&mut store, PROJECT, SESSION, Some(1)).await.unwrap();
        assert_eq!(old.content_hash, again.content_hash);
        assert_eq!(again.sections[0].title, "Original");
        assert_eq!(
            report(&mut store, PROJECT, SESSION, None)
                .await
                .unwrap()
                .revision,
            2
        );
        assert!(matches!(
            report(&mut store, OTHER, SESSION, Some(1)).await,
            Err(ReportError::NotFound)
        ));
        assert!(matches!(
            report(&mut store, PROJECT, SESSION, Some(3)).await,
            Err(ReportError::NotFound)
        ));
        assert!(matches!(
            report(&mut store, PROJECT, SESSION, Some(0)).await,
            Err(ReportError::Invalid)
        ));
    }

    #[tokio::test]
    async fn legacy_and_corruption_are_explicit_and_do_not_hide_old_revisions() {
        let mut store = fixture().await;
        sealed(&mut store, 1, "Valid", false).await;
        sealed(&mut store, 2, "Corrupt", true).await;
        assert!(matches!(
            report(&mut store, PROJECT, SESSION, None).await,
            Err(ReportError::Integrity)
        ));
        sqlx::query("INSERT INTO development_reports(project_id, report_id, development_session_id, revision, cutoff_sequence, sections_json, coverage_json, content_hash) VALUES(?, 'legacy', ?, 3, 0, '{}', '{}', ?)")
            .bind(PROJECT).bind(SESSION).bind(vec![1u8; 32]).execute(&mut store.connection).await.unwrap();
        assert!(matches!(
            report(&mut store, PROJECT, SESSION, None).await,
            Err(ReportError::Unsupported)
        ));
        assert_eq!(
            report(&mut store, PROJECT, SESSION, Some(1))
                .await
                .unwrap()
                .revision,
            1
        );
        let detail = session(&mut store, PROJECT, SESSION).await.unwrap();
        assert_eq!(detail.session.latest_revision, 3);
        assert_eq!(detail.revisions.len(), 3);
        assert_eq!(detail.revisions[0].revision, 3);
    }

    #[tokio::test]
    async fn revision_window_keeps_old_reports_accessible() {
        let mut store = fixture().await;
        for revision in 1..=101 {
            sealed(&mut store, revision, "Stored", false).await;
        }
        let detail = session(&mut store, PROJECT, SESSION).await.unwrap();
        assert_eq!(detail.session.latest_revision, 101);
        assert_eq!(detail.revisions.len(), 100);
        assert_eq!(detail.revisions.last().unwrap().revision, 2);
        assert_eq!(
            report(&mut store, PROJECT, SESSION, Some(1))
                .await
                .unwrap()
                .revision,
            1
        );
    }

    #[tokio::test]
    async fn matching_hash_does_not_publish_unsafe_historical_text() {
        let mut store = fixture().await;
        sealed(&mut store, 1, r"C:\Users\synthetic\private", false).await;
        assert!(matches!(
            report(&mut store, PROJECT, SESSION, Some(1)).await,
            Err(ReportError::Unsupported)
        ));
        assert_eq!(
            session(&mut store, PROJECT, SESSION)
                .await
                .unwrap()
                .revisions
                .len(),
            1
        );
        assert_eq!(
            sessions(&mut store, PROJECT, None, 1).await.unwrap().len(),
            1
        );
    }

    #[test]
    fn historical_privacy_checks_cover_all_prose_and_attributed_declarations() {
        let base_sections: Vec<Section> = ["A", "B", "C", "D", "E", "F", "G"]
            .iter()
            .map(|code| Section {
                code: code.to_string(),
                title: "Safe".to_owned(),
                entries: vec![],
            })
            .collect();
        let base_coverage = serde_json::json!({"sources":[{
            "id":format!("session:{SESSION}"), "kind":"operator_declaration", "label":"Summary"
        }],"gaps":[]});
        let unsafe_text = "token=synthetic-private-value";
        for field in ["kind", "label"] {
            let mut value = base_coverage.clone();
            value["sources"][0][field] = unsafe_text.into();
            let coverage: CoverageIndex = serde_json::from_value(value).unwrap();
            assert!(!public_report(&base_sections, &coverage));
        }
        let mut value = base_coverage.clone();
        value["gaps"] = serde_json::json!([unsafe_text]);
        assert!(!public_report(
            &base_sections,
            &serde_json::from_value(value).unwrap()
        ));
        let coverage: CoverageIndex = serde_json::from_value(base_coverage).unwrap();
        let mut sections = base_sections;
        sections[0].entries.push(super::super::Entry {
            kind: super::super::EntryKind::Declaration,
            text: "a".repeat(64),
            source_ids: vec![format!("session:{SESSION}")],
            cutoff_sequence: "0".to_owned(),
        });
        assert!(!public_report(&sections, &coverage));
        // Structured source hashes remain valid as ordinary observed facts.
        sections[0].entries[0].kind = super::super::EntryKind::Fact;
        assert!(public_report(&sections, &coverage));
        sections[0].entries[0].text = unsafe_text.to_owned();
        assert!(!public_report(&sections, &coverage));
    }

    #[tokio::test]
    async fn sealed_evidence_links_must_exactly_match_frozen_index() {
        for link_count in 0..=2 {
            let mut store = fixture().await;
            let sections: Vec<Section> = ["A", "B", "C", "D", "E", "F", "G"]
                .iter()
                .map(|code| Section {
                    code: code.to_string(),
                    title: "Stored".to_owned(),
                    entries: vec![],
                })
                .collect();
            let coverage = CoverageIndex {
                sources: vec![super::super::Source {
                    id: "evidence:one".to_owned(),
                    kind: "synthetic".to_owned(),
                    label: "Frozen source".to_owned(),
                }],
                gaps: vec![],
            };
            let hash = super::super::report_hash(
                PROJECT,
                SESSION,
                "opaque-report",
                1,
                "0",
                &sections,
                &coverage,
            )
            .unwrap();
            let mut tx = store.connection.begin().await.unwrap();
            sqlx::query("INSERT INTO event_sources(project_id, source_id, principal_id, source_kind) VALUES(?, 'operator', 'principal', 'operator')")
                .bind(PROJECT).execute(&mut *tx).await.unwrap();
            for evidence in ["one", "two"].iter().take(link_count) {
                sqlx::query("INSERT INTO evidence(project_id, evidence_id, kind, source_id, principal_id, trust_level, content_hash, captured_at) VALUES(?, ?, 'synthetic', 'operator', 'principal', 'observed', ?, '2026-11-18')")
                    .bind(PROJECT).bind(evidence).bind(vec![0u8;32]).execute(&mut *tx).await.unwrap();
                sqlx::query("INSERT INTO report_sources(project_id, report_id, revision, evidence_id) VALUES(?, 'opaque-report', 1, ?)")
                    .bind(PROJECT).bind(evidence).execute(&mut *tx).await.unwrap();
            }
            sqlx::query("INSERT INTO development_reports(project_id, report_id, development_session_id, revision, cutoff_sequence, sections_json, coverage_json, content_hash) VALUES(?, 'opaque-report', ?, 1, 0, ?, ?, ?)")
                .bind(PROJECT).bind(SESSION).bind(serde_json::to_string(&sections).unwrap())
                .bind(serde_json::to_string(&coverage).unwrap()).bind(hex::decode(hash).unwrap())
                .execute(&mut *tx).await.unwrap();
            tx.commit().await.unwrap();
            let result = report(&mut store, PROJECT, SESSION, Some(1)).await;
            if link_count == 1 {
                assert!(result.is_ok());
            } else {
                assert!(matches!(result, Err(ReportError::Integrity)));
            }
            // Discovery still works even when a known-format revision is corrupt.
            assert_eq!(
                session(&mut store, PROJECT, SESSION)
                    .await
                    .unwrap()
                    .revisions
                    .len(),
                1
            );
            assert_eq!(
                sessions(&mut store, PROJECT, None, 1).await.unwrap().len(),
                1
            );
        }
    }

    #[tokio::test]
    async fn archived_and_missing_projects_are_hidden_consistently() {
        let mut store = fixture().await;
        sealed(&mut store, 1, "Stored", false).await;
        sqlx::query("UPDATE projects SET archived_at = '2026-11-18' WHERE project_id = ?")
            .bind(PROJECT)
            .execute(&mut store.connection)
            .await
            .unwrap();
        assert!(matches!(
            sessions(&mut store, PROJECT, None, 1).await,
            Err(ReportError::NotFound)
        ));
        assert!(matches!(
            session(&mut store, PROJECT, SESSION).await,
            Err(ReportError::NotFound)
        ));
        assert!(matches!(
            report(&mut store, PROJECT, SESSION, Some(1)).await,
            Err(ReportError::NotFound)
        ));
        assert!(matches!(
            session(&mut store, OTHER, "30000000-0000-4000-8000-000000000099").await,
            Err(ReportError::NotFound)
        ));
    }

    #[tokio::test]
    async fn detail_agents_and_watermark_are_session_and_project_scoped() {
        let mut store = fixture().await;
        let agent = "20000000-0000-4000-8000-000000000001";
        sqlx::query("INSERT INTO agents(agent_uuid, agent_id, role) VALUES(?, 'B01', 'History')")
            .bind(agent)
            .execute(&mut store.connection)
            .await
            .unwrap();
        for (project, sequence) in [(PROJECT, 7i64), (OTHER, 99i64)] {
            sqlx::query("INSERT INTO project_agents(project_id, agent_uuid) VALUES(?, ?)")
                .bind(project)
                .bind(agent)
                .execute(&mut store.connection)
                .await
                .unwrap();
            sqlx::query("INSERT INTO agent_sessions(project_id, agent_session_id, agent_uuid, development_session_id, principal_id) VALUES(?, ?, ?, ?, 'private-principal')")
                .bind(project).bind(agent).bind(agent).bind(SESSION).execute(&mut store.connection).await.unwrap();
            sqlx::query("INSERT INTO event_sources(project_id, source_id, principal_id, source_kind) VALUES(?, 'operator', 'private-principal', 'operator')")
                .bind(project).execute(&mut store.connection).await.unwrap();
            sqlx::query("INSERT INTO development_events(sequence_number, event_id, project_id, source_id, principal_id, event_type, schema_version, idempotency_key, canonical_hash, development_session_id, occurred_at, payload_json) VALUES(?, ?, ?, 'operator', 'private-principal', 'project.updated', 1, 'key', ?, ?, '2026-11-18', '{}')")
                .bind(sequence).bind(project).bind(project).bind(vec![0u8;32]).bind(SESSION)
                .execute(&mut store.connection).await.unwrap();
        }
        let detail = session(&mut store, PROJECT, SESSION).await.unwrap();
        assert_eq!(detail.event_watermark, "7");
        assert_eq!(detail.agent_sessions.len(), 1);
        assert_eq!(detail.agent_sessions[0].agent_id, "B01");
        assert_eq!(detail.agent_sessions[0].agent_session_id, agent);
    }

    #[test]
    fn public_shape_rejects_legacy_unknown_fields_and_oversize() {
        assert!(matches!(decode("{}", "{}"), Err(ReportError::Unsupported)));
        let sections = serde_json::to_string(
            &["A", "B", "C", "D", "E", "F", "G"]
                .map(|code| serde_json::json!({"code":code,"title":"Safe","entries":[]})),
        )
        .unwrap();
        assert!(decode(&sections, r#"{"sources":[],"gaps":[]}"#).is_ok());
        assert!(matches!(
            decode(
                &sections,
                r#"{"sources":[],"gaps":[],"controlled_locator":"secret"}"#
            ),
            Err(ReportError::Unsupported)
        ));
        assert!(matches!(
            decode(&" ".repeat(JSON_LIMIT + 1), "{}"),
            Err(ReportError::Limit)
        ));
    }
}
