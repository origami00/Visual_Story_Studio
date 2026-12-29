//! The system picker is the only source of a path. No path, file handle or
//! read token is retained by the application once the snapshot is returned.
use super::{Desktop, owner};
use crate::{
    folder::{FolderGuard, verify_regular},
    manuscript_source::{self as source, Source, UNAVAILABLE},
    picker,
};
use std::{fs::OpenOptions, os::windows::fs::OpenOptionsExt, path::Path};
use tauri::{State, Window};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};

const LOCAL: &str = "请选择本机固定 NTFS 磁盘上的普通稿件文件。不支持链接、重定向目录或离线文件。";

fn snapshot(path: &Path, profile: &Path) -> Result<Source, String> {
    let parent = FolderGuard::open(path.parent().ok_or(LOCAL)?).map_err(|_| LOCAL)?;
    source::check_directory(parent.path(), profile)?;
    verify_regular(path).map_err(|_| LOCAL)?;
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| UNAVAILABLE)?;
    // Recheck the entire path after acquiring the read handle. It excludes
    // concurrent writes/deletes, and FolderGuard pins every parent directory.
    verify_regular(path).map_err(|_| LOCAL)?;
    let length = file.metadata().map_err(|_| UNAVAILABLE)?.len();
    let data = source::read(path, length, &file)?;
    verify_regular(path).map_err(|_| LOCAL)?;
    parent.verify().map_err(|_| LOCAL)?;
    source::check_directory(parent.path(), profile)?;
    Ok(data)
}

#[tauri::command]
pub(crate) async fn choose_manuscript_source(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
) -> Result<Option<Source>, String> {
    let hwnd = owner(&window)?;
    let current = project_id.clone();
    store.run(move |s| s.active(&current).map(|_| ())).await?;
    // The modal shell loop must not hold the desktop mutex.
    let selected = tauri::async_runtime::spawn_blocking(move || {
        picker::choose_file(hwnd, "选择 TXT 或 Markdown 稿件")
    })
    .await
    .map_err(|_| UNAVAILABLE)?
    .map_err(|_| "无法打开稿件选择器。请返回写作窗口后重试。")?;
    let Some(path) = selected else {
        return Ok(None);
    };
    if owner(&window)? != hwnd {
        return Err("写作窗口已变化，请重新选择稿件。".into());
    }
    store
        .run(move |s| {
            s.active(&project_id)?;
            let data = snapshot(&path, s.profile.path())?;
            s.active(&project_id)?;
            Ok(Some(data))
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn reading_releases_the_file_and_refuses_concurrent_writers_and_hard_links() {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join(crate::APP_ID).join("bindings");
        fs::create_dir_all(&profile).unwrap();
        let input = temp.path().join("新稿.MD");
        let bytes = "　初稿\r\n尾行  ";
        fs::write(&input, bytes).unwrap();
        let result = serde_json::to_value(snapshot(&input, &profile).unwrap()).unwrap();
        assert_eq!(result["fileName"], "新稿.MD");
        assert_eq!(result["text"], bytes);
        let writer = OpenOptions::new().write(true).open(&input).unwrap();
        assert!(snapshot(&input, &profile).is_err());
        drop(writer);
        let alias = temp.path().join("别名.txt");
        fs::hard_link(&input, &alias).unwrap();
        assert!(snapshot(&alias, &profile).is_err());
        assert!(snapshot(&input, &profile).is_err());
        assert_eq!(fs::read_to_string(input).unwrap(), bytes);
    }
}
