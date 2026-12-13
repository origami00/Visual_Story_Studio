use super::Desktop;
use crate::maps::{Data, Marker, PreviewRequest, Request, ResultData};
use tauri::State;

#[tauri::command]
pub(crate) async fn image_map_directory(
    store: State<'_, Desktop>,
    project_id: String,
) -> Result<Data, String> {
    store
        .run(move |s| s.active(&project_id)?.image_map_directory())
        .await
}

#[tauri::command]
pub(crate) async fn image_map_preview(
    store: State<'_, Desktop>,
    request: PreviewRequest,
) -> Result<Vec<Marker>, String> {
    store
        .run(move |s| s.active(&request.project_id)?.image_map_preview(request))
        .await
}

#[tauri::command]
pub(crate) async fn image_map_commit(
    store: State<'_, Desktop>,
    document_id: String,
    request: Request,
) -> Result<ResultData, String> {
    store
        .run(move |s| {
            s.active(&request.project_id)?
                .image_map_commit(&document_id, request)
        })
        .await
}
