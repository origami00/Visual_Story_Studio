use super::{Desktop, owner};
use crate::prompt_tasks::{Directory, Request, Saved};
use tauri::{State, Window};

#[tauri::command]
pub(crate) async fn prompt_task_directory(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    document_id: String,
) -> Result<Directory, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.prompt_tasks(&document_id))
        .await
}

#[tauri::command]
pub(crate) async fn create_prompt_task(
    window: Window,
    store: State<'_, Desktop>,
    request: Request,
) -> Result<Saved, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&request.project_id)?.create_prompt_task(&request))
        .await
}
