//! Native identity and authorization remain owned by the active project store.
use super::{Desktop, owner};
use crate::project::structure::{StructureRequest, StructureView};
use tauri::{State, Window};

#[tauri::command]
pub(crate) async fn structure_read(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
) -> Result<StructureView, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.structure_read(&work_id))
        .await
}

#[tauri::command]
pub(crate) async fn structure_edit(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    request: StructureRequest,
) -> Result<StructureView, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.structure_edit(&request))
        .await
}

#[tauri::command]
pub(crate) async fn structure_history(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
    id: String,
) -> Result<StructureView, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.structure_history(&work_id, &id))
        .await
}
