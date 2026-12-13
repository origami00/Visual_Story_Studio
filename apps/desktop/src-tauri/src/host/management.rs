//! Only native registrations, UI directory capabilities and the active session
//! are accepted. Opening is always read-only with respect to schema changes.
use super::{Desktop, Store, owner};
use crate::{
    binding::Binding,
    bootstrap::development,
    folder::FolderGuard,
    ids,
    project::{ProjectView, works::WorkSummary},
};
use std::path::{Path, PathBuf};
use tauri::{State, Window};
use vss_migration_runner::desktop_development::MAXIMUM_SCHEMA;

#[tauri::command]
pub(crate) async fn list_works(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    query: String,
) -> Result<Vec<WorkSummary>, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.list_works(&query))
        .await
}

#[tauri::command]
pub(crate) async fn refresh_project(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
) -> Result<ProjectView, String> {
    owner(&window)?;
    store.run(move |s| s.active(&project_id)?.view()).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn update_work(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
    expected_updated_at: i64,
    name: String,
    description: String,
    command_id: String,
) -> Result<WorkSummary, String> {
    owner(&window)?;
    store
        .run(move |s| {
            s.active(&project_id)?.update_work(
                &work_id,
                expected_updated_at,
                &name,
                &description,
                &command_id,
            )
        })
        .await
}

#[tauri::command]
pub(crate) async fn set_work_archived(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
    expected_updated_at: i64,
    archived: bool,
    command_id: String,
) -> Result<WorkSummary, String> {
    owner(&window)?;
    store
        .run(move |s| {
            s.active(&project_id)?.set_work_archived(
                &work_id,
                expected_updated_at,
                archived,
                &command_id,
            )
        })
        .await
}

const RECHECK: &str = "项目身份或文件已变化，请重新打开项目检查。";

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpgradeInfo {
    token: String,
    title: String,
    path: PathBuf,
    from: i64,
    to: i64,
    bytes: u64,
}

pub(super) struct Upgrade {
    info: UpgradeInfo,
    id: String,
    actor: String,
    hash: String,
    directory: FolderGuard,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Upgraded {
    project: ProjectView,
    backup_path: PathBuf,
    from: i64,
    to: i64,
}

fn file_fingerprint(path: &Path) -> Result<(String, u64), String> {
    use sha2::{Digest, Sha256};
    use std::{fs::OpenOptions, os::windows::fs::OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
    crate::folder::verify_regular(path)?;
    let mut src = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| "项目正在使用，关闭其他写作窗口后重试。")?;
    let mut hash = Sha256::new();
    let bytes = std::io::copy(&mut src, &mut hash).map_err(|_| RECHECK)?;
    Ok((format!("{:x}", hash.finalize()), bytes))
}

impl Store {
    fn prepare_upgrade(&mut self, project_id: &str) -> Result<UpgradeInfo, String> {
        self.require_idle()?;
        self.upgrade = None;
        let binding = Binding::read(self.profile.path(), project_id)?;
        let directory = FolderGuard::open(&binding.path)?;
        let from = development::verify(self.profile.path(), &directory, project_id)?;
        if !(4..MAXIMUM_SCHEMA).contains(&from) {
            return Err("此项目不需要当前升级。".into());
        }
        let (hash, bytes) = file_fingerprint(&directory.path().join("data/project.sqlite3"))?;
        let info = UpgradeInfo {
            token: ids::new_id()?,
            title: binding.title,
            path: binding.path,
            from,
            to: MAXIMUM_SCHEMA,
            bytes,
        };
        self.upgrade = Some(Upgrade {
            info: info.clone(),
            id: binding.id,
            actor: binding.actor,
            hash,
            directory,
        });
        Ok(info)
    }

    fn apply_upgrade(&mut self, token: &str) -> Result<Upgraded, String> {
        self.require_idle()?;
        if !self
            .upgrade
            .as_ref()
            .is_some_and(|item| item.info.token == token)
        {
            return Err(RECHECK.into());
        }
        let pending = self.upgrade.take().ok_or(RECHECK)?;
        let info = pending.info;
        let profile = self.profile.path();
        let bound = Binding::read(profile, &pending.id)?;
        pending.directory.verify()?;
        if bound.actor != pending.actor
            || bound.title != info.title
            || bound.path != info.path
            || development::verify(profile, &pending.directory, &pending.id)? != info.from
            || file_fingerprint(&info.path.join("data/project.sqlite3"))?.0 != pending.hash
        {
            return Err(RECHECK.into());
        }
        let report = development::migrate(profile, &pending.directory, &pending.id)?;
        if report.from_version != info.from
            || report.to_version != info.to
            || report.integrity.version != info.to
        {
            return Err("升级结果需复核，请保留项目目录和迁移备份后重新打开。".into());
        }
        let backup_path = report
            .backup
            .ok_or("未能确认升级前备份，请保留项目目录。")?
            .backup_path;
        let project = self.open(&info.path, Some(&pending.id)).map_err(|e| {
            format!(
                "项目已升级，但未能打开。请保留迁移备份 {}。{e}",
                backup_path.display()
            )
        })?;
        Ok(Upgraded {
            project,
            backup_path,
            from: report.from_version,
            to: report.to_version,
        })
    }
}

#[tauri::command]
pub(crate) async fn prepare_upgrade(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
) -> Result<UpgradeInfo, String> {
    owner(&window)?;
    store.run(move |s| s.prepare_upgrade(&project_id)).await
}

#[tauri::command]
pub(crate) async fn apply_upgrade(
    window: Window,
    store: State<'_, Desktop>,
    token: String,
) -> Result<Upgraded, String> {
    owner(&window)?;
    store.run(move |s| s.apply_upgrade(&token)).await
}

#[tauri::command]
pub(crate) async fn cancel_upgrade(
    window: Window,
    store: State<'_, Desktop>,
    token: String,
) -> Result<(), String> {
    owner(&window)?;
    store
        .with_lock(move |s| {
            if s.upgrade.as_ref().is_some_and(|u| u.info.token == token) {
                s.upgrade = None;
            }
            Ok(())
        })
        .await
}
