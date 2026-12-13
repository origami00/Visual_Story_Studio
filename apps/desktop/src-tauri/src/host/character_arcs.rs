use super::{Desktop, owner};
use crate::character_arcs::{Graph, Request};
use tauri::{State, Window};

#[tauri::command]
pub(crate) async fn read_character_arcs(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
) -> Result<Graph, String> {
    owner(&window)?;
    store
        .run(move |state| state.active(&project_id)?.read_character_arcs(&work_id))
        .await
}

#[tauri::command]
pub(crate) async fn mutate_character_arcs(
    window: Window,
    store: State<'_, Desktop>,
    request: Request,
) -> Result<Graph, String> {
    owner(&window)?;
    store
        .run(move |state| {
            state
                .active(&request.project_id)?
                .mutate_character_arcs(&request)
        })
        .await
}
