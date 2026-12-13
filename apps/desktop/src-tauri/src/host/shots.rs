use super::{Desktop, owner};
use crate::shots::{Graph, Request};
use tauri::{State, Window};

#[tauri::command]
pub(crate) async fn read_shot_list(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
) -> Result<Graph, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.shot_list(&work_id))
        .await
}

#[tauri::command]
pub(crate) async fn mutate_shot_list(
    window: Window,
    store: State<'_, Desktop>,
    request: Request,
) -> Result<Graph, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&request.project_id)?.edit_shot_list(&request))
        .await
}

#[tauri::command]
pub(crate) async fn preview_edit_exchange(
    window: Window,
    store: State<'_, Desktop>,
    request: crate::shots::exchange::Request,
) -> Result<crate::shots::exchange::Preview, String> {
    owner(&window)?;
    store
        .run(move |s| {
            Ok(s.active(&request.project_id)?
                .edit_exchange(&request)?
                .preview)
        })
        .await
}

#[tauri::command]
pub(crate) async fn publish_edit_exchange(
    window: Window,
    store: State<'_, Desktop>,
    request: crate::shots::exchange::Request,
    seal: String,
) -> Result<Option<String>, String> {
    owner(&window)?;
    if seal.len() != 64 || !seal.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f')) {
        return Err("EDIT_EXCHANGE_INVALID".into());
    }
    let id = request.project_id.clone();
    store.run(move |s| s.active(&id).map(|_| ())).await?;
    let Some(directory) = super::choose(&window, "选择剪辑时间线的导出文件夹").await?
    else {
        return Ok(None);
    };
    store
        .run(move |s| {
            let folder = crate::folder::FolderGuard::open(&directory)?;
            super::export::check_folder(&folder, s.profile.path())?;
            s.active(&request.project_id)?
                .edit_exchange(&request)?
                .publish(&folder, &seal)
                .map(Some)
        })
        .await
}

fn saved_subtitles(
    project: &crate::project::Project,
    request: &crate::shots::subtitles::Request,
) -> Result<crate::shots::subtitles::Rendered, String> {
    let graph = project.shot_list(&request.work_id)?;
    crate::shots::subtitles::render(project.id(), request, &graph)
}

#[tauri::command]
pub(crate) async fn preview_shot_subtitles(
    window: Window,
    store: State<'_, Desktop>,
    request: crate::shots::subtitles::Request,
) -> Result<crate::shots::subtitles::Preview, String> {
    owner(&window)?;
    store
        .run(move |s| Ok(saved_subtitles(s.active(&request.project_id)?, &request)?.preview))
        .await
}

#[tauri::command]
pub(crate) async fn publish_shot_subtitles(
    window: Window,
    store: State<'_, Desktop>,
    request: crate::shots::subtitles::Request,
    seal: String,
) -> Result<Option<String>, String> {
    owner(&window)?;
    if seal.len() != 64 || !seal.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f')) {
        return Err("SHOT_SUBTITLES_INVALID".into());
    }
    let (request, seal) = store
        .run(move |s| {
            saved_subtitles(s.active(&request.project_id)?, &request)?.check_seal(&seal)?;
            Ok((request, seal))
        })
        .await?;
    let Some(directory) = super::choose(&window, "选择镜头对白字幕的导出文件夹").await?
    else {
        return Ok(None);
    };
    store
        .run(move |s| {
            let folder = crate::folder::FolderGuard::open(&directory)?;
            super::export::check_folder(&folder, s.profile.path())?;
            saved_subtitles(s.active(&request.project_id)?, &request)?
                .publish(&folder, &seal)
                .map(Some)
        })
        .await
}
