use super::{Desktop, EditRequest};
use crate::{
    chapters::ChapterResult,
    history::{HistoryRow, ResolveDraft},
    manuscripts::Work,
    save::Edit,
    structure_undo::Candidate,
};
use tauri::State;

#[tauri::command]
pub(crate) async fn history_list(
    store: State<'_, Desktop>,
    project_id: String,
    document_id: String,
    chapter_id: String,
) -> Result<Vec<HistoryRow>, String> {
    store
        .run(move |s| {
            s.active(&project_id)?
                .history_list(&document_id, &chapter_id)
        })
        .await
}

#[tauri::command]
pub(crate) async fn history_preview(
    store: State<'_, Desktop>,
    project_id: String,
    document_id: String,
    chapter_id: String,
    id: String,
) -> Result<String, String> {
    store
        .run(move |s| {
            s.active(&project_id)?
                .history_preview(&document_id, &chapter_id, &id)
        })
        .await
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct VersionRequest {
    project_id: String,
    document_id: String,
    chapter_id: String,
    expected_revision: i64,
    command_id: String,
}

#[tauri::command]
pub(crate) async fn star_version(
    store: State<'_, Desktop>,
    project_id: String,
    request: crate::history::stars::StarRequest,
) -> Result<(), String> {
    store
        .run(move |s| s.active(&project_id)?.star_version(request))
        .await
}

#[tauri::command]
pub(crate) async fn name_version(
    store: State<'_, Desktop>,
    request: VersionRequest,
    name: String,
    note: String,
) -> Result<String, String> {
    store
        .run(move |s| {
            s.active(&request.project_id)?.name_version(
                &request.document_id,
                &request.chapter_id,
                request.expected_revision,
                &name,
                &note,
                &request.command_id,
            )
        })
        .await
}

#[tauri::command]
pub(crate) async fn restore_version(
    store: State<'_, Desktop>,
    request: VersionRequest,
    id: String,
    preview: String,
) -> Result<Work, String> {
    store
        .run(move |s| {
            s.active(&request.project_id)?.restore_version(
                &request.document_id,
                &request.chapter_id,
                request.expected_revision,
                &id,
                &preview,
                &request.command_id,
            )
        })
        .await
}

#[tauri::command]
pub(crate) async fn stage_checkpoint(
    store: State<'_, Desktop>,
    request: EditRequest,
) -> Result<(), String> {
    store
        .run(move |s| {
            s.active(&request.project_id)?.stage_checkpoint(Edit {
                document: &request.document_id,
                chapter: request.chapter_id.as_deref(),
                expected: request.expected_revision,
                text: &request.text,
                command: &request.command_id,
            })
        })
        .await
}

#[tauri::command]
pub(crate) async fn resolve_draft(
    store: State<'_, Desktop>,
    project_id: String,
    request: ResolveDraft,
) -> Result<Work, String> {
    store
        .run(move |s| s.active(&project_id)?.resolve_draft(&request))
        .await
}

#[tauri::command]
pub(crate) async fn undo_candidate(
    store: State<'_, Desktop>,
    project_id: String,
    document_id: String,
) -> Result<Option<Candidate>, String> {
    store
        .run(move |s| s.active(&project_id)?.undo_candidate(&document_id))
        .await
}

#[tauri::command]
pub(crate) async fn undo_structure(
    store: State<'_, Desktop>,
    project_id: String,
    document_id: String,
    expected_revision: i64,
    operation_id: String,
    command_id: String,
) -> Result<ChapterResult, String> {
    store
        .run(move |s| {
            s.active(&project_id)?.undo_structure(
                &document_id,
                expected_revision,
                &operation_id,
                &command_id,
            )
        })
        .await
}
