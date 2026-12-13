use super::Desktop;
use crate::characters::{CommitResult, Data, Request};
use tauri::State;

#[tauri::command]
pub(crate) async fn character_directory(
    store: State<'_, Desktop>,
    project_id: String,
) -> Result<Data, String> {
    store
        .run(move |s| s.active(&project_id)?.character_directory())
        .await
}

#[tauri::command]
pub(crate) async fn character_commit(
    store: State<'_, Desktop>,
    document_id: String,
    request: Request,
) -> Result<CommitResult, String> {
    store
        .run(move |s| {
            s.active(&request.project_id)?
                .character_commit(&document_id, request)
        })
        .await
}
