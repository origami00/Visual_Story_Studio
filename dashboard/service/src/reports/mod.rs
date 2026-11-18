//! Project-bound development sessions and immutable, versioned round reports.
mod bridge;
mod context_facts;
mod history;
mod local_facts;
mod write;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;
use thiserror::Error;

pub use bridge::import as import_bridge;
pub use history::{report, session, sessions};
pub use write::{create, finalize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub project_id: String,
    pub source_id: String,
    pub principal_id: String,
    pub task_uuids: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Create {
    pub session_id: String,
    pub task_uuids: Vec<String>,
    pub goal: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Finalize {
    pub expected_session_version: u32,
    pub summary: String,
    pub evidence_ids: Vec<String>,
    pub revise: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct WriteResult {
    pub session_id: String,
    pub session_number: String,
    pub session_version: u32,
    pub report_id: Option<String>,
    pub revision: Option<u32>,
    pub content_hash: Option<String>,
    pub replayed: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BridgeResult {
    pub session_id: String,
    pub evidence_id: String,
    pub package_hash: String,
    pub replayed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ReportError {
    #[error("invalid report request")]
    Invalid,
    #[error("round operation outside the current grant")]
    Forbidden,
    #[error("round resource not found")]
    NotFound,
    #[error("round version or request key conflict")]
    Conflict,
    #[error("report limits exceeded")]
    Limit,
    #[error("report database operation failed")]
    Database,
    #[error("unsupported report format")]
    Unsupported,
    #[error("round report integrity check failed")]
    Integrity,
}
impl From<sqlx::Error> for ReportError {
    fn from(_: sqlx::Error) -> Self {
        Self::Database
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    Fact,
    Declaration,
    Gap,
    Suggestion,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub kind: EntryKind,
    pub text: String,
    pub source_ids: Vec<String>,
    pub cutoff_sequence: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Section {
    pub code: String,
    pub title: String,
    pub entries: Vec<Entry>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub id: String,
    pub kind: String,
    pub label: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CoverageIndex {
    pub sources: Vec<Source>,
    pub gaps: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Sealed {
    pub report_id: String,
    pub session_id: String,
    pub revision: u32,
    pub cutoff_sequence: String,
    pub content_hash: String,
    pub sections: Vec<Section>,
    pub sources: Vec<Source>,
    pub gaps: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionRow {
    pub session_id: String,
    pub session_number: String,
    pub session_status: String,
    pub started_at: String,
    pub latest_revision: u32,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RevisionRef {
    pub report_id: String,
    pub revision: u32,
    pub cutoff_sequence: String,
    pub content_hash: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentSessionRef {
    pub agent_session_id: String,
    pub agent_id: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionDetail {
    pub session: SessionRow,
    pub task_uuids: Vec<String>,
    pub revisions: Vec<RevisionRef>,
    pub agent_sessions: Vec<AgentSessionRef>,
    pub event_watermark: String,
}

#[derive(Debug, Default)]
pub(crate) struct Fragment {
    pub entries: Vec<(String, Entry)>,
    pub sources: Vec<Source>,
    pub evidence_ids: Vec<String>,
}
impl Fragment {
    pub fn line(
        &mut self,
        section: &str,
        kind: EntryKind,
        text: impl Into<String>,
        source_ids: Vec<String>,
        cutoff: i64,
    ) {
        self.entries.push((
            section.to_owned(),
            Entry {
                kind,
                text: text.into(),
                source_ids,
                cutoff_sequence: cutoff.to_string(),
            },
        ));
    }
}

fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.trim() == id && !id.chars().any(char::is_control)
}
impl Binding {
    pub(crate) fn valid(&self) -> bool {
        safe_id(&self.project_id)
            && safe_id(&self.source_id)
            && safe_id(&self.principal_id)
            && !self.task_uuids.is_empty()
            && self.task_uuids.len() <= 128
            && self.task_uuids.iter().all(|id| crate::store::is_uuid(id))
            && self
                .task_uuids
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                == self.task_uuids.len()
    }
}

/// Public labels can contain normal prose and repo-relative names. Operator
/// declarations must be suitable for the whole project to read.
pub(crate) fn public_text(text: &str, max_bytes: usize) -> bool {
    if text.len() > max_bytes
        || text
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return false;
    }
    let folded = text.to_ascii_lowercase();
    if folded.contains('\\')
        || [
            "file://",
            "ssh://",
            "-----begin ",
            "authorization:",
            "bearer ",
            "github_pat_",
            "ghp_",
            "ghs_",
            "sk-proj-",
            "sk-ant-",
            "xoxb-",
            "password=",
            "token=",
            "api_key=",
            "secret=",
        ]
        .iter()
        .any(|v| folded.contains(v))
    {
        return false;
    }
    if folded
        .as_bytes()
        .windows(3)
        .any(|w| w[0].is_ascii_alphabetic() && w[1] == b':' && w[2] == b'/')
    {
        return false;
    }
    !text.split_whitespace().any(|word| {
        word.trim_start_matches(['\'', '"', '(', '['])
            .starts_with('/')
    })
}

pub(crate) async fn operator(db: &mut SqliteConnection, b: &Binding) -> Result<(), ReportError> {
    if !b.valid() {
        return Err(ReportError::Invalid);
    }
    let authorized: bool = sqlx::query_scalar(
        "SELECT EXISTS(
        SELECT 1 FROM projects p JOIN event_sources s ON s.project_id=p.project_id
        WHERE p.project_id=? AND p.archived_at IS NULL AND s.source_id=? AND s.principal_id=?
        AND s.source_kind='operator' AND s.enabled=1)",
    )
    .bind(&b.project_id)
    .bind(&b.source_id)
    .bind(&b.principal_id)
    .fetch_one(&mut *db)
    .await?;
    if !authorized {
        return Err(ReportError::Forbidden);
    }
    Ok(())
}

pub(crate) async fn authorized_session(
    db: &mut SqliteConnection,
    b: &Binding,
    session: &str,
) -> Result<(), ReportError> {
    operator(db, b).await?;
    let owns:bool=sqlx::query_scalar("SELECT EXISTS(
        SELECT 1 FROM development_sessions s WHERE s.project_id=? AND s.session_id=? AND s.initiator=?
          AND NOT EXISTS(SELECT 1 FROM development_events e WHERE e.project_id=s.project_id
            AND e.development_session_id=s.session_id AND e.event_type='project.updated'
            AND json_extract(e.payload_json,'$.component')='round_report_v1'
            AND json_extract(e.payload_json,'$.action')='create' AND e.source_id<>?))")
        .bind(&b.project_id).bind(session).bind(&b.principal_id).bind(&b.source_id).fetch_one(&mut *db).await?;
    if !owns {
        return Err(ReportError::Forbidden);
    }
    let tasks:Vec<(String,Option<String>)>=sqlx::query_as("SELECT st.task_uuid,t.archived_at FROM development_session_tasks st JOIN development_tasks t
        ON t.project_id=st.project_id AND t.task_uuid=st.task_uuid WHERE st.project_id=? AND st.development_session_id=? LIMIT 129")
        .bind(&b.project_id).bind(session).fetch_all(db).await?;
    if tasks.is_empty()
        || tasks
            .iter()
            .any(|(t, archived)| archived.is_some() || !b.task_uuids.contains(t))
    {
        return Err(ReportError::Forbidden);
    }
    Ok(())
}

pub(crate) fn uuid() -> Result<String, ReportError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| ReportError::Database)?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let h = hex::encode(bytes);
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    ))
}
pub(crate) fn hash_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub(crate) fn report_hash(
    project: &str,
    session: &str,
    id: &str,
    rev: u32,
    cutoff: &str,
    sections: &[Section],
    coverage: &CoverageIndex,
) -> Result<String, ReportError> {
    let bytes = serde_json::to_vec(&(1u8, project, session, id, rev, cutoff, sections, coverage))
        .map_err(|_| ReportError::Invalid)?;
    Ok(hash_hex(&bytes))
}

pub(crate) async fn append(
    db: &mut SqliteConnection,
    b: &Binding,
    session: &str,
    key: &str,
    body: &serde_json::Value,
) -> Result<(), ReportError> {
    let json = serde_json::to_string(body).map_err(|_| ReportError::Invalid)?;
    if json.len() > 1024 * 1024 {
        return Err(ReportError::Limit);
    }
    let event_id = uuid()?;
    let digest = Sha256::digest(
        serde_json::to_vec(&(
            1u8,
            &b.project_id,
            &b.source_id,
            &b.principal_id,
            session,
            key,
            body,
        ))
        .map_err(|_| ReportError::Invalid)?,
    );
    sqlx::query("INSERT INTO development_events(event_id,project_id,source_id,principal_id,event_type,schema_version,idempotency_key,canonical_hash,development_session_id,occurred_at,payload_json)
        VALUES(?,?,?,?,'project.updated',1,?,?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now'),?)")
        .bind(event_id).bind(&b.project_id).bind(&b.source_id).bind(&b.principal_id).bind(key)
        .bind(digest.as_slice()).bind(session).bind(json).execute(db).await?;
    Ok(())
}
