//! On-demand collection from an explicitly registered, native operator source.
mod git;
mod paths;
mod persist;
mod receipt;

pub(crate) fn excluded_path(path: &std::path::Path) -> bool {
    paths::excluded(path)
}
pub(crate) fn is_relative_windows_path(value: &str) -> bool {
    git::relative_windows_path(value).is_ok()
}

use crate::{RoundStore, store::is_uuid};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::error::Error;
use std::io;
use std::path::PathBuf;

pub type CollectionResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

/// The trusted caller supplies this scope independently of the files it imports.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalBinding {
    pub project_id: String,
    pub source_id: String,
    pub principal_id: String,
    pub development_session_id: String,
    pub task_uuid: String,
    pub worktree_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalPaths {
    pub worktree: PathBuf,
    pub common_dir: PathBuf,
    pub git_exe: PathBuf,
    pub inbox: PathBuf,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Registration {
    version: u32,
    source_id: String,
    principal_id: String,
    paths: LocalPaths,
    ids: paths::PathIdentities,
}

impl Registration {
    fn from_locator(locator: &str, binding: &LocalBinding) -> CollectionResult<Self> {
        let record: Self = serde_json::from_str(locator)
            .map_err(|_| io::Error::other("worktree lacks a local collector registration"))?;
        if record.version != 1
            || record.source_id != binding.source_id
            || record.principal_id != binding.principal_id
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "local collection source is outside its registration",
            )
            .into());
        }
        Ok(record)
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum LocalAction {
    Register { paths: LocalPaths },
    Scan { snapshot_id: String },
    Import { run_id: String },
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "invalid local collector request",
    )
}

fn clock_error(_: sqlx::Error) -> io::Error {
    io::Error::other("local collector database clock unavailable")
}

fn worker_error(_: tokio::task::JoinError) -> io::Error {
    io::Error::other("local collector worker failed")
}

/// Register one binding, observe its Git metadata, or import one finished command receipt.
/// Callers provision the project, operator and task/session assignments through the registry.
pub async fn execute(
    store: &mut RoundStore,
    b: &LocalBinding,
    action: LocalAction,
) -> CollectionResult<Value> {
    if [
        &b.project_id,
        &b.source_id,
        &b.principal_id,
        &b.development_session_id,
        &b.task_uuid,
        &b.worktree_id,
    ]
    .into_iter()
    .any(|s| s.is_empty() || s.len() > 256 || s.trim() != s || s.chars().any(char::is_control))
    {
        return Err(invalid().into());
    }
    match action {
        LocalAction::Register { paths } => {
            persist::check_operator(store, b).await?;
            let pinned = paths.pin()?;
            let locator = serde_json::to_string(&Registration {
                version: 1,
                source_id: b.source_id.clone(),
                principal_id: b.principal_id.clone(),
                paths: pinned.paths,
                ids: pinned.ids,
            })?;
            persist::register_worktree(store, b, &locator).await?;
            Ok(json!({"worktree_id":b.worktree_id}))
        }
        LocalAction::Scan { snapshot_id } => {
            if !is_uuid(&snapshot_id) {
                return Err(invalid().into());
            }
            let locator = persist::registered_locator(store, b).await?;
            let registered = Registration::from_locator(&locator, b)?;
            if !persist::known_snapshot(store, b, &locator, &snapshot_id).await? {
                let started = store.observation_time().await.map_err(clock_error)?;
                let observation = tokio::task::spawn_blocking(move || -> CollectionResult<_> {
                    let pins = registered.paths.pin()?;
                    if pins.ids != registered.ids {
                        return Err(
                            io::Error::other("registered collector path identity changed").into(),
                        );
                    }
                    let p = &pins.paths;
                    Ok(git::observe(&p.git_exe, &p.common_dir, &p.worktree)?)
                })
                .await
                .map_err(worker_error)??;
                let finished = store.observation_time().await.map_err(clock_error)?;
                match persist::save_observation(
                    store,
                    b,
                    &locator,
                    &snapshot_id,
                    &started,
                    &finished,
                    &observation,
                )
                .await
                {
                    Err(persist::PersistError::Conflict)
                        if persist::known_snapshot(store, b, &locator, &snapshot_id).await? => {}
                    result => result?,
                }
            }
            Ok(json!({"snapshot_id":snapshot_id}))
        }
        LocalAction::Import { run_id } => {
            if !is_uuid(&run_id) {
                return Err(invalid().into());
            }
            let locator = persist::registered_locator(store, b).await?;
            let registered = Registration::from_locator(&locator, b)?;
            let requested_id = run_id.clone();
            let receipt = tokio::task::spawn_blocking(move || -> CollectionResult<_> {
                // A late receipt can still be verified after the original checkout is gone.
                let _inbox = registered.ids.pin_inbox(&registered.paths.inbox)?;
                Ok(receipt::read_receipt(
                    &registered.paths.inbox,
                    &requested_id,
                )?)
            })
            .await
            .map_err(worker_error)??;
            persist::save_receipt(store, b, &locator, &receipt).await?;
            Ok(json!({"run_id":run_id}))
        }
    }
}
