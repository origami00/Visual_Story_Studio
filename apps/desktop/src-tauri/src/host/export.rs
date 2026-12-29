//! Native directory capabilities are bound to this project and this dialog.
//! The webview can choose chapter IDs and formatting but never a source text or a destination path.
use super::{Desktop, Store, choose, owner};
use crate::{
    export::{self, Preview, Publication, Receipt, Request},
    folder::FolderGuard,
    ids,
    manuscripts::Work,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tauri::{Emitter, State, Window};

const SELECT_AGAIN: &str = "导出位置或项目已变化，请重新选择文件夹。";
const AGAIN: &str = "保存内容、文件名或选项已变化，请重新预览。";

#[derive(serde::Serialize)]
pub(crate) struct Selection {
    token: String,
    path: PathBuf,
}

struct Plan {
    request: Request,
    hash: String,
    existing: Option<String>,
}

pub(super) struct Destination {
    token: String,
    project: String,
    folder: FolderGuard,
    plan: Option<Plan>,
    finished: Option<String>,
}

impl Store {
    fn export_target(&mut self, token: &str, project: &str) -> Result<&mut Destination, String> {
        let target = self
            .export
            .as_mut()
            .filter(|d| d.token == token && d.project == project)
            .ok_or(SELECT_AGAIN)?;
        target.folder.verify()?;
        Ok(target)
    }

    fn source(&mut self, request: &Request) -> Result<Work, String> {
        if request.assembly_source_hash.is_some() {
            return self.active(&request.project_id)?.export_assembly(request);
        }
        self.active(&request.project_id)?.export_work(
            &request.work_id,
            &request.document_id,
            request.revision,
            &request.chapter_ids,
        )
    }

    fn prepare_export(
        &mut self,
        request: Request,
        token: Option<String>,
    ) -> Result<Preview, String> {
        let work = self.source(&request)?;
        let Some(token) = token else {
            return export::preview(&work, &request.options, None);
        };
        let target = self.export_target(&token, &request.project_id)?;
        target.plan = None;
        let preview = export::preview(&work, &request.options, Some(&target.folder))?;
        if !preview.conflict || preview.existing_digest.is_some() {
            target.plan = Some(Plan {
                request,
                hash: preview.source_hash.clone(),
                existing: preview.existing_digest.clone(),
            });
        }
        Ok(preview)
    }
}

pub(super) fn check_folder(folder: &FolderGuard, profile: &Path) -> Result<(), String> {
    folder.verify()?;
    let path = std::fs::canonicalize(folder.path()).map_err(|_| SELECT_AGAIN)?;
    let app_dir = profile
        .ancestors()
        .find(|p| p.file_name() == Some(crate::APP_ID.as_ref()))
        .unwrap_or(profile);
    if path.starts_with(std::fs::canonicalize(app_dir).map_err(|_| SELECT_AGAIN)?) {
        return Err("请选择应用数据目录之外的导出位置。".into());
    }
    for p in path.ancestors() {
        match std::fs::symlink_metadata(p.join("project.vss-dev.json")) {
            Ok(_) => return Err("请选择项目目录之外的文件夹，避免混入项目数据。".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(_) => return Err("无法检查导出位置，请选择其他文件夹。".into()),
        }
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn choose_export_directory(
    window: Window,
    store: State<'_, Desktop>,
) -> Result<Option<Selection>, String> {
    let project = store
        .run(|s| {
            s.active
                .as_ref()
                .map(|p| p.id().to_owned())
                .ok_or_else(|| SELECT_AGAIN.into())
        })
        .await?;
    let Some(path) = choose(&window, "选择作品导出文件夹").await? else {
        return Ok(None);
    };
    store
        .run(move |s| {
            s.active(&project)?;
            let folder = FolderGuard::open(&path)?;
            check_folder(&folder, s.profile.path())?;
            if path.to_str().is_none() {
                return Err(SELECT_AGAIN.into());
            }
            let token = ids::new_id()?;
            s.export = Some(Destination {
                token: token.clone(),
                project,
                folder,
                plan: None,
                finished: None,
            });
            Ok(Some(Selection { token, path }))
        })
        .await
}

#[tauri::command]
pub(crate) async fn release_export_directory(
    window: Window,
    store: State<'_, Desktop>,
    token: String,
) -> Result<(), String> {
    owner(&window)?;
    store
        .with_lock(move |s| {
            if s.export.as_ref().is_some_and(|d| d.token == token) {
                s.export = None;
            }
            Ok(())
        })
        .await
}

#[derive(serde::Serialize)]
#[serde(untagged)]
pub(crate) enum PreviewResponse {
    Plan(Preview),
    Chapter(export::review::Page),
}

#[tauri::command]
pub(crate) async fn preview_export(
    window: Window,
    store: State<'_, Desktop>,
    request: Request,
    token: Option<String>,
    review: Option<export::review::Cursor>,
) -> Result<PreviewResponse, String> {
    owner(&window)?;
    store
        .run(move |s| {
            if let Some(cursor) = review {
                if token.is_some() {
                    return Err("核对章节无需选择目录。".into());
                }
                let work = s.source(&request)?;
                return export::review::read(&work, &request.options, cursor)
                    .map(PreviewResponse::Chapter);
            }
            s.prepare_export(request, token).map(PreviewResponse::Plan)
        })
        .await
}

#[derive(Clone)]
struct Running {
    id: String,
    cancelled: Arc<AtomicBool>,
}

// Separate from the editor mutex, so a cancellation can reach a blocking file
// operation, an SQLite read, or WebView2 while the worker holds the document.
#[derive(Clone, Default)]
pub(crate) struct Jobs(Arc<Mutex<Option<Running>>>);

pub(super) struct Job {
    registry: Jobs,
    task: Running,
}

impl Jobs {
    pub(super) fn start(&self, id: &str) -> Result<Job, String> {
        if !ids::valid_id(id) {
            return Err("导出编号无效。".into());
        }
        let mut running = self.0.lock().map_err(|_| "任务状态不可用。")?;
        if running.is_some() {
            return Err("已有作品正在导出，请稍候。".into());
        }
        let task = Running {
            id: id.into(),
            cancelled: Arc::new(AtomicBool::new(false)),
        };
        *running = Some(task.clone());
        Ok(Job {
            registry: self.clone(),
            task,
        })
    }
    fn cancel(&self, id: &str) -> bool {
        let running = self.0.lock().unwrap_or_else(|e| e.into_inner());
        running.as_ref().is_some_and(|job| {
            if id != job.id {
                return false;
            }
            job.cancelled.store(true, Ordering::Release);
            true
        })
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let mut running = self.registry.0.lock().unwrap_or_else(|e| e.into_inner());
        if running
            .as_ref()
            .is_some_and(|job| Arc::ptr_eq(&job.cancelled, &self.task.cancelled))
        {
            *running = None;
        }
    }
}

#[tauri::command]
pub(crate) fn cancel_export(
    window: Window,
    jobs: State<'_, Jobs>,
    job_id: String,
) -> Result<bool, String> {
    owner(&window)?;
    Ok(jobs.cancel(&job_id))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Write {
    request: Request,
    token: String,
    source_hash: String,
    replace_digest: Option<String>,
    job_id: String,
}

#[tauri::command]
pub(crate) async fn write_export(
    window: Window,
    store: State<'_, Desktop>,
    jobs: State<'_, Jobs>,
    input: Write,
) -> Result<Receipt, String> {
    owner(&window)?;
    let Write {
        request,
        token,
        source_hash,
        replace_digest,
        job_id,
    } = input;
    let job = jobs.start(&job_id)?;
    store
        .run(move |s| {
            let job = job;
            let progress = |completed: usize, total: usize, message: &str| {
                let _ = window.emit_to(
                    window.label(),
                    "vss:export-progress",
                    serde_json::json!({
                        "jobId":job_id,"completed":completed,"total":total,"message":message
                    }),
                );
            };
            progress(0, request.chapter_ids.len() + 2, "正在核对已保存的正文");
            let target = s.export_target(&token, &request.project_id)?;
            let plan = target.plan.take().ok_or(AGAIN)?;
            if plan.request != request
                || plan.hash != source_hash
                || plan.existing != replace_digest
            {
                return Err(AGAIN.into());
            }
            let work = s.source(&request)?;
            let profile = s.profile.path().to_owned();
            let target = s.export_target(&token, &request.project_id)?;
            check_folder(&target.folder, &profile)?;
            let publication = Publication {
                window: &window,
                job_id: &job_id,
                folder: &target.folder,
                cancelled: &job.task.cancelled,
                expected: &source_hash,
                replace_digest: replace_digest.as_deref(),
            };
            let receipt = publication.write(&work, &request.options, progress)?;
            target.finished = Some(job_id);
            Ok(receipt)
        })
        .await
}

#[tauri::command]
pub(crate) async fn reveal_export(
    window: Window,
    store: State<'_, Desktop>,
    job_id: String,
) -> Result<(), String> {
    use windows::{
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
        core::{HSTRING, PCWSTR, w},
    };
    owner(&window)?;
    store
        .run(move |s| {
            let target = s
                .export
                .as_ref()
                .filter(|t| t.finished.as_deref() == Some(&job_id))
                .ok_or(SELECT_AGAIN)?;
            target.folder.verify()?;
            let directory = HSTRING::from(target.folder.path().as_os_str());
            // SAFETY: only a pinned local directory from our OS picker is passed
            // to Explorer, never an executable, link, parameter or frontend path.
            let result = unsafe {
                ShellExecuteW(
                    None,
                    w!("explore"),
                    &directory,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                )
            };
            if result.0 as isize <= 32 {
                return Err("已完成导出，但无法打开文件夹。请按显示的路径查找。".into());
            }
            Ok(())
        })
        .await
}

impl Job {
    pub(super) fn cancelled(&self) -> &AtomicBool {
        &self.task.cancelled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_current_job_can_cancel_and_finish() {
        let jobs = Jobs::default();
        let key = ids::new_id().unwrap();
        assert!(jobs.start("x").is_err());
        let first = jobs.start(&key).unwrap();
        assert!(jobs.start(&ids::new_id().unwrap()).is_err());
        assert!(!jobs.cancel(&ids::new_id().unwrap()));
        assert!(!first.task.cancelled.load(Ordering::Acquire));
        assert!(jobs.cancel(&key));
        assert!(first.task.cancelled.load(Ordering::Acquire));
        drop(first);
        assert!(!jobs.cancel(&key));
        assert!(jobs.start(&ids::new_id().unwrap()).is_ok());
    }

    #[test]
    fn selection_cannot_write_inside_projects_or_profile_data() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("试写");
        let child = root.join("data");
        let profile = temp.path().join("bindings");
        let output = temp.path().join("交稿");
        for dir in [&child, &profile, &output] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(root.join("project.vss-dev.json"), b"").unwrap();
        for dir in [&root, &child, &profile] {
            assert!(check_folder(&FolderGuard::open(dir).unwrap(), &profile).is_err());
        }
        assert!(check_folder(&FolderGuard::open(&output).unwrap(), &profile).is_ok());
    }
}
