use super::{Desktop, owner};
use crate::{
    extensions::{
        ChangeRequest, Manifest, Preview, RunRequest, Selection, SelectionState, Settings, Summary,
        regular_handle,
    },
    folder::{FolderGuard, verify_regular},
    picker,
};
use std::{fs::OpenOptions, io::Read, os::windows::fs::OpenOptionsExt, path::Path};
use tauri::{State, Window};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};

const MANIFEST_BYTES: u64 = 64 * 1024;
fn inspect_file(path: &Path) -> Result<(String, Manifest), String> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("EXTENSION_INVALID")?;
    if !file_name
        .to_ascii_lowercase()
        .ends_with(".vss-extension.json")
    {
        return Err("EXTENSION_INVALID".into());
    }
    let parent = FolderGuard::open(path.parent().ok_or("EXTENSION_INVALID")?)?;
    verify_regular(path)?;
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| "EXTENSION_STORAGE_UNAVAILABLE")?;
    if !regular_handle(&file.metadata().map_err(|_| "EXTENSION_INVALID")?) {
        return Err("EXTENSION_INVALID".into());
    }
    let mut bytes = Vec::new();
    file.take(MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "EXTENSION_INVALID")?;
    parent.verify()?;
    Ok((file_name.into(), Manifest::parse(&bytes)?))
}

#[tauri::command]
pub(crate) async fn extension_list(store: State<'_, Desktop>) -> Result<Summary, String> {
    store.run(|app| Settings::open(&app.profile)?.list()).await
}

#[tauri::command]
pub(crate) async fn extension_inspect(
    window: Window,
    selection: State<'_, SelectionState>,
    store: State<'_, Desktop>,
) -> Result<Option<Selection>, String> {
    let hwnd = owner(&window)?;
    let authority = selection.inner().clone();
    let file = tauri::async_runtime::spawn_blocking(move || {
        picker::choose_file(hwnd, "选择 VSS 扩展声明")?
            .map(|path| inspect_file(&path))
            .transpose()
    })
    .await
    .map_err(|_| "EXTENSION_STORAGE_UNAVAILABLE")??;
    let Some((file_name, manifest)) = file else {
        return Ok(None);
    };
    store
        .run(move |_app| authority.issue(file_name, manifest).map(Some))
        .await
}

#[tauri::command]
pub(crate) async fn extension_release(
    window: Window,
    selection: State<'_, SelectionState>,
    token: String,
) -> Result<(), String> {
    owner(&window)?;
    selection.release(&token)
}

#[tauri::command]
pub(crate) async fn extension_install(
    window: Window,
    selection: State<'_, SelectionState>,
    store: State<'_, Desktop>,
    token: String,
    manifest_sha256: String,
    expected_revision: i64,
    command_id: String,
) -> Result<Summary, String> {
    owner(&window)?;
    let authority = selection.inner().clone();
    store
        .run(move |app| {
            authority.install(
                &Settings::open(&app.profile)?,
                &token,
                &manifest_sha256,
                expected_revision,
                &command_id,
            )
        })
        .await
}

#[tauri::command]
pub(crate) async fn extension_change(
    window: Window,
    store: State<'_, Desktop>,
    request: ChangeRequest,
) -> Result<Summary, String> {
    owner(&window)?;
    store
        .run(move |app| Settings::open(&app.profile)?.change(request))
        .await
}

#[tauri::command]
pub(crate) async fn extension_preview(
    window: Window,
    store: State<'_, Desktop>,
    request: RunRequest,
) -> Result<Preview, String> {
    owner(&window)?;
    store
        .run(move |app| {
            let permissions = Settings::open(&app.profile)?;
            let project = app.active(&request.project_id)?;
            permissions.run(&request, |manifest| {
                project.extension_preview(manifest, &request)
            })
        })
        .await
}
