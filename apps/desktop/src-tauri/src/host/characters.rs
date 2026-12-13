use super::{Desktop, owner};
use crate::characters::{CommitResult, Data, Request};
use tauri::{State, Window};

#[tauri::command]
pub(crate) async fn character_directory(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
) -> Result<Data, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.character_directory())
        .await
}

#[tauri::command]
pub(crate) async fn character_commit(
    window: Window,
    store: State<'_, Desktop>,
    document_id: String,
    request: Request,
) -> Result<CommitResult, String> {
    owner(&window)?;
    store
        .run(move |s| {
            s.active(&request.project_id)?
                .character_commit(&document_id, request)
        })
        .await
}

#[tauri::command]
pub(crate) async fn read_character_context(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    character_id: String,
) -> Result<crate::characters::context::Context, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.character_context(&character_id))
        .await
}
