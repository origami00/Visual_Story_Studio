use super::{Desktop, owner};
use crate::timelines::{Graph, Request};
use tauri::{State, Window};

#[tauri::command]
pub(crate) async fn read_temporal_proof(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    document_id: String,
) -> Result<crate::timelines::proof::Proof, String> {
    owner(&window)?;
    store
        .run(move |state| state.active(&project_id)?.read_temporal_proof(&document_id))
        .await
}

#[tauri::command]
pub(crate) async fn read_timeline_graph(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
) -> Result<Graph, String> {
    owner(&window)?;
    store
        .run(move |state| state.active(&project_id)?.read_timeline_graph())
        .await
}

#[tauri::command]
pub(crate) async fn mutate_timeline_graph(
    window: Window,
    store: State<'_, Desktop>,
    request: Request,
) -> Result<Graph, String> {
    owner(&window)?;
    store
        .run(move |state| {
            state
                .active(&request.project_id)?
                .mutate_timeline_graph(&request)
        })
        .await
}
