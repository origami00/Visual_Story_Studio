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
use std::path::PathBuf;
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
    project_id: String,
    title: String,
    path: PathBuf,
    from: i64,
    to: i64,
    bytes: u64,
}

pub(super) struct Upgrade {
    info: UpgradeInfo,
    binding: Binding,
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

impl Store {
    fn prepare_upgrade(&mut self, project_id: &str) -> Result<UpgradeInfo, String> {
        self.require_idle()?;
        self.upgrade = None;
        let binding = Binding::read(self.profile.path(), project_id)?;
        let directory = FolderGuard::open(&binding.path)?;
        let source = development::prepare_upgrade(self.profile.path(), &directory, &binding)?;
        let info = UpgradeInfo {
            token: ids::new_id()?,
            project_id: binding.id.clone(),
            title: binding.title.clone(),
            path: binding.path.clone(),
            from: source.version,
            to: MAXIMUM_SCHEMA,
            bytes: source.bytes,
        };
        self.upgrade = Some(Upgrade {
            info: info.clone(),
            binding,
            hash: source.sha256,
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
        // The registration file itself and the registered database identity
        // must still be the ones reviewed. Keep the pin through native reopen.
        let _registration = pending.binding.pin_current(profile).map_err(|_| RECHECK)?;
        pending.directory.verify()?;
        let report = development::migrate_confirmed(
            profile,
            &pending.directory,
            &info.project_id,
            info.from,
            &pending.hash,
        )?;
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
        let project = self.open(&info.path, Some(&info.project_id)).map_err(|e| {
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

#[cfg(test)]
#[path = "upgrade_exercise.rs"]
mod upgrade_exercise;
