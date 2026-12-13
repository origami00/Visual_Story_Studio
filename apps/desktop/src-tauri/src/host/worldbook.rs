use super::{Desktop, owner};
use crate::worldbook::{CommitResult, Data, Request};
use tauri::{State, Window};

#[tauri::command]
pub(crate) async fn worldbook_directory(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
) -> Result<Data, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.worldbook_directory())
        .await
}

#[tauri::command]
pub(crate) async fn worldbook_commit(
    window: Window,
    store: State<'_, Desktop>,
    document_id: String,
    request: Request,
) -> Result<CommitResult, String> {
    owner(&window)?;
    store
        .run(move |s| {
            s.active(&request.project_id)?
                .worldbook_commit(&document_id, request)
        })
        .await
}

#[tauri::command]
pub(crate) async fn worldbook_trace(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    document_id: String,
    kind: crate::worldbook::trace::Kind,
    id: Option<String>,
) -> Result<crate::worldbook::trace::Trace, String> {
    owner(&window)?;
    store
        .run(move |s| {
            s.active(&project_id)?
                .worldbook_trace(&document_id, kind, id.as_deref())
        })
        .await
}
