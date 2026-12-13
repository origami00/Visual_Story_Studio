use super::Desktop;
use crate::atlas::{Data, Generation, GenerationRequest, Request, Response};
use tauri::State;

#[tauri::command]
pub(crate) async fn atlas_directory(
    store: State<'_, Desktop>,
    project_id: String,
) -> Result<Data, String> {
    store
        .run(move |s| s.active(&project_id)?.atlas_directory())
        .await
}
#[tauri::command]
pub(crate) async fn atlas_generate_preview(
    store: State<'_, Desktop>,
    request: GenerationRequest,
) -> Result<Generation, String> {
    store
        .run(move |s| {
            s.active(&request.project_id)?
                .atlas_generate_preview(request)
        })
        .await
}
#[tauri::command]
pub(crate) async fn atlas_commit(
    store: State<'_, Desktop>,
    document_id: String,
    request: Request,
) -> Result<Response, String> {
    store
        .run(move |s| {
            s.active(&request.project_id)?
                .atlas_commit(&document_id, request)
        })
        .await
}
