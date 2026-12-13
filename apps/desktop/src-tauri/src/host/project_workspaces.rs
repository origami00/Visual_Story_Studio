use super::{Desktop, owner};
use crate::project_workspaces::{Directory, Request, Saved};
use tauri::{State, Window};

#[tauri::command]
pub(crate) async fn project_workspace_directory(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    document_id: String,
) -> Result<Directory, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.project_workspaces(&document_id))
        .await
}

#[tauri::command]
pub(crate) async fn mutate_project_workspace(
    window: Window,
    store: State<'_, Desktop>,
    request: Request,
) -> Result<Saved, String> {
    owner(&window)?;
    store
        .run(move |s| {
            s.active(&request.project_id)?
                .edit_project_workspace(&request)
        })
        .await
}
