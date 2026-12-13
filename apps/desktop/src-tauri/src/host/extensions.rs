use super::{Desktop, owner};
use crate::{
    extensions::{ChangeRequest, Manifest, Preview, RunRequest, Settings, Summary, regular_handle},
    folder::{FolderGuard, verify_regular},
    ids, picker,
};
use serde::Serialize;
use std::{
    fs::OpenOptions,
    io::Read,
    os::windows::fs::OpenOptionsExt,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{State, Window};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};

const MANIFEST_BYTES: u64 = 64 * 1024;
const TOKEN_LIFETIME: Duration = Duration::from_secs(5 * 60);

#[derive(Clone)]
struct Pending {
    id: String,
    inspected: Instant,
    manifest: Manifest,
}

#[derive(Clone, Default)]
pub(crate) struct SelectionState(Arc<Mutex<Option<Pending>>>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Selection {
    selection: String,
    file_name: String,
    manifest: Manifest,
    manifest_sha256: String,
}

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
        .run(move |_app| {
            let id = ids::new_id()?;
            let manifest_sha256 = manifest.digest()?;
            let pending = Pending {
                id: id.clone(),
                inspected: Instant::now(),
                manifest: manifest.clone(),
            };
            *authority.0.lock().map_err(|_| "EXTENSION_BUSY")? = Some(pending);
            Ok(Some(Selection {
                selection: id,
                file_name,
                manifest,
                manifest_sha256,
            }))
        })
        .await
}

#[tauri::command]
pub(crate) async fn extension_release(
    window: Window,
    selection: State<'_, SelectionState>,
    token: String,
) -> Result<(), String> {
    owner(&window)?;
    let mut pending = selection.inner().0.lock().map_err(|_| "EXTENSION_BUSY")?;
    if pending.as_ref().is_some_and(|entry| entry.id == token) {
        pending.take();
    }
    Ok(())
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
            let pending = authority.0.lock().map_err(|_| "EXTENSION_BUSY")?;
            let manifest = pending
                .as_ref()
                .filter(|entry| entry.id == token && entry.inspected.elapsed() < TOKEN_LIFETIME)
                .ok_or("EXTENSION_SELECTION_EXPIRED")?;
            if manifest.manifest.digest()? != manifest_sha256 {
                return Err("EXTENSION_CONFLICT".into());
            }
            Settings::open(&app.profile)?.install(
                expected_revision,
                &command_id,
                manifest.manifest.clone(),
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
