use super::{Desktop, choose, export::check_folder, owner};
use crate::{
    export::disk,
    folder::{FolderGuard, verify_regular},
    interchange::{
        self, ExchangeSelections, ExportPreview, ExportRequest, ImportPreview, ImportRequest,
        Parsed,
    },
    picker,
    screenplay::Snapshot,
};
use std::{
    fs::OpenOptions,
    io::Read,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
    sync::atomic::AtomicBool,
};
use tauri::{State, Window};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
};

fn inspected(path: &Path) -> Result<Parsed, String> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("INTERCHANGE_INVALID")?;
    let parent = FolderGuard::open(path.parent().ok_or("INTERCHANGE_INVALID")?)?;
    verify_regular(path)?;
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| "INTERCHANGE_IO")?;
    let metadata = file.metadata().map_err(|_| "INTERCHANGE_IO")?;
    if !metadata.is_file()
        || metadata.file_attributes()
            & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DEVICE | FILE_ATTRIBUTE_OFFLINE)
            != 0
    {
        return Err("INTERCHANGE_INVALID".into());
    }
    if metadata.len() > interchange::MAX_INPUT as u64 {
        return Err("INTERCHANGE_LIMIT".into());
    }
    let mut bytes = Vec::new();
    file.take(interchange::MAX_INPUT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "INTERCHANGE_IO")?;
    parent.verify()?;
    interchange::parse(file_name, &bytes)
}

#[tauri::command]
pub(crate) async fn inspect_screenplay_exchange(
    window: Window,
    store: State<'_, Desktop>,
    selections: State<'_, ExchangeSelections>,
    project_id: String,
) -> Result<Option<ImportPreview>, String> {
    let hwnd = owner(&window)?;
    let current = project_id.clone();
    store
        .run(move |state| state.active(&current).map(|_| ()))
        .await?;
    let source = tauri::async_runtime::spawn_blocking(move || {
        picker::choose_file(hwnd, "选择 Fountain 或 Final Draft 剧本")?
            .map(|path| inspected(&path))
            .transpose()
    })
    .await
    .map_err(|_| "INTERCHANGE_IO")??;
    let Some(source) = source else {
        return Ok(None);
    };
    let selections = selections.inner().clone();
    store
        .run(move |state| {
            state.active(&project_id)?;
            selections.issue_import(project_id, source).map(Some)
        })
        .await
}

#[tauri::command]
pub(crate) async fn import_screenplay_exchange(
    window: Window,
    store: State<'_, Desktop>,
    selections: State<'_, ExchangeSelections>,
    request: ImportRequest,
) -> Result<Snapshot, String> {
    owner(&window)?;
    let selections = selections.inner().clone();
    store
        .run(move |state| {
            let project = state.active(&request.project_id)?;
            selections.import(&request, |source| {
                project.import_screenplay_file(
                    &request.work_id,
                    &request.title,
                    &request.command_id,
                    source,
                )
            })
        })
        .await
}

#[tauri::command]
pub(crate) async fn preview_screenplay_exchange(
    window: Window,
    store: State<'_, Desktop>,
    selections: State<'_, ExchangeSelections>,
    request: ExportRequest,
) -> Result<ExportPreview, String> {
    owner(&window)?;
    let selections = selections.inner().clone();
    store
        .run(move |state| {
            let result = state
                .active(&request.project_id)?
                .render_screenplay_exchange(&request)?;
            selections.issue_export(request, &result)
        })
        .await
}

#[tauri::command]
pub(crate) async fn publish_screenplay_exchange(
    window: Window,
    store: State<'_, Desktop>,
    selections: State<'_, ExchangeSelections>,
    project_id: String,
    token: String,
) -> Result<Option<String>, String> {
    owner(&window)?;
    let registry = selections.inner().clone();
    let id = project_id.clone();
    let selected = token.clone();
    let early = store
        .run(move |state| {
            state.active(&id)?;
            registry.finished_export(&id, &selected)
        })
        .await?;
    if early.is_some() {
        return Ok(early);
    }
    let Some(destination) = choose(&window, "选择剧本副本的文件夹").await? else {
        return Ok(None);
    };
    let selections = selections.inner().clone();
    store
        .run(move |state| {
            let folder = FolderGuard::open(&destination)?;
            check_folder(&folder, state.profile.path())?;
            let project = state.active(&project_id)?;
            selections
                .publish(&project_id, &token, |request, digest| {
                    let rendered = project.render_screenplay_exchange(request)?;
                    let (file_name, bytes) = rendered.into_bytes(digest)?;
                    let mut payload = Some(bytes);
                    let expected_path = folder.path().join(&file_name);
                    let held = expected_path.to_str().ok_or("INTERCHANGE_IO")?.to_owned();
                    disk::publish_rendered(
                        &folder,
                        &[file_name],
                        None,
                        None,
                        &AtomicBool::new(false),
                        |_| payload.take().ok_or_else(|| "INTERCHANGE_IO".into()),
                    )?;
                    Ok(held)
                })
                .map(Some)
        })
        .await
}

#[tauri::command]
pub(crate) fn release_screenplay_exchange(
    window: Window,
    selections: State<'_, ExchangeSelections>,
    token: String,
) -> Result<(), String> {
    owner(&window)?;
    selections.release(&token)
}
