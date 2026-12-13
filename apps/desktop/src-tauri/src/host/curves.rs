use super::{Desktop, owner};
use crate::curves::{CurveView, Request};
use tauri::{State, Window};
#[tauri::command]
pub(crate) async fn read_curves(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    document_id: String,
    work_id: String,
) -> Result<CurveView, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.curves(&document_id, &work_id))
        .await
}
#[tauri::command]
pub(crate) async fn mutate_curves(
    window: Window,
    store: State<'_, Desktop>,
    request: Request,
) -> Result<CurveView, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&request.project_id)?.edit_curves(&request))
        .await
}
#[tauri::command]
pub(crate) async fn preview_curve_history(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    document_id: String,
    work_id: String,
    id: String,
) -> Result<CurveView, String> {
    owner(&window)?;
    store
        .run(move |s| {
            s.active(&project_id)?
                .curve_history(&document_id, &work_id, &id)
        })
        .await
}

#[tauri::command]
pub(crate) async fn read_curve_evidence(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    document_id: String,
    work_id: String,
    series_id: String,
    character_id: Option<String>,
) -> Result<crate::curves::evidence::Evidence, String> {
    owner(&window)?;
    store
        .run(move |s| {
            s.active(&project_id)?.curve_evidence(
                &document_id,
                &work_id,
                &series_id,
                character_id.as_deref(),
            )
        })
        .await
}
