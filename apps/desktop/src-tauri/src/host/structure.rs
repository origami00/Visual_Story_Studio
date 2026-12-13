//! Native identity and authorization remain owned by the active project store.
use super::Desktop;
use crate::project::structure::{StructureRequest, StructureView};
use tauri::State;

#[tauri::command]
pub(crate) async fn structure_read(
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
) -> Result<StructureView, String> {
    store
        .run(move |s| s.active(&project_id)?.structure_read(&work_id))
        .await
}

#[tauri::command]
pub(crate) async fn structure_edit(
    store: State<'_, Desktop>,
    project_id: String,
    request: StructureRequest,
) -> Result<StructureView, String> {
    store
        .run(move |s| s.active(&project_id)?.structure_edit(&request))
        .await
}

#[tauri::command]
pub(crate) async fn structure_history(
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
    id: String,
) -> Result<StructureView, String> {
    store
        .run(move |s| s.active(&project_id)?.structure_history(&work_id, &id))
        .await
}
