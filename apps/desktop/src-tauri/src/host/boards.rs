use super::{Desktop, owner};
use crate::boards::{Graph, Request};
use tauri::{State, Window};

#[tauri::command]
pub(crate) async fn read_visual_boards(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
    reference_board_id: Option<String>,
) -> Result<Graph, String> {
    owner(&window)?;
    store
        .run(move |s| {
            s.active(&project_id)?
                .visual_boards(&work_id, reference_board_id.as_deref())
        })
        .await
}

#[tauri::command]
pub(crate) async fn save_visual_board(
    window: Window,
    store: State<'_, Desktop>,
    request: Request,
) -> Result<Graph, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&request.project_id)?.save_visual_board(&request))
        .await
}

#[tauri::command]
pub(crate) async fn preview_board_handoff(
    window: Window,
    store: State<'_, Desktop>,
    request: crate::boards::handoff::Request,
) -> Result<crate::boards::handoff::Preview, String> {
    owner(&window)?;
    store
        .run(move |s| {
            Ok(s.active(&request.project_id)?
                .board_handoff(&request)?
                .preview)
        })
        .await
}

#[tauri::command]
pub(crate) async fn publish_board_handoff(
    window: Window,
    store: State<'_, Desktop>,
    request: crate::boards::handoff::Request,
    seal: String,
) -> Result<Option<String>, String> {
    owner(&window)?;
    if seal.len() != 64 || !seal.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f')) {
        return Err("BOARD_HANDOFF_INVALID".into());
    }
    let project_id = request.project_id.clone();
    store
        .run(move |s| s.active(&project_id).map(|_| ()))
        .await?;
    let Some(path) = super::choose(&window, "选择图文分镜单的交付文件夹").await?
    else {
        return Ok(None);
    };
    store
        .run(move |s| {
            let folder = crate::folder::FolderGuard::open(&path)?;
            super::export::check_folder(&folder, s.profile.path())?;
            let output = s.active(&request.project_id)?.board_handoff(&request)?;
            output.publish(&folder, &seal).map(Some)
        })
        .await
}
