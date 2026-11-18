//! Registered read-only GitHub observations for the currently selected task and PR.
mod persist;
mod remote;
mod transport;

use serde::{Deserialize, Serialize};
use std::error::Error;
use std::io;

use crate::RoundStore;
pub(crate) use persist::project_views;
pub use remote::{HttpReply, ReadTransport};
pub(crate) use transport::GitHubHttps;

pub type SyncResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub project_id: String,
    pub source_id: String,
    pub principal_id: String,
    pub development_session_id: String,
    pub task_uuid: String,
    pub pull_number: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub repository: String,
    pub repository_id: u64,
    pub base_branch: String,
    pub interval_seconds: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrFact {
    pub head_sha: String,
    pub base_branch: String,
    pub state: String,
    pub updated_at: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CiState {
    Success,
    Failure,
    Pending,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckFact {
    pub name: String,
    pub app_id: Option<u64>,
    pub state: CiState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum SyncIssue {
    #[error("GitHub is unavailable")]
    Offline,
    #[error("GitHub read access denied")]
    Forbidden,
    #[error("GitHub rate limit reached")]
    RateLimited,
    #[error("GitHub object not found")]
    NotFound,
    #[error("GitHub observation incomplete")]
    Incomplete,
    #[error("pull request changed during collection")]
    HeadChanged,
    #[error("unsupported GitHub response")]
    Protocol,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub pr: Option<PrFact>,
    pub ci: CiState,
    pub checks: Vec<CheckFact>,
    pub issue: Option<SyncIssue>,
    pub retry_not_before: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GitHubView {
    pub task_uuid: String,
    pub development_session_id: String,
    pub repository: String,
    pub pull_number: u64,
    pub pr: Option<PrFact>,
    pub ci: CiState,
    pub checks: Vec<CheckFact>,
    pub sync_status: String,
    pub last_attempt_at: Option<i64>,
    pub last_success_at: Option<i64>,
    pub last_success_head: Option<String>,
    pub issue: Option<SyncIssue>,
    #[serde(default)]
    pub fresh_until: Option<i64>,
    pub next_sync_at: i64,
}

const MAX_SAFE_ID: u64 = 9_007_199_254_740_991;

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "invalid GitHub collection binding or target",
    )
}

impl Binding {
    fn validate(&self) -> io::Result<()> {
        let ids = [
            &self.project_id,
            &self.source_id,
            &self.principal_id,
            &self.development_session_id,
            &self.task_uuid,
        ];
        if !(1..=MAX_SAFE_ID).contains(&self.pull_number)
            || ids.iter().any(|s| {
                s.is_empty()
                    || s.len() > 128
                    || s.trim() != s.as_str()
                    || s.chars().any(char::is_control)
            })
        {
            return Err(invalid());
        }
        Ok(())
    }
}

impl Target {
    fn validate(&self) -> io::Result<()> {
        let Some((owner, repo)) = self.repository.split_once('/') else {
            return Err(invalid());
        };
        if !valid_repository(owner, repo)
            || !(1..=MAX_SAFE_ID).contains(&self.repository_id)
            || !(60..=86400).contains(&self.interval_seconds)
            || !valid_branch_name(&self.base_branch)
        {
            return Err(invalid());
        }
        Ok(())
    }
}

fn valid_repository(owner: &str, repo: &str) -> bool {
    (1..=39).contains(&owner.len())
        && !owner.starts_with('-')
        && !owner.ends_with('-')
        && owner
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        && (1..=100).contains(&repo.len())
        && !matches!(repo, "." | "..")
        && repo
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
}

fn valid_branch_name(branch: &str) -> bool {
    (1..=255).contains(&branch.len())
        && branch != "@"
        && !branch.starts_with('-')
        && !branch.ends_with('.')
        && !branch.contains("..")
        && !branch.contains("@{")
        && branch
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock"))
        && branch
            .chars()
            .all(|c| !c.is_control() && !c.is_whitespace() && !"~^:?*[\\%".contains(c))
}

pub async fn register(store: &mut RoundStore, b: &Binding, target: &Target) -> SyncResult<()> {
    b.validate()?;
    target.validate()?;
    persist::register(store, b, target).await?;
    Ok(())
}

/// A due claim is committed before any remote read. On restart another collector
/// can resume after the lease. An older response cannot replace its result.
pub async fn sync_with<T: ReadTransport + Send + 'static>(
    store: &mut RoundStore,
    b: &Binding,
    mut client: T,
) -> SyncResult<GitHubView> {
    b.validate()?;
    let claim = match persist::begin(store, b).await? {
        persist::Begin::Wait(view) => return Ok(*view),
        persist::Begin::Due(claim) => claim,
    };
    let target = claim.target.clone();
    let number = b.pull_number;
    let now = unix_time();
    let sample =
        tokio::task::spawn_blocking(move || remote::observe(&mut client, &target, number, now))
            .await
            .map_err(|_| io::Error::other("GitHub reader stopped"))?;
    Ok(persist::finish(store, b, &claim, &sample).await?)
}

pub(crate) fn unix_time() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|t| t.as_secs().min(i64::MAX as u64) as i64)
        .unwrap_or(0)
}
