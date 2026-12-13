use super::{Desktop, owner};
use crate::screenplay::node::lifecycle::{Catalog, Outcome, Request};
use tauri::{State, Window};
#[tauri::command]
pub(crate) async fn list_node_screenplays(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
) -> Result<Catalog, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.node_screenplays(&work_id))
        .await
}
#[tauri::command]
pub(crate) async fn mutate_node_screenplay_lifecycle(
    window: Window,
    store: State<'_, Desktop>,
    request: Request,
) -> Result<Outcome, String> {
    owner(&window)?;
    store
        .run(move |s| {
            s.active(&request.project_id)?
                .node_screenplay_lifecycle(&request)
        })
        .await
}
