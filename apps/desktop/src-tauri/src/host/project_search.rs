//! The main window and active native binding own access. SearchState contains
//! ephemeral read projections only, and cancellation never needs the Store lock.
use super::{Desktop, owner};
use crate::project_search::{runtime::SearchState, *};
use tauri::{State, Window};
#[tauri::command]
pub(crate) async fn project_search_catalog(
    window: Window,
    store: State<'_, Desktop>,
    scope: Scope,
) -> Result<Catalog, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&scope.project_id)?.search_catalog(&scope))
        .await
}
#[tauri::command]
pub(crate) async fn project_search(
    window: Window,
    store: State<'_, Desktop>,
    search: State<'_, SearchState>,
    request: Query,
) -> Result<Page, String> {
    owner(&window)?;
    let state = search.inner().clone();
    let ticket = state.begin(&request.project_id, &request.request_id)?;
    store
        .run(move |s| {
            s.active(&request.project_id)?
                .capture_search(request, &state, &ticket)
        })
        .await
}
#[tauri::command]
pub(crate) async fn project_search_page(
    window: Window,
    store: State<'_, Desktop>,
    search: State<'_, SearchState>,
    request: PageRequest,
) -> Result<Page, String> {
    owner(&window)?;
    let state = search.inner().clone();
    store
        .run(move |s| s.active(&request.project_id)?.search_page(&state, &request))
        .await
}
#[tauri::command]
pub(crate) async fn project_search_resolve(
    window: Window,
    store: State<'_, Desktop>,
    search: State<'_, SearchState>,
    request: ResolveRequest,
) -> Result<Resolution, String> {
    owner(&window)?;
    let state = search.inner().clone();
    store
        .run(move |s| {
            s.active(&request.project_id)?
                .resolve_search(&state, &request)
        })
        .await
}
#[tauri::command]
pub(crate) async fn project_search_follow(
    window: Window,
    store: State<'_, Desktop>,
    search: State<'_, SearchState>,
    request: FollowRequest,
) -> Result<Target, String> {
    owner(&window)?;
    let state = search.inner().clone();
    store
        .run(move |s| {
            s.active(&request.project_id)?
                .follow_search(&state, &request)
        })
        .await
}
#[tauri::command]
pub(crate) async fn project_search_return(
    window: Window,
    store: State<'_, Desktop>,
    search: State<'_, SearchState>,
    project_id: String,
    snapshot_id: String,
) -> Result<Target, String> {
    owner(&window)?;
    let state = search.inner().clone();
    store
        .run(move |s| s.active(&project_id)?.return_search(&state, &snapshot_id))
        .await
}
#[tauri::command]
pub(crate) fn project_search_cancel(
    window: Window,
    search: State<'_, SearchState>,
    project_id: String,
    request_id: String,
) -> Result<bool, String> {
    owner(&window)?;
    search.cancel(&project_id, &request_id)
}
#[tauri::command]
pub(crate) fn project_search_release(
    window: Window,
    search: State<'_, SearchState>,
    project_id: String,
    snapshot_id: String,
) -> Result<(), String> {
    owner(&window)?;
    search.release(&project_id, &snapshot_id)
}
