//! Immutable, versioned collector state. BEGIN IMMEDIATE serializes lease claims;
//! every completion rechecks authority and fences expired/replaced claims.
use super::{Binding, CiState, GitHubView, PrFact, Sample, SyncIssue, Target};
use crate::store::RoundStore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{Connection, SqliteConnection};

const COMPONENT: &str = "github_collector_round_v1";
const LEASE_SECONDS: i64 = 120;
const VIEW_LIMIT: i64 = 256;

#[derive(Debug, thiserror::Error)]
pub(super) enum StoreError {
    #[error("GitHub collector scope is not authorized")]
    Forbidden,
    #[error("GitHub collector binding or claim conflicts")]
    Conflict,
    #[error("GitHub collector input is invalid")]
    Invalid,
    #[error("GitHub collector database operation failed")]
    Database,
}
impl From<sqlx::Error> for StoreError {
    fn from(_: sqlx::Error) -> Self {
        Self::Database
    }
}

pub(super) enum Begin {
    Due(Claim),
    Wait(Box<GitHubView>),
}
#[derive(Clone, Debug)]
pub(super) struct Claim {
    pub target: Target,
    nonce: String,
    version: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct State {
    component: String,
    version: u64,
    source_id: String,
    principal_id: String,
    registered_repository_id: String,
    target: Target,
    view: GitHubView,
    nonce: Option<String>,
    lease_until: i64,
    failures: u32,
    action: String,
    #[serde(default)]
    observed_pr: Option<PrFact>,
    #[serde(default)]
    candidate_pr: Option<PrFact>,
}

async fn now(db: &mut SqliteConnection) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT unixepoch('now')")
        .fetch_one(db)
        .await
}

async fn operator(db: &mut SqliteConnection, b: &Binding) -> Result<String, StoreError> {
    let repository: Option<String> = sqlx::query_scalar(
        "SELECT p.repository_id FROM projects p
         JOIN event_sources s ON s.project_id=p.project_id
         JOIN development_tasks t ON t.project_id=p.project_id
         JOIN development_session_tasks st ON st.project_id=t.project_id AND st.task_uuid=t.task_uuid
         JOIN development_sessions ds ON ds.project_id=st.project_id AND ds.session_id=st.development_session_id
         WHERE p.project_id=? AND p.archived_at IS NULL AND s.source_id=? AND s.principal_id=?
         AND s.source_kind='operator' AND s.enabled=1 AND t.task_uuid=? AND t.archived_at IS NULL
         AND st.development_session_id=?")
        .bind(&b.project_id).bind(&b.source_id).bind(&b.principal_id)
        .bind(&b.task_uuid).bind(&b.development_session_id).fetch_optional(db).await?;
    repository.ok_or(StoreError::Forbidden)
}

async fn latest(db: &mut SqliteConnection, b: &Binding) -> Result<Option<State>, StoreError> {
    let payload: Option<String> = sqlx::query_scalar(
        "SELECT payload_json FROM development_events
         WHERE project_id=? AND task_uuid=? AND development_session_id=?
         AND event_type='project.updated' AND json_extract(payload_json,'$.component')=?
         AND json_extract(payload_json,'$.view.pull_number')=?
         ORDER BY sequence_number DESC LIMIT 1",
    )
    .bind(&b.project_id)
    .bind(&b.task_uuid)
    .bind(&b.development_session_id)
    .bind(COMPONENT)
    .bind(b.pull_number as i64)
    .fetch_optional(db)
    .await?;
    payload
        .map(|s| serde_json::from_str(&s).map_err(|_| StoreError::Invalid))
        .transpose()
}

fn random_uuid() -> Result<String, StoreError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| StoreError::Database)?;
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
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

async fn append(db: &mut SqliteConnection, b: &Binding, state: &State) -> Result<(), StoreError> {
    let id = random_uuid()?;
    let payload = serde_json::to_string(state).map_err(|_| StoreError::Invalid)?;
    let hash = Sha256::digest(payload.as_bytes()).to_vec();
    sqlx::query("INSERT INTO development_events(event_id,project_id,source_id,principal_id,event_type,schema_version,idempotency_key,canonical_hash,task_uuid,development_session_id,occurred_at,payload_json) VALUES(?,?,?,?,'project.updated',1,?,?,?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now'),?)")
        .bind(&id).bind(&b.project_id).bind(&b.source_id).bind(&b.principal_id)
        .bind(format!("github:{id}")).bind(hash).bind(&b.task_uuid).bind(&b.development_session_id)
        .bind(payload).execute(db).await?;
    Ok(())
}

fn sealed(state: &State, b: &Binding, repository: &str) -> Result<(), StoreError> {
    if state.source_id != b.source_id
        || state.principal_id != b.principal_id
        || state.registered_repository_id != repository
    {
        return Err(StoreError::Conflict);
    }
    Ok(())
}

pub(super) async fn register(
    store: &mut RoundStore,
    b: &Binding,
    t: &Target,
) -> Result<(), StoreError> {
    b.validate().map_err(|_| StoreError::Invalid)?;
    t.validate().map_err(|_| StoreError::Invalid)?;
    let mut tx = store.connection.begin_with("BEGIN IMMEDIATE").await?;
    let repository = operator(&mut tx, b).await?;
    if (repository.bytes().all(|c| c.is_ascii_digit()) && repository != t.repository_id.to_string())
        || (repository.contains('/') && !repository.eq_ignore_ascii_case(&t.repository))
    {
        return Err(StoreError::Forbidden);
    }
    let other_operator: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM development_events WHERE project_id=?
         AND event_type='project.updated' AND json_extract(payload_json,'$.component')=?
         AND json_extract(payload_json,'$.action')='registered'
         AND json_extract(payload_json,'$.view.pull_number')=?
         AND (source_id<>? OR principal_id<>?))",
    )
    .bind(&b.project_id)
    .bind(COMPONENT)
    .bind(b.pull_number as i64)
    .bind(&b.source_id)
    .bind(&b.principal_id)
    .fetch_one(&mut *tx)
    .await?;
    if other_operator {
        return Err(StoreError::Conflict);
    }
    if let Some(state) = latest(&mut tx, b).await? {
        sealed(&state, b, &repository)?;
        if state.target != *t {
            return Err(StoreError::Conflict);
        }
    } else {
        let (count, mapped): (i64, Option<String>) = sqlx::query_as(
            "SELECT count(*), min(payload_json) FROM development_events WHERE project_id=?
             AND event_type='project.updated' AND json_extract(payload_json,'$.component')=?
             AND json_extract(payload_json,'$.action')='registered'",
        )
        .bind(&b.project_id)
        .bind(COMPONENT)
        .fetch_one(&mut *tx)
        .await?;
        if count >= VIEW_LIMIT {
            return Err(StoreError::Invalid);
        }
        if let Some(mapped) = mapped {
            let previous: State = serde_json::from_str(&mapped).map_err(|_| StoreError::Invalid)?;
            if previous.target.repository_id != t.repository_id
                || previous.target.repository != t.repository
            {
                return Err(StoreError::Conflict);
            }
        }
        // Opaque local IDs gain this explicit mapping only through trusted registration.
        let at = now(&mut tx).await?;
        let state = State {
            component: COMPONENT.into(),
            version: 1,
            source_id: b.source_id.clone(),
            principal_id: b.principal_id.clone(),
            registered_repository_id: repository,
            target: t.clone(),
            view: GitHubView {
                task_uuid: b.task_uuid.clone(),
                development_session_id: b.development_session_id.clone(),
                repository: t.repository.clone(),
                pull_number: b.pull_number,
                pr: None,
                ci: CiState::Unknown,
                checks: vec![],
                sync_status: "never".into(),
                last_attempt_at: None,
                last_success_at: None,
                last_success_head: None,
                fresh_until: None,
                issue: None,
                next_sync_at: at,
            },
            nonce: None,
            lease_until: 0,
            failures: 0,
            action: "registered".into(),
            observed_pr: None,
            candidate_pr: None,
        };
        append(&mut tx, b, &state).await?;
    }
    tx.commit().await?;
    Ok(())
}

fn display(mut view: GitHubView, at: i64) -> GitHubView {
    if view.sync_status == "fresh" && view.fresh_until.is_none_or(|until| until <= at) {
        view.sync_status = "stale".into();
        view.ci = CiState::Unknown;
        view.checks.clear();
    }
    if view.sync_status == "syncing" && view.next_sync_at <= at {
        view.sync_status = "stale".into();
    }
    view
}

pub(super) async fn begin(store: &mut RoundStore, b: &Binding) -> Result<Begin, StoreError> {
    let mut tx = store.connection.begin_with("BEGIN IMMEDIATE").await?;
    let repository = operator(&mut tx, b).await?;
    let mut state = latest(&mut tx, b).await?.ok_or(StoreError::Forbidden)?;
    sealed(&state, b, &repository)?;
    let at = now(&mut tx).await?;
    if state.lease_until > at || state.view.next_sync_at > at {
        let view = display(state.view, at);
        tx.commit().await?;
        return Ok(Begin::Wait(Box::new(view)));
    }
    let claim = start(&mut state, at)?;
    append(&mut tx, b, &state).await?;
    tx.commit().await?;
    Ok(Begin::Due(claim))
}

fn start(state: &mut State, at: i64) -> Result<Claim, StoreError> {
    let nonce = random_uuid()?;
    state.version += 1;
    state.nonce = Some(nonce.clone());
    state.lease_until = at + LEASE_SECONDS;
    state.view.last_attempt_at = Some(at);
    state.view.next_sync_at = state.lease_until;
    state.view.sync_status = "syncing".into();
    state.view.fresh_until = None;
    state.view.ci = CiState::Unknown;
    state.view.checks.clear();
    state.action = "started".into();
    Ok(Claim {
        target: state.target.clone(),
        nonce,
        version: state.version,
    })
}

fn current(state: &State, claim: &Claim, at: i64) -> bool {
    state.version == claim.version
        && state.nonce.as_deref() == Some(claim.nonce.as_str())
        && state.lease_until > at
        && state.target == claim.target
}

pub(super) async fn finish(
    store: &mut RoundStore,
    b: &Binding,
    claim: &Claim,
    sample: &Sample,
) -> Result<GitHubView, StoreError> {
    let mut tx = store.connection.begin_with("BEGIN IMMEDIATE").await?;
    let repository = operator(&mut tx, b).await?;
    let mut state = latest(&mut tx, b).await?.ok_or(StoreError::Forbidden)?;
    sealed(&state, b, &repository)?;
    let at = now(&mut tx).await?;
    if !current(&state, claim, at) {
        // Retain an immutable audit note without advancing or replacing current state.
        state.action = "late_result_ignored".into();
        append(&mut tx, b, &state).await?;
        let view = display(state.view, at);
        tx.commit().await?;
        return Ok(view);
    }
    apply_sample(&mut state, sample, at);
    let view = state.view.clone();
    append(&mut tx, b, &state).await?;
    tx.commit().await?;
    Ok(view)
}

// GitHub's normalized UTC representation has second precision and lexical
// chronological ordering. Bound and validate before retaining remote metadata.
fn safe_pr(pr: &PrFact, target: &Target) -> bool {
    let shape = pr.head_sha.len() == 40
        && pr.head_sha.bytes().all(|c| c.is_ascii_hexdigit())
        && pr.base_branch == target.base_branch
        && pr.base_branch.len() <= 200
        && matches!(pr.state.as_str(), "draft" | "open" | "closed" | "merged")
        && pr.updated_at.len() == 20
        && pr.updated_at.bytes().enumerate().all(|(i, c)| match i {
            4 | 7 => c == b'-',
            10 => c == b'T',
            13 | 16 => c == b':',
            19 => c == b'Z',
            _ => c.is_ascii_digit(),
        });
    if !shape {
        return false;
    }
    let part = |from: usize, to: usize| pr.updated_at[from..to].parse::<u32>().unwrap_or_default();
    let year = part(0, 4);
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match part(5, 7) {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => 28 + u32::from(leap),
        _ => 0,
    };
    year > 0
        && (1..=days).contains(&part(8, 10))
        && part(11, 13) <= 23
        && part(14, 16) <= 59
        && part(17, 19) <= 59
}

fn apply_sample(state: &mut State, sample: &Sample, at: i64) {
    let mut issue = sample.issue;
    if sample.checks.len() > 1000
        || sample.pr.as_ref().is_some_and(|p| {
            p.head_sha.len() != 40 || !p.head_sha.bytes().all(|c| c.is_ascii_hexdigit())
        })
    {
        issue = Some(SyncIssue::Protocol);
    }
    if sample
        .pr
        .as_ref()
        .is_some_and(|p| p.base_branch != state.target.base_branch)
    {
        issue = Some(SyncIssue::Protocol);
    }
    if sample.pr.is_none() && issue.is_none() {
        issue = Some(SyncIssue::Incomplete);
    }
    let mut publish_pr = false;
    if let Some(pr) = &sample.pr {
        if !safe_pr(pr, &state.target) {
            issue = Some(SyncIssue::Protocol);
        } else {
            let previous = state.observed_pr.as_ref().or(state.view.pr.as_ref());
            let older = previous.is_some_and(|old| pr.updated_at < old.updated_at);
            let conflict = previous
                .is_some_and(|old| pr.updated_at == old.updated_at && pr.head_sha != old.head_sha);
            let reconfirmed = state.candidate_pr.as_ref().is_some_and(|candidate| {
                candidate.head_sha == pr.head_sha && candidate.updated_at == pr.updated_at
            });
            if older || (conflict && !(reconfirmed && sample.issue.is_none())) {
                // Save both sides in this immutable state event, without
                // replacing newer observed metadata or success provenance.
                state.candidate_pr = Some(pr.clone());
                issue = Some(SyncIssue::HeadChanged);
            } else {
                publish_pr = true;
                state.observed_pr = Some(pr.clone());
                if issue.is_none() {
                    state.candidate_pr = None;
                }
            }
        }
    }
    state.version += 1;
    state.nonce = None;
    state.lease_until = 0;
    state.action = "finished".into();
    if let Some(pr) = &sample.pr
        && publish_pr
    {
        state.view.pr = Some(pr.clone());
    } else if sample.issue == Some(SyncIssue::HeadChanged) {
        // A coherence failure makes the prior visible head unreliable. Keep
        // last_success_head solely as historical metadata.
        state.view.pr = None;
    }
    if issue.is_none() {
        state.failures = 0;
        state.view.ci = sample.ci;
        state.view.checks = sample.checks.clone();
        state.view.last_success_at = Some(at);
        state.view.last_success_head = sample.pr.as_ref().map(|p| p.head_sha.clone());
        state.view.sync_status = "fresh".into();
        state.view.fresh_until = Some(at + i64::from(state.target.interval_seconds));
        state.view.next_sync_at = (at + i64::from(state.target.interval_seconds))
            .max(sample.retry_not_before.unwrap_or(0));
    } else {
        state.failures = state.failures.saturating_add(1);
        let delay = (i64::from(state.target.interval_seconds) * (1i64 << state.failures.min(10)))
            .min(86400);
        state.view.ci = CiState::Unknown;
        state.view.checks.clear();
        state.view.sync_status = "stale".into();
        state.view.fresh_until = None;
        state.view.next_sync_at = (at + delay).max(sample.retry_not_before.unwrap_or(0));
    }
    state.view.issue = issue;
}

/// Return the latest observation for each registered target (up to 256 per project).
/// SQLite ranks the project's immutable history within the caller's read transaction.
pub(crate) async fn project_views(
    db: &mut SqliteConnection,
    project: &str,
) -> Result<Vec<GitHubView>, sqlx::Error> {
    let rows: Vec<(String,i64,bool)>=sqlx::query_as(
        "WITH ranked AS (SELECT e.payload_json, e.task_uuid,e.development_session_id,s.enabled,
         row_number() OVER (PARTITION BY e.task_uuid,e.development_session_id,json_extract(e.payload_json,'$.view.pull_number') ORDER BY e.sequence_number DESC) AS rank
         FROM development_events e JOIN projects p ON p.project_id=e.project_id
         JOIN event_sources s ON s.project_id=e.project_id AND s.source_id=e.source_id AND s.principal_id=e.principal_id
         JOIN development_tasks t ON t.project_id=e.project_id AND t.task_uuid=e.task_uuid
         WHERE e.project_id=? AND p.archived_at IS NULL AND t.archived_at IS NULL AND s.source_kind='operator'
         AND e.event_type='project.updated' AND json_extract(e.payload_json,'$.component')=?)
         SELECT payload_json,unixepoch('now'),enabled FROM ranked WHERE rank=1
         ORDER BY task_uuid,development_session_id,json_extract(payload_json,'$.view.pull_number') LIMIT ?")
        .bind(project).bind(COMPONENT).bind(VIEW_LIMIT).fetch_all(db).await?;
    rows.into_iter()
        .map(|(payload, at, enabled)| {
            let mut state: State =
                serde_json::from_str(&payload).map_err(|e| sqlx::Error::Decode(Box::new(e)))?;
            state.view = display(state.view, at);
            if !enabled {
                state.view.sync_status = "stale".into();
                state.view.fresh_until = None;
                state.view.ci = CiState::Unknown;
                state.view.checks.clear();
                state.view.issue = Some(SyncIssue::Forbidden);
            }
            Ok(state.view)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    async fn fixture() -> (RoundStore, Binding, Target) {
        let mut connection = SqliteConnection::connect("sqlite::memory:").await.unwrap();
        sqlx::raw_sql(include_str!("../../../migrations/0001_round.sql"))
            .execute(&mut connection)
            .await
            .unwrap();
        sqlx::raw_sql("PRAGMA foreign_keys=ON;
            INSERT INTO storage_identity VALUES(1,'test','development','instance','generation');
            INSERT INTO projects(project_id,repository_id,name) VALUES('p','opaque','fixture');
            INSERT INTO development_tasks(project_id,task_uuid,task_id,title,initial_status) VALUES('p','t','T','fixture','ready');
            INSERT INTO development_sessions(project_id,session_id,session_number,initiator) VALUES('p','d',1,'operator');
            INSERT INTO development_session_tasks VALUES('p','d','t');
            INSERT INTO event_sources(project_id,source_id,principal_id,source_kind) VALUES('p','s','u','operator');")
            .execute(&mut connection).await.unwrap();
        (
            RoundStore { connection },
            Binding {
                project_id: "p".into(),
                source_id: "s".into(),
                principal_id: "u".into(),
                task_uuid: "t".into(),
                development_session_id: "d".into(),
                pull_number: 27,
            },
            Target {
                repository: "owner/repo".into(),
                repository_id: 123,
                base_branch: "main".into(),
                interval_seconds: 60,
            },
        )
    }
    fn good(head: &str) -> Sample {
        Sample {
            pr: Some(super::super::PrFact {
                head_sha: head.repeat(40),
                base_branch: "main".into(),
                state: "open".into(),
                updated_at: if head == "a" {
                    "2026-11-18T00:00:01Z"
                } else {
                    "2026-11-18T00:00:02Z"
                }
                .into(),
            }),
            ci: CiState::Success,
            checks: vec![],
            issue: None,
            retry_not_before: None,
        }
    }
    #[tokio::test]
    async fn registration_is_explicit_immutable_and_operator_sealed() {
        let (mut store, mut b, t) = fixture().await;
        assert!(matches!(
            begin(&mut store, &b).await,
            Err(StoreError::Forbidden)
        ));
        register(&mut store, &b, &t).await.unwrap();
        register(&mut store, &b, &t).await.unwrap();
        let mut changed = t.clone();
        changed.interval_seconds = 61;
        assert!(matches!(
            register(&mut store, &b, &changed).await,
            Err(StoreError::Conflict)
        ));
        sqlx::query("INSERT INTO event_sources(project_id,source_id,principal_id,source_kind) VALUES('p','s2','u2','operator')").execute(&mut store.connection).await.unwrap();
        b.source_id = "s2".into();
        b.principal_id = "u2".into();
        assert!(matches!(
            register(&mut store, &b, &t).await,
            Err(StoreError::Conflict)
        ));
    }
    #[tokio::test]
    async fn lease_prevents_duplicate_collection_and_revocation_fences_completion() {
        let (mut store, b, t) = fixture().await;
        register(&mut store, &b, &t).await.unwrap();
        let Begin::Due(claim) = begin(&mut store, &b).await.unwrap() else {
            panic!("first sync must be due")
        };
        let Begin::Wait(view) = begin(&mut store, &b).await.unwrap() else {
            panic!("lease must serialize watchers")
        };
        assert_eq!(view.ci, CiState::Unknown);
        sqlx::query("UPDATE event_sources SET enabled=0")
            .execute(&mut store.connection)
            .await
            .unwrap();
        assert!(matches!(
            finish(&mut store, &b, &claim, &good("a")).await,
            Err(StoreError::Forbidden)
        ));
        let views = project_views(&mut store.connection, "p").await.unwrap();
        assert_eq!(views[0].ci, CiState::Unknown);
        assert_eq!(views[0].issue, Some(SyncIssue::Forbidden));
    }
    #[tokio::test]
    async fn trusted_clock_fencing_backoff_and_new_head_never_reuse_green() {
        let (mut store, b, t) = fixture().await;
        register(&mut store, &b, &t).await.unwrap();
        let mut state = latest(&mut store.connection, &b).await.unwrap().unwrap();
        let first = start(&mut state, 100).unwrap();
        assert!(current(&state, &first, 219));
        assert!(!current(&state, &first, 220));
        let second = start(&mut state, 220).unwrap();
        assert!(!current(&state, &first, 221));
        assert!(current(&state, &second, 221));
        apply_sample(&mut state, &good("a"), 221);
        assert_eq!(state.view.ci, CiState::Success);
        assert_eq!(display(state.view.clone(), 281).ci, CiState::Unknown);
        start(&mut state, 281).unwrap();
        let mut offline = good("b");
        offline.issue = Some(SyncIssue::Offline);
        offline.retry_not_before = Some(500);
        apply_sample(&mut state, &offline, 282);
        assert_eq!(state.view.ci, CiState::Unknown);
        assert_eq!(state.view.pr.as_ref().unwrap().head_sha, "b".repeat(40));
        assert_eq!(state.view.last_success_head, Some("a".repeat(40)));
        assert_eq!(state.view.last_success_at, Some(221));
        assert_eq!(state.view.next_sync_at, 500);
        offline.retry_not_before = None;
        apply_sample(&mut state, &offline, 501);
        assert_eq!(state.view.next_sync_at, 741);
        apply_sample(&mut state, &good("b"), 742);
        assert_eq!(state.failures, 0);
        assert_eq!(state.view.last_success_head, Some("b".repeat(40)));
    }
    #[tokio::test]
    async fn late_result_is_audited_and_history_cannot_be_mutated() {
        let (mut store, b, t) = fixture().await;
        register(&mut store, &b, &t).await.unwrap();
        let Begin::Due(claim) = begin(&mut store, &b).await.unwrap() else {
            panic!()
        };
        let first = finish(&mut store, &b, &claim, &good("b")).await.unwrap();
        let second = finish(&mut store, &b, &claim, &good("a")).await.unwrap();
        assert_eq!(first, second);
        let action:String=sqlx::query_scalar("SELECT json_extract(payload_json,'$.action') FROM development_events ORDER BY sequence_number DESC LIMIT 1").fetch_one(&mut store.connection).await.unwrap();
        assert_eq!(action, "late_result_ignored");
        assert!(
            sqlx::query("DELETE FROM development_events")
                .execute(&mut store.connection)
                .await
                .is_err()
        );
        let views = project_views(&mut store.connection, "p").await.unwrap();
        assert_eq!(views, vec![first]);
    }
    #[tokio::test]
    async fn numeric_and_slug_project_registration_must_match() {
        for repository in ["124", "other/repo"] {
            let (mut store, b, t) = fixture().await;
            sqlx::query("UPDATE projects SET repository_id=?")
                .bind(repository)
                .execute(&mut store.connection)
                .await
                .unwrap();
            assert!(matches!(
                register(&mut store, &b, &t).await,
                Err(StoreError::Forbidden)
            ));
        }
    }
    #[tokio::test]
    async fn registration_limit_is_enforced_before_overview_can_truncate() {
        let (mut store, mut b, t) = fixture().await;
        for number in 1..=256 {
            b.pull_number = number;
            register(&mut store, &b, &t).await.unwrap();
        }
        assert_eq!(
            project_views(&mut store.connection, "p")
                .await
                .unwrap()
                .len(),
            256
        );
        b.pull_number = 257;
        assert!(matches!(
            register(&mut store, &b, &t).await,
            Err(StoreError::Invalid)
        ));
        let mut other = t.clone();
        other.repository = "other/repo".into();
        assert!(register(&mut store, &b, &other).await.is_err());
    }
    #[tokio::test]
    async fn published_syncing_status_and_head_change_clear_invalid_current_head() {
        let (mut store, b, t) = fixture().await;
        register(&mut store, &b, &t).await.unwrap();
        let mut state = latest(&mut store.connection, &b).await.unwrap().unwrap();
        apply_sample(&mut state, &good("a"), 100);
        start(&mut state, 160).unwrap();
        assert_eq!(state.view.sync_status, "syncing");
        let changed = Sample {
            pr: None,
            ci: CiState::Unknown,
            checks: vec![],
            issue: Some(SyncIssue::HeadChanged),
            retry_not_before: None,
        };
        apply_sample(&mut state, &changed, 161);
        assert_eq!(state.view.pr, None);
        assert_eq!(state.view.ci, CiState::Unknown);
        assert_eq!(state.view.last_success_head, Some("a".repeat(40)));
        assert_eq!(state.view.last_success_at, Some(100));
    }
    #[tokio::test]
    async fn successful_observation_honors_remaining_rate_deadline() {
        let (mut store, b, t) = fixture().await;
        register(&mut store, &b, &t).await.unwrap();
        let mut state = latest(&mut store.connection, &b).await.unwrap().unwrap();
        let mut sample = good("a");
        sample.retry_not_before = Some(100000);
        apply_sample(&mut state, &sample, 100);
        assert_eq!(state.view.sync_status, "fresh");
        assert_eq!(state.view.ci, CiState::Success);
        assert_eq!(state.view.next_sync_at, 100000);
        assert_eq!(state.view.fresh_until, Some(160));
        assert_eq!(display(state.view.clone(), 159).ci, CiState::Success);
        let expired = display(state.view.clone(), 160);
        assert_eq!(expired.sync_status, "stale");
        assert_eq!(expired.ci, CiState::Unknown);
        assert!(expired.checks.is_empty());
        assert_eq!(expired.next_sync_at, 100000);
        let mut old = state.view.clone();
        old.fresh_until = None;
        assert_eq!(display(old, 101).ci, CiState::Unknown);
        sample.retry_not_before = Some(101);
        apply_sample(&mut state, &sample, 100);
        assert_eq!(state.view.next_sync_at, 160);
        let mut too_fast = t.clone();
        too_fast.interval_seconds = 59;
        assert!(matches!(
            register(&mut store, &b, &too_fast).await,
            Err(StoreError::Invalid)
        ));
    }
    #[tokio::test]
    async fn persisted_rate_gate_does_not_extend_freshness_or_issue_a_new_claim() {
        let (mut store, b, t) = fixture().await;
        register(&mut store, &b, &t).await.unwrap();
        let at = now(&mut store.connection).await.unwrap();
        let mut state = latest(&mut store.connection, &b).await.unwrap().unwrap();
        let mut sample = good("a");
        sample.retry_not_before = Some(at + 3600);
        apply_sample(&mut state, &sample, at - 120);
        append(&mut store.connection, &b, &state).await.unwrap();
        let Begin::Wait(view) = begin(&mut store, &b).await.unwrap() else {
            panic!("rate deadline must suppress remote claim")
        };
        assert_eq!(view.sync_status, "stale");
        assert_eq!(view.ci, CiState::Unknown);
        assert_eq!(view.next_sync_at, at + 3600);
        let views = project_views(&mut store.connection, "p").await.unwrap();
        assert_eq!(views[0].ci, CiState::Unknown);
    }
    #[tokio::test]
    async fn older_upstream_result_cannot_replace_newer_head_or_success_provenance() {
        let (mut store, b, t) = fixture().await;
        register(&mut store, &b, &t).await.unwrap();
        let mut state = latest(&mut store.connection, &b).await.unwrap().unwrap();
        apply_sample(&mut state, &good("b"), 100);
        apply_sample(&mut state, &good("a"), 200);
        assert_eq!(state.view.pr.as_ref().unwrap().head_sha, "b".repeat(40));
        assert_eq!(state.view.last_success_head, Some("b".repeat(40)));
        assert_eq!(state.view.last_success_at, Some(100));
        assert_eq!(state.view.ci, CiState::Unknown);
        assert_eq!(state.view.issue, Some(SyncIssue::HeadChanged));
        assert_eq!(
            state.candidate_pr.as_ref().unwrap().head_sha,
            "a".repeat(40)
        );
        // Even repeated old responses cannot bypass the upstream time fence.
        apply_sample(&mut state, &good("a"), 300);
        assert_eq!(state.view.ci, CiState::Unknown);
        assert_eq!(state.view.last_success_at, Some(100));
    }
    #[tokio::test]
    async fn equal_time_conflicting_heads_require_coherent_reconfirmation() {
        let (mut store, b, t) = fixture().await;
        register(&mut store, &b, &t).await.unwrap();
        let mut state = latest(&mut store.connection, &b).await.unwrap().unwrap();
        apply_sample(&mut state, &good("b"), 100);
        let mut candidate = good("a");
        candidate.pr.as_mut().unwrap().updated_at = "2026-11-18T00:00:02Z".into();
        apply_sample(&mut state, &candidate, 200);
        append(&mut store.connection, &b, &state).await.unwrap();
        assert_eq!(state.view.pr.as_ref().unwrap().head_sha, "b".repeat(40));
        assert_eq!(state.view.ci, CiState::Unknown);
        assert_eq!(state.view.last_success_at, Some(100));
        let mut restored = latest(&mut store.connection, &b).await.unwrap().unwrap();
        apply_sample(&mut restored, &candidate, 300);
        assert_eq!(restored.view.pr.as_ref().unwrap().head_sha, "a".repeat(40));
        assert_eq!(restored.view.ci, CiState::Success);
        assert_eq!(restored.view.last_success_at, Some(300));
        assert_eq!(restored.candidate_pr, None);
        let prior = latest(&mut store.connection, &b).await.unwrap().unwrap();
        assert_eq!(prior.candidate_pr.unwrap().head_sha, "a".repeat(40));
        assert_eq!(prior.view.pr.unwrap().head_sha, "b".repeat(40));
    }
}
