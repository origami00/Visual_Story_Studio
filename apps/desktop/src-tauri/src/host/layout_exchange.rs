//! Main-window-only OS selection. No project or document identifier is accepted.
use super::{Desktop, choose, export::check_folder, owner};
use crate::{
    export::disk,
    folder::{FolderGuard, verify_regular},
    layout_exchange::{self as service, Confirm, Preview, Selections, Template},
    picker,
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
fn read(path: &Path) -> Result<Vec<u8>, String> {
    let parent = FolderGuard::open(path.parent().ok_or(service::INVALID)?)?;
    verify_regular(path)?;
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| "LAYOUT_EXCHANGE_IO")?;
    let meta = file.metadata().map_err(|_| "LAYOUT_EXCHANGE_IO")?;
    if !meta.is_file()
        || meta.file_attributes()
            & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DEVICE | FILE_ATTRIBUTE_OFFLINE)
            != 0
    {
        return Err(service::INVALID.into());
    }
    if meta.len() > service::LIMIT as u64 {
        return Err(service::BUDGET.into());
    }
    let mut bytes = vec![];
    file.take(service::LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "LAYOUT_EXCHANGE_IO")?;
    parent.verify()?;
    if bytes.len() > service::LIMIT {
        return Err(service::BUDGET.into());
    }
    Ok(bytes)
}
#[tauri::command]
pub(crate) async fn inspect_layout_exchange(
    window: Window,
    store: State<'_, Desktop>,
    selections: State<'_, Selections>,
) -> Result<Option<Preview>, String> {
    let hwnd = owner(&window)?;
    selections.clear_import()?;
    store.run(|_| Ok(())).await?;
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        picker::choose_file(hwnd, "选择可移植布局 JSON")?
            .map(|path| read(&path))
            .transpose()
    })
    .await
    .map_err(|_| "LAYOUT_EXCHANGE_IO")??;
    bytes.map(|bytes| selections.inspect(&bytes)).transpose()
}
#[tauri::command]
pub(crate) async fn preview_layout_exchange(
    window: Window,
    store: State<'_, Desktop>,
    selections: State<'_, Selections>,
    template: Template,
) -> Result<Preview, String> {
    owner(&window)?;
    let selections = selections.inner().clone();
    store.run(move |_| selections.prepare(template)).await
}
#[tauri::command]
pub(crate) async fn confirm_layout_exchange(
    window: Window,
    store: State<'_, Desktop>,
    selections: State<'_, Selections>,
    request: Confirm,
    name: String,
) -> Result<Template, String> {
    owner(&window)?;
    let selections = selections.inner().clone();
    store.run(move |_| selections.accept(&request, name)).await
}
#[tauri::command]
pub(crate) async fn publish_layout_exchange(
    window: Window,
    store: State<'_, Desktop>,
    selections: State<'_, Selections>,
    request: Confirm,
) -> Result<Option<String>, String> {
    owner(&window)?;
    if let Some(path) = selections.finished(&request)? {
        return Ok(Some(path));
    }
    let Some(destination) = choose(&window, "选择布局副本保存文件夹").await? else {
        return Ok(None);
    };
    let selections = selections.inner().clone();
    store
        .run(move |state| {
            let folder = FolderGuard::open(&destination)?;
            check_folder(&folder, state.profile.path())?;
            selections
                .publish(&request, |checked| {
                    let filename = format!("workspace-layout-{}.json", request.token);
                    let display = folder
                        .path()
                        .join(&filename)
                        .to_str()
                        .ok_or("LAYOUT_EXCHANGE_IO")?
                        .to_owned();
                    disk::publish_rendered(
                        &folder,
                        &[filename],
                        None,
                        None,
                        &AtomicBool::new(false),
                        |_| Ok(checked.bytes.clone()),
                    )?;
                    Ok(display)
                })
                .map(Some)
        })
        .await
}
#[tauri::command]
pub(crate) fn release_layout_exchange(
    window: Window,
    selections: State<'_, Selections>,
    token: String,
) -> Result<(), String> {
    owner(&window)?;
    selections.release(&token)
}
