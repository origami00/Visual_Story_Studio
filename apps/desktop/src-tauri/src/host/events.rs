use super::{Desktop, owner};
use crate::events::{Graph, Request};
use tauri::{State, Window};

#[tauri::command]
pub(crate) async fn read_event_graph(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
) -> Result<Graph, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.event_graph())
        .await
}

#[tauri::command]
pub(crate) async fn mutate_event_graph(
    window: Window,
    store: State<'_, Desktop>,
    request: Request,
) -> Result<Graph, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&request.project_id)?.edit_event_graph(&request))
        .await
}
