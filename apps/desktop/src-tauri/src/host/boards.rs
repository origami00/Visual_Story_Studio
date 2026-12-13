use super::{Desktop, owner};
use crate::boards::{Graph, Request};
use tauri::{State, Window};

#[tauri::command]
pub(crate) async fn read_visual_boards(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
) -> Result<Graph, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.visual_boards(&work_id))
        .await
}

#[tauri::command]
pub(crate) async fn save_visual_board(
    window: Window,
    store: State<'_, Desktop>,
    request: Request,
) -> Result<Graph, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&request.project_id)?.save_visual_board(&request))
        .await
}
