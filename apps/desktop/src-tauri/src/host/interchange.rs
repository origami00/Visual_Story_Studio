use super::{Desktop, choose, export::check_folder, owner};
use crate::{
    export::disk,
    folder::{FolderGuard, verify_regular},
    ids,
    interchange::{self, ExportPreview, ExportRequest, ImportPreview, Parsed},
    picker,
    screenplay::Snapshot,
};
use serde::Deserialize;
use std::{
    fs::OpenOptions,
    io::Read,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
    sync::{Arc, Mutex, atomic::AtomicBool},
    time::{Duration, Instant},
};
use tauri::{State, Window};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
};

const EXPIRED: &str = "INTERCHANGE_PREVIEW_EXPIRED";
const CHANGED: &str = "INTERCHANGE_CHANGED";
const BUSY: &str = "INTERCHANGE_BUSY";
const LIFETIME: Duration = Duration::from_secs(10 * 60);

struct ImportGrant {
    token: String,
    project_id: String,
    expires: Instant,
    source: Parsed,
}

struct ExportGrant {
    token: String,
    expires: Instant,
    request: ExportRequest,
    digest: String,
    finished: Option<String>,
}

#[derive(Default)]
struct Grants {
    import: Option<ImportGrant>,
    export: Option<ExportGrant>,
}

#[derive(Default, Clone)]
pub(crate) struct ExchangeSelections(Arc<Mutex<Grants>>);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ImportRequest {
    project_id: String,
    work_id: String,
    token: String,
    source_sha256: String,
    title: String,
    command_id: String,
}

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
            let token = ids::new_id()?;
            let preview = source.preview(token.clone());
            selections.0.lock().map_err(|_| BUSY)?.import = Some(ImportGrant {
                token,
                project_id,
                expires: Instant::now() + LIFETIME,
                source,
            });
            Ok(Some(preview))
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
            let grants = selections.0.lock().map_err(|_| BUSY)?;
            let grant = grants
                .import
                .as_ref()
                .filter(|entry| {
                    entry.token == request.token
                        && entry.project_id == request.project_id
                        && Instant::now() < entry.expires
                })
                .ok_or(EXPIRED)?;
            if grant.source.source.sha256 != request.source_sha256 {
                return Err(CHANGED.into());
            }
            project.import_screenplay_file(
                &request.work_id,
                &request.title,
                &request.command_id,
                &grant.source,
            )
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
            let token = ids::new_id()?;
            let preview = result.preview(token.clone());
            selections.0.lock().map_err(|_| BUSY)?.export = Some(ExportGrant {
                token,
                expires: Instant::now() + LIFETIME,
                request,
                digest: preview.source_sha256.clone(),
                finished: None,
            });
            Ok(preview)
        })
        .await
}

impl Grants {
    fn export(&mut self, project_id: &str, token: &str) -> Result<&mut ExportGrant, String> {
        self.export
            .as_mut()
            .filter(|grant| {
                grant.token == token
                    && grant.request.project_id == project_id
                    && Instant::now() < grant.expires
            })
            .ok_or_else(|| EXPIRED.into())
    }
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
            let mut grants = registry.0.lock().map_err(|_| BUSY)?;
            Ok(grants.export(&id, &selected)?.finished.clone())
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
            let mut grants = selections.0.lock().map_err(|_| BUSY)?;
            let grant = grants.export(&project_id, &token)?;
            if let Some(path) = &grant.finished {
                return Ok(Some(path.clone()));
            }
            let rendered = state
                .active(&project_id)?
                .render_screenplay_exchange(&grant.request)?;
            let (file_name, bytes) = rendered.into_bytes(&grant.digest)?;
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
            grant.finished = Some(held.clone());
            Ok(Some(held))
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
    let mut grants = selections.inner().0.lock().map_err(|_| BUSY)?;
    if grants
        .import
        .as_ref()
        .is_some_and(|grant| grant.token == token)
    {
        grants.import = None;
    }
    if grants
        .export
        .as_ref()
        .is_some_and(|grant| grant.token == token)
    {
        grants.export = None;
    }
    Ok(())
}
