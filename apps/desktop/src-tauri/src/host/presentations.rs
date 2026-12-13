use super::{Desktop, owner};
use crate::presentations::{Catalog, CommitResult, Request};
use tauri::{State, Window};
#[tauri::command]
pub(crate) async fn read_story_usage(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    document_id: String,
) -> Result<Catalog, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.story_usage(&document_id))
        .await
}
#[tauri::command]
pub(crate) async fn mutate_story_usage(
    window: Window,
    store: State<'_, Desktop>,
    request: Request,
) -> Result<CommitResult, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&request.project_id)?.edit_story_usage(&request))
        .await
}
