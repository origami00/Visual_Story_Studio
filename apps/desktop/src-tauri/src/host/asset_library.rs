use super::{Desktop, choose, export::check_folder, owner};
use crate::{
    asset_library::{Graph, ImportRequest, Preview, Request, Selected},
    ids, picker,
};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{State, Window};

const UNAVAILABLE: &str = "素材文件选择已失效，请重新选择。";

struct Grant {
    project: String,
    source: Arc<Selected>,
    created: Instant,
}

#[derive(Clone, Default)]
pub(crate) struct AssetSelections(Arc<Mutex<BTreeMap<String, Grant>>>);

#[derive(Serialize)]
pub(crate) struct Picked {
    token: String,
    name: String,
    size: u64,
}

impl AssetSelections {
    fn insert(&self, project: String, source: Selected) -> Result<Picked, String> {
        let mut entries = self.0.lock().map_err(|_| UNAVAILABLE)?;
        entries.retain(|_, item| item.created.elapsed() < Duration::from_secs(1800));
        if entries.len() >= 16 {
            return Err("素材文件选择过多，请先取消未提交的选择。".into());
        }
        let token = ids::new_id()?;
        let response = Picked {
            token: token.clone(),
            name: source.name.clone(),
            size: source.size,
        };
        entries.insert(
            token,
            Grant {
                project,
                source: Arc::new(source),
                created: Instant::now(),
            },
        );
        Ok(response)
    }

    fn get(&self, token: &str, project: &str) -> Result<Arc<Selected>, String> {
        let mut entries = self.0.lock().map_err(|_| UNAVAILABLE)?;
        entries.retain(|_, item| item.created.elapsed() < Duration::from_secs(1800));
        entries
            .get(token)
            .filter(|item| item.project == project)
            .map(|item| Arc::clone(&item.source))
            .ok_or_else(|| UNAVAILABLE.into())
    }
}

#[tauri::command]
pub(crate) async fn read_asset_library(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
) -> Result<Graph, String> {
    owner(&window)?;
    store
        .run(move |state| state.active(&project_id)?.read_asset_library())
        .await
}

#[tauri::command]
pub(crate) async fn pick_asset_file(
    window: Window,
    store: State<'_, Desktop>,
    selections: State<'_, AssetSelections>,
    project_id: String,
) -> Result<Option<Picked>, String> {
    let hwnd = owner(&window)?;
    let id = project_id.clone();
    store
        .run(move |state| state.active(&id).map(|_| ()))
        .await?;
    let Some(source) = tauri::async_runtime::spawn_blocking(move || {
        picker::choose_file(hwnd, "选择素材文件")?
            .map(Selected::open)
            .transpose()
    })
    .await
    .map_err(|_| UNAVAILABLE)??
    else {
        return Ok(None);
    };
    let selections = selections.inner().clone();
    store
        .run(move |state| {
            state.active(&project_id)?;
            selections.insert(project_id, source).map(Some)
        })
        .await
}

#[tauri::command]
pub(crate) fn release_asset_file(
    window: Window,
    selections: State<'_, AssetSelections>,
    token: String,
) -> Result<(), String> {
    owner(&window)?;
    selections.0.lock().map_err(|_| UNAVAILABLE)?.remove(&token);
    Ok(())
}

#[tauri::command]
pub(crate) async fn import_asset(
    window: Window,
    store: State<'_, Desktop>,
    selections: State<'_, AssetSelections>,
    request: ImportRequest,
) -> Result<Graph, String> {
    owner(&window)?;
    let selections = selections.inner().clone();
    store
        .run(move |state| {
            let project = state.active(&request.project_id)?;
            let source = selections.get(&request.token, &request.project_id)?;
            project.import_asset(&request, &source)
        })
        .await
}

#[tauri::command]
pub(crate) async fn asset_link_targets(
    window: Window,
    store: State<'_, Desktop>,
    request: crate::asset_library::TargetQuery,
) -> Result<crate::asset_library::TargetMatches, String> {
    owner(&window)?;
    store
        .run(move |state| {
            state
                .active(&request.project_id)?
                .asset_link_targets(&request)
        })
        .await
}

#[tauri::command]
pub(crate) async fn mutate_asset_library(
    window: Window,
    store: State<'_, Desktop>,
    request: Request,
) -> Result<Graph, String> {
    owner(&window)?;
    store
        .run(move |state| {
            state
                .active(&request.project_id)?
                .mutate_asset_library(&request)
        })
        .await
}

#[tauri::command]
pub(crate) async fn restore_asset_file(
    window: Window,
    store: State<'_, Desktop>,
    selections: State<'_, AssetSelections>,
    request: crate::asset_library::restore::Request,
) -> Result<Graph, String> {
    owner(&window)?;
    let selections = selections.inner().clone();
    store
        .run(move |state| {
            let project = state.active(&request.project_id)?;
            let source = selections.get(&request.token, &request.project_id)?;
            project.restore_asset_file(&request, &source)
        })
        .await
}

#[tauri::command]
pub(crate) async fn preview_asset_image(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    asset_id: String,
    version_id: Option<String>,
) -> Result<Preview, String> {
    owner(&window)?;
    store
        .run(move |state| {
            state
                .active(&project_id)?
                .preview_asset_image(&asset_id, version_id.as_deref())
        })
        .await
}

#[tauri::command]
pub(crate) async fn preview_asset_playback(
    window: Window,
    store: State<'_, Desktop>,
    request: crate::asset_library::PlaybackRequest,
) -> Result<crate::asset_library::PlaybackPreview, String> {
    owner(&window)?;
    store
        .run(move |state| {
            state
                .active(&request.project_id)?
                .preview_asset_playback(&request)
        })
        .await
}

#[tauri::command]
pub(crate) async fn copy_asset_attachment(
    window: Window,
    store: State<'_, Desktop>,
    request: crate::asset_library::PlaybackRequest,
) -> Result<Option<crate::asset_library::AttachmentReceipt>, String> {
    owner(&window)?;
    let request = store
        .run(move |state| {
            state
                .active(&request.project_id)?
                .authorize_asset_attachment(&request)?;
            Ok(request)
        })
        .await?;
    let Some(destination) = choose(&window, "选择附件副本的文件夹").await? else {
        return Ok(None);
    };
    store
        .run(move |state| {
            let folder = crate::folder::FolderGuard::open(&destination)?;
            check_folder(&folder, state.profile.path())?;
            state
                .active(&request.project_id)?
                .copy_asset_attachment(&request, &folder)
                .map(Some)
        })
        .await
}

#[tauri::command]
pub(crate) async fn list_asset_recovery_candidates(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
) -> Result<crate::asset_library::RecoveryList, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.asset_recovery_candidates())
        .await
}
#[tauri::command]
pub(crate) async fn select_asset_recovery_candidate(
    window: Window,
    store: State<'_, Desktop>,
    selections: State<'_, AssetSelections>,
    project_id: String,
    key: String,
) -> Result<Picked, String> {
    owner(&window)?;
    let selections = selections.inner().clone();
    store
        .run(move |s| {
            let source = s.active(&project_id)?.select_recoverable_asset(&key)?;
            selections.insert(project_id, source)
        })
        .await
}
