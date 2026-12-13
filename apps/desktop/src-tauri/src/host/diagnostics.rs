//! Registration-only browsing and explicitly requested, read-only diagnostics.
mod report;

use super::{Desktop, owner};
use report::{Registry, Report};
use tauri::{State, Window};

#[tauri::command]
pub(crate) async fn list_registered_projects(
    window: Window,
    store: State<'_, Desktop>,
) -> Result<Registry, String> {
    owner(&window)?;
    store.run(|s| report::registered(s.profile.path())).await
}

#[tauri::command]
pub(crate) async fn diagnose_project(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
) -> Result<Report, String> {
    owner(&window)?;
    store
        .run(move |s| {
            s.require_idle()?;
            report::diagnose(s.profile.path(), &project_id)
        })
        .await
}
