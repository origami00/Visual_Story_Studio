use super::{Desktop, owner};
use crate::narrative_diagnostics::{Checked, Recheck, Report};
use tauri::{State, Window};
#[tauri::command]
pub(crate) async fn read_narrative_diagnostics(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    document_id: String,
    work_id: String,
) -> Result<Report, String> {
    owner(&window)?;
    store
        .run(move |s| {
            s.active(&project_id)?
                .narrative_diagnostics(&document_id, &work_id)
        })
        .await
}
#[tauri::command]
pub(crate) async fn recheck_narrative_diagnostic(
    window: Window,
    store: State<'_, Desktop>,
    request: Recheck,
) -> Result<Checked, String> {
    owner(&window)?;
    store
        .run(move |s| {
            s.active(&request.project_id)?
                .recheck_narrative_diagnostic(&request)
        })
        .await
}
