use super::{Desktop, owner};
use crate::work_relations::{Directory, Request, Saved};
use tauri::{State, Window};

#[tauri::command]
pub(crate) async fn work_relation_directory(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    document_id: String,
) -> Result<Directory, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.work_relations(&document_id))
        .await
}

#[tauri::command]
pub(crate) async fn mutate_work_relation(
    window: Window,
    store: State<'_, Desktop>,
    request: Request,
) -> Result<Saved, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&request.project_id)?.edit_work_relation(&request))
        .await
}
