use super::Desktop;
use crate::worldbook::{CommitResult, Data, Request};
use tauri::State;

#[tauri::command]
pub(crate) async fn worldbook_directory(
    store: State<'_, Desktop>,
    project_id: String,
) -> Result<Data, String> {
    store
        .run(move |s| s.active(&project_id)?.worldbook_directory())
        .await
}

#[tauri::command]
pub(crate) async fn worldbook_commit(
    store: State<'_, Desktop>,
    document_id: String,
    request: Request,
) -> Result<CommitResult, String> {
    store
        .run(move |s| {
            s.active(&request.project_id)?
                .worldbook_commit(&document_id, request)
        })
        .await
}
