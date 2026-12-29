//! Development-only backup authority. Renderer paths are never input authority.
pub(crate) mod inspection;
mod storage;
use super::{Desktop, choose};
use crate::{folder::FolderGuard, ids};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use storage::{Catalog, Directory};
use tauri::{State, Window};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Report {
    pub id: String,
    pub project_id: String,
    pub created_at: u64,
    pub schema: u32,
    pub files: usize,
    pub bytes: u64,
    pub path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_sha256: Option<String>,
}
impl From<crate::project::backup::BackupReport> for Report {
    fn from(r: crate::project::backup::BackupReport) -> Self {
        Self {
            id: r.id,
            project_id: r.project_id,
            created_at: r.created_at,
            schema: r.schema,
            files: r.files,
            bytes: r.bytes,
            path: r.path,
            manifest_sha256: Some(r.manifest_sha256),
        }
    }
}
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verification {
    Verified,
    Failed,
    Unchecked,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    #[serde(flatten)]
    report: Report,
    verification: Verification,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    enabled: bool,
    interval_minutes: u32,
    folder: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    entries: Vec<Entry>,
    settings: Settings,
    last_error: Option<String>,
}
#[derive(Serialize)]
pub struct Folder {
    token: String,
    path: PathBuf,
}
#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Purpose {
    Backup,
    Restore,
    Verify,
    Inspect,
}

struct Token {
    project: String,
    purpose: Purpose,
    folder: Arc<FolderGuard>,
    created: Instant,
}
struct Running {
    project: String,
    flag: Arc<AtomicBool>,
    automatic: bool,
}
#[derive(Default)]
struct Runtime {
    tokens: BTreeMap<String, Token>,
    jobs: BTreeMap<String, Running>,
    used: BTreeSet<String>,
    paused: BTreeSet<String>,
}
#[derive(Clone, Default)]
pub struct BackupState {
    inner: Arc<Mutex<Runtime>>,
    started: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
}
struct Job {
    state: BackupState,
    id: String,
    flag: Arc<AtomicBool>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.flag.store(true, Ordering::Release);
        if let Ok(mut runtime) = self.state.inner.lock() {
            runtime.jobs.remove(&self.id);
        }
    }
}
impl BackupState {
    fn token(
        &self,
        token: &str,
        project: &str,
        purpose: Purpose,
    ) -> Result<Arc<FolderGuard>, String> {
        let mut runtime = self.inner.lock().map_err(|_| "备份管理器未响应。")?;
        runtime
            .tokens
            .retain(|_, t| t.created.elapsed() < Duration::from_secs(1800));
        let found = runtime
            .tokens
            .get(token)
            .filter(|t| t.project == project && t.purpose == purpose)
            .ok_or("目录授权已失效，请重新选择。")?;
        found.folder.verify()?;
        Ok(Arc::clone(&found.folder))
    }
    fn begin(&self, project: &str, id: String, automatic: bool) -> Result<Job, String> {
        if !ids::valid_id(project) || !ids::valid_id(&id) || self.stopped.load(Ordering::Acquire) {
            return Err("备份任务标识无效。".into());
        }
        let mut runtime = self.inner.lock().map_err(|_| "备份管理器未响应。")?;
        if automatic && runtime.paused.contains(project)
            || runtime.used.contains(&id)
            || runtime.used.len() >= 100_000
            || runtime.jobs.values().any(|job| job.project == project)
        {
            return Err("该备份任务已使用或当前项目仍有任务运行。".into());
        }
        let flag = Arc::new(AtomicBool::new(false));
        runtime.used.insert(id.clone());
        runtime.jobs.insert(
            id.clone(),
            Running {
                project: project.into(),
                flag: Arc::clone(&flag),
                automatic,
            },
        );
        Ok(Job {
            state: self.clone(),
            id,
            flag,
        })
    }
    fn cancel_automatic(&self, project: &str) {
        if let Ok(mut runtime) = self.inner.lock() {
            runtime.paused.insert(project.into());
            for job in runtime
                .jobs
                .values()
                .filter(|j| j.automatic && j.project == project)
            {
                job.flag.store(true, Ordering::Release);
            }
        }
    }
    pub fn shutdown(&self) {
        self.stopped.store(true, Ordering::Release);
        if let Ok(runtime) = self.inner.lock() {
            for job in runtime.jobs.values() {
                job.flag.store(true, Ordering::Release);
            }
        }
    }
}

fn check(flag: &AtomicBool) -> Result<(), String> {
    if flag.load(Ordering::Acquire) {
        Err("备份任务已取消。".into())
    } else {
        Ok(())
    }
}
fn store_report(
    s: &mut super::Store,
    catalog: &mut Catalog,
    report: Report,
    flag: &AtomicBool,
) -> Result<Report, String> {
    let folder = FolderGuard::open(&report.path)?;
    let profile = s.profile.path().to_owned();
    let pinned: Report = s
        .active(&report.project_id)?
        .verify_backup_cancelled(&profile, &folder, flag)?
        .into();
    if pinned != report {
        return Err("备份在登记前发生变化，请重新导入校验。".into());
    }
    catalog.put(report.clone(), Directory::capture(&folder)?)?;
    storage::save(&s.profile, catalog)
        .map_err(|error| format!("备份已生成，但清单未保存。请用导入校验重新登记。{error}"))?;
    Ok(report)
}

#[tauri::command]
pub async fn backup_state(store: State<'_, Desktop>, project_id: String) -> Result<View, String> {
    store
        .run(move |s| {
            s.active(&project_id)?;
            let catalog = storage::load(s.profile.path(), &project_id)?;
            Ok(View {
                settings: catalog.settings(),
                entries: catalog
                    .entries
                    .into_iter()
                    .map(|r| Entry {
                        verification: if r.report.manifest_sha256.is_none() {
                            Verification::Unchecked
                        } else {
                            r.verification
                        },
                        report: r.report,
                    })
                    .collect(),
                last_error: catalog.last_error,
            })
        })
        .await
}

#[tauri::command]
pub async fn backup_choose(
    window: Window,
    store: State<'_, Desktop>,
    backup: State<'_, BackupState>,
    project_id: String,
    purpose: Purpose,
) -> Result<Option<Folder>, String> {
    let id = project_id.clone();
    store.run(move |s| s.active(&id).map(|_| ())).await?;
    let title = match purpose {
        Purpose::Backup => "选择备份保存文件夹",
        Purpose::Restore => "选择恢复副本保存文件夹",
        Purpose::Verify => "选择待校验的备份文件夹",
        Purpose::Inspect => "选择只读核验的保全副本文件夹",
    };
    let Some(path) = choose(&window, title).await? else {
        return Ok(None);
    };
    let state = backup.inner().clone();
    store
        .run(move |s| {
            s.active(&project_id)?;
            let folder = Arc::new(FolderGuard::open(&path)?);
            if purpose != Purpose::Verify {
                folder.require_creation_access()?;
            }
            let token = ids::new_id()?;
            let mut runtime = state.inner.lock().map_err(|_| "备份管理器未响应。")?;
            runtime
                .tokens
                .retain(|_, t| t.created.elapsed() < Duration::from_secs(1800));
            if runtime.tokens.len() >= 32 {
                return Err("目录选择过多，请关闭其他备份面板后重试。".into());
            }
            runtime.tokens.insert(
                token.clone(),
                Token {
                    project: project_id,
                    purpose,
                    folder,
                    created: Instant::now(),
                },
            );
            Ok(Some(Folder { token, path }))
        })
        .await
}

#[tauri::command]
pub fn backup_release(backup: State<'_, BackupState>, token: String) -> Result<(), String> {
    backup
        .inner
        .lock()
        .map_err(|_| "备份管理器未响应。")?
        .tokens
        .remove(&token);
    Ok(())
}

#[tauri::command]
pub async fn backup_configure(
    store: State<'_, Desktop>,
    backup: State<'_, BackupState>,
    project_id: String,
    token: Option<String>,
    enabled: bool,
    interval_minutes: u32,
) -> Result<Settings, String> {
    if !(5..=1440).contains(&interval_minutes) {
        return Err("自动备份间隔须为 5 至 1440 分钟。".into());
    }
    if !enabled {
        backup.cancel_automatic(&project_id);
    }
    let state = backup.inner().clone();
    store
        .run(move |s| {
            s.active(&project_id)?;
            let mut catalog = storage::load(s.profile.path(), &project_id)?;
            if let Some(token) = token {
                let selected = state.token(&token, &project_id, Purpose::Backup)?;
                catalog.directory = Some(Directory::capture(&selected)?);
            }
            if enabled {
                let directory = catalog
                    .directory
                    .as_ref()
                    .ok_or("请先选择并授权自动备份目录。")?
                    .open()?;
                s.active(&project_id)?
                    .check_backup_destination(&directory)?;
            }
            catalog.enabled = enabled;
            catalog.interval_minutes = interval_minutes;
            catalog.last_attempt_ms = ids::now_ms();
            catalog.last_error = None;
            storage::save(&s.profile, &mut catalog)?;
            if enabled {
                state
                    .inner
                    .lock()
                    .map_err(|_| "备份管理器未响应。")?
                    .paused
                    .remove(&project_id);
            }
            Ok(catalog.settings())
        })
        .await
}

#[tauri::command]
pub async fn backup_create(
    store: State<'_, Desktop>,
    backup: State<'_, BackupState>,
    project_id: String,
    token: String,
    job_id: String,
) -> Result<Report, String> {
    let job = backup.begin(&project_id, job_id, false)?;
    let flag = Arc::clone(&job.flag);
    let state = backup.inner().clone();
    let result = store
        .run(move |s| {
            check(&flag)?;
            let destination = state.token(&token, &project_id, Purpose::Backup)?;
            let profile = s.profile.path().to_owned();
            s.active(&project_id)?;
            let mut catalog = storage::load(&profile, &project_id)?;
            let report = s
                .active(&project_id)?
                .create_backup(&profile, &destination, &flag)?
                .into();
            store_report(s, &mut catalog, report, &flag)
        })
        .await;
    drop(job);
    result
}

#[tauri::command]
pub async fn backup_import(
    store: State<'_, Desktop>,
    backup: State<'_, BackupState>,
    project_id: String,
    token: String,
    job_id: String,
) -> Result<Report, String> {
    let job = backup.begin(&project_id, job_id, false)?;
    let flag = Arc::clone(&job.flag);
    let state = backup.inner().clone();
    let result = store
        .run(move |s| {
            check(&flag)?;
            let bundle = state.token(&token, &project_id, Purpose::Verify)?;
            let profile = s.profile.path().to_owned();
            s.active(&project_id)?;
            let mut catalog = storage::load(&profile, &project_id)?;
            let report = s
                .active(&project_id)?
                .verify_backup_cancelled(&profile, &bundle, &flag)?
                .into();
            store_report(s, &mut catalog, report, &flag)
        })
        .await;
    drop(job);
    result
}

#[tauri::command]
pub async fn backup_verify(
    store: State<'_, Desktop>,
    backup: State<'_, BackupState>,
    project_id: String,
    backup_id: String,
    job_id: String,
) -> Result<Report, String> {
    let job = backup.begin(&project_id, job_id, false)?;
    let flag = Arc::clone(&job.flag);
    let result = store
        .run(move |s| {
            check(&flag)?;
            let profile = s.profile.path().to_owned();
            s.active(&project_id)?;
            let mut catalog = storage::load(&profile, &project_id)?;
            let entry = catalog.entry(&backup_id)?.clone();
            let result = entry.directory.open().and_then(|bundle| {
                let report: Report = s
                    .active(&project_id)?
                    .verify_backup_cancelled(&profile, &bundle, &flag)?
                    .into();
                if report.id != backup_id
                    || entry.report.manifest_sha256.is_some()
                        && entry.report.manifest_sha256 != report.manifest_sha256
                {
                    return Err("备份标识或清单已变化，未使用其他备份替代。".into());
                }
                Ok(report)
            });
            match result {
                Ok(report) => store_report(s, &mut catalog, report, &flag),
                Err(error) => {
                    if let Some(entry) = catalog
                        .entries
                        .iter_mut()
                        .find(|r| r.report.id == backup_id)
                    {
                        entry.verification = if flag.load(Ordering::Acquire) {
                            Verification::Unchecked
                        } else {
                            Verification::Failed
                        };
                    }
                    catalog.last_error = Some(error.clone());
                    storage::save(&s.profile, &mut catalog)?;
                    Err(error)
                }
            }
        })
        .await;
    drop(job);
    result
}

// A cancelled or failed recheck can leave the original digest on disk.
// Require a successful check of this record before doing the live checks in
// restore_backup. Older entries obtain their digest through backup_verify.
fn restore_manifest(entry: &storage::Record) -> Result<&str, String> {
    match (entry.verification, entry.report.manifest_sha256.as_deref()) {
        (Verification::Verified, Some(digest)) => Ok(digest),
        _ => Err("请先校验此备份，再恢复独立副本。".into()),
    }
}

#[tauri::command]
pub async fn backup_restore(
    store: State<'_, Desktop>,
    backup: State<'_, BackupState>,
    project_id: String,
    backup_id: String,
    token: String,
    job_id: String,
) -> Result<Report, String> {
    let job = backup.begin(&project_id, job_id, false)?;
    let flag = Arc::clone(&job.flag);
    let state = backup.inner().clone();
    let result = store
        .run(move |s| {
            check(&flag)?;
            let destination = state.token(&token, &project_id, Purpose::Restore)?;
            let profile = s.profile.path().to_owned();
            s.active(&project_id)?;
            let catalog = storage::load(&profile, &project_id)?;
            let entry = catalog.entry(&backup_id)?;
            let digest = restore_manifest(entry)?;
            let bundle = entry.directory.open()?;
            // Restore verifies the exact manifest selected from the catalog
            // and holds that manifest throughout the copy.
            s.active(&project_id)?
                .restore_backup(&profile, &bundle, &destination, digest, &flag)
                .map(Report::from)
        })
        .await;
    drop(job);
    result
}

#[tauri::command]
pub fn backup_cancel(backup: State<'_, BackupState>, job_id: String) -> Result<bool, String> {
    let runtime = backup.inner.lock().map_err(|_| "备份管理器未响应。")?;
    if let Some(job) = runtime.jobs.get(&job_id) {
        job.flag.store(true, Ordering::Release);
        Ok(true)
    } else {
        Ok(false)
    }
}

/// Call once after managing Desktop and BackupState. No OS scheduled tasks or
/// subprocesses: only the currently open authorized Development project is used.
pub fn start_scheduler(desktop: Desktop, backup: BackupState) -> Result<(), String> {
    if backup.started.swap(true, Ordering::AcqRel) {
        return Ok(());
    }
    std::thread::Builder::new()
        .name("vss-backup-scheduler".into())
        .spawn(move || {
            while !backup.stopped.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_secs(30));
                if backup.stopped.load(Ordering::Acquire) {
                    break;
                }
                let state = backup.clone();
                let _ = tauri::async_runtime::block_on(desktop.run(move |s| {
                    let Some(project_id) = s.active.as_ref().map(|p| p.id().to_owned()) else {
                        return Ok(());
                    };
                    s.active(&project_id)?;
                    let profile = s.profile.path().to_owned();
                    let mut catalog = storage::load(&profile, &project_id)?;
                    let now = ids::now_ms();
                    if !catalog.enabled
                        || now.saturating_sub(catalog.last_attempt_ms)
                            < i64::from(catalog.interval_minutes) * 60_000
                    {
                        return Ok(());
                    }
                    let job = match state.begin(&project_id, ids::new_id()?, true) {
                        Ok(job) => job,
                        Err(_) => return Ok(()),
                    };
                    catalog.last_attempt_ms = now;
                    storage::save(&s.profile, &mut catalog)?;
                    let outcome = (|| {
                        check(&job.flag)?;
                        let folder = catalog
                            .directory
                            .as_ref()
                            .ok_or("自动备份目录授权缺失。")?
                            .open()?;
                        let report = s
                            .active(&project_id)?
                            .create_backup(&profile, &folder, &job.flag)?
                            .into();
                        store_report(s, &mut catalog, report, &job.flag).map(|_| ())
                    })();
                    if let Err(error) = outcome {
                        catalog.last_error = Some(error);
                        storage::save(&s.profile, &mut catalog)?;
                    }
                    Ok(())
                }));
            }
        })
        .map_err(|_| "无法启动应用内自动备份，请使用手动备份。")?;
    Ok(())
}

#[cfg(test)]
mod tests;
