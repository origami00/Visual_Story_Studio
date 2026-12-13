use super::{Desktop, owner};
use crate::shots::{Graph, Request};
use tauri::{State, Window};

#[tauri::command]
pub(crate) async fn read_shot_list(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
) -> Result<Graph, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.shot_list(&work_id))
        .await
}

#[tauri::command]
pub(crate) async fn mutate_shot_list(
    window: Window,
    store: State<'_, Desktop>,
    request: Request,
) -> Result<Graph, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&request.project_id)?.edit_shot_list(&request))
        .await
}
