pub(crate) mod asset_library;
pub(crate) mod atlas;
pub(crate) mod backup;
pub(crate) mod boards;
pub(crate) mod character_arcs;
pub(crate) mod characters;
pub(crate) mod curves;
pub(crate) mod diagnostics;
pub(crate) mod events;
pub(crate) mod export;
pub(crate) mod extensions;
pub(crate) mod history;
pub(crate) mod history_pack;
pub(crate) mod interchange;
pub(crate) mod layout_exchange;
pub(crate) mod management;
pub(crate) mod manuscript_source;
pub(crate) mod maps;
pub(crate) mod narrative_diagnostics;
pub(crate) mod node_screenplays;
pub(crate) mod presentations;
pub(crate) mod project_search;
pub(crate) mod project_workspaces;
pub(crate) mod prompt_tasks;
pub(crate) mod shots;
pub(crate) mod structure;
pub(crate) mod timelines;
pub(crate) mod work_relations;
pub(crate) mod workspace_windows;
pub(crate) mod worldbook;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use crate::{
    binding::Binding,
    copy_text,
    folder::FolderGuard,
    ids,
    manuscripts::Work,
    picker,
    project::{Project, ProjectView, Summary},
};
use tauri::{Manager, State, Window};

pub struct Store {
    profile: FolderGuard,
    pending: Option<(String, FolderGuard)>,
    active: Option<Project>,
    upgrade: Option<management::Upgrade>,
    export: Option<export::Destination>,
}

#[derive(Clone)]
pub struct Desktop(Arc<Mutex<Store>>);

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    selection: String,
    name: String,
    path: PathBuf,
}

impl Desktop {
    pub fn new(profile: &Path) -> Result<Self, String> {
        let profile = FolderGuard::open(profile)?;
        Ok(Self(Arc::new(Mutex::new(Store {
            profile,
            pending: None,
            active: None,
            upgrade: None,
            export: None,
        }))))
    }

    async fn run<T: Send + 'static>(
        &self,
        action: impl FnOnce(&mut Store) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        self.with_lock(move |store| {
            store.profile.verify()?;
            action(store)
        })
        .await
    }

    // Closing or cancelling must still release the lock after profile failure.
    async fn with_lock<T: Send + 'static>(
        &self,
        action: impl FnOnce(&mut Store) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let state = Arc::clone(&self.0);
        tauri::async_runtime::spawn_blocking(move || {
            let mut store = state
                .lock()
                .map_err(|_| "工作区已停止响应，请先另存草稿。")?;
            action(&mut store)
        })
        .await
        .map_err(|_| "本机操作未能完成。")?
    }
}

impl Store {
    fn require_idle(&self) -> Result<(), String> {
        if self.active.is_some() {
            return Err("请先保存并关闭当前项目。".into());
        }
        Ok(())
    }

    fn active(&mut self, id: &str) -> Result<&mut Project, String> {
        let selected = self
            .active
            .as_mut()
            .filter(|project| project.id() == id)
            .ok_or("当前项目已变化，请保留草稿并重新打开原项目。")?;
        selected.authorize(self.profile.path())?;
        Ok(selected)
    }

    fn install(&mut self, project: Project) -> Result<ProjectView, String> {
        let view = project.view()?;
        self.upgrade = None;
        self.export = None;
        self.active = Some(project);
        self.pending = None;
        Ok(view)
    }

    fn choose(&mut self, path: PathBuf) -> Result<Choice, String> {
        self.require_idle()?;
        let folder = FolderGuard::open(&path)?;
        if path.parent().is_none()
            || fs::read_dir(&path)
                .map_err(|_| "无法读取该项目位置。")?
                .next()
                .is_some()
        {
            return Err("这个文件夹不是空的。请新建一个空文件夹，或改用“打开项目”。".into());
        }
        let name = path
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or_default()
            .into();
        let selection = ids::new_id()?;
        self.pending = Some((selection.clone(), folder));
        Ok(Choice {
            selection,
            name,
            path,
        })
    }

    fn create(&mut self, name: &str, key: &str) -> Result<ProjectView, String> {
        self.require_idle()?;
        let name = ids::title(name)?;
        if !self.pending.as_ref().is_some_and(|v| v.0 == key) {
            return Err("请选择项目的保存位置。".into());
        }
        let (_, folder) = self.pending.take().unwrap();
        let project = Project::create(self.profile.path(), folder, &name)?;
        self.install(project)
    }

    fn open(&mut self, selected: &Path, id: Option<&str>) -> Result<ProjectView, String> {
        self.require_idle()?;
        let project = Project::open(self.profile.path(), FolderGuard::open(selected)?, id)?;
        self.install(project)
    }
}

fn owner(window: &Window) -> Result<isize, String> {
    if window.label() != "main" {
        return Err("此窗口无法选择项目。".into());
    }
    window
        .hwnd()
        .map(|h| h.0 as isize)
        .map_err(|_| "无法连接到当前窗口。".to_string())
}

// The OS picker runs outside the webview thread and never shares the store
// mutex with its modal loop. Only the native dialog can produce a directory.
async fn choose(window: &Window, title: &'static str) -> Result<Option<PathBuf>, String> {
    let hwnd = owner(window)?;
    tauri::async_runtime::spawn_blocking(move || picker::choose_directory(hwnd, title))
        .await
        .map_err(|_| "目录选择器未响应。")?
}

#[tauri::command]
pub async fn list_projects(store: State<'_, Desktop>) -> Result<Vec<Summary>, String> {
    store
        .run(|s| {
            Ok(Binding::list(s.profile.path())?
                .iter()
                .map(Summary::from)
                .collect())
        })
        .await
}

#[tauri::command]
pub async fn select_directory(
    window: Window,
    store: State<'_, Desktop>,
) -> Result<Option<Choice>, String> {
    let Some(path) = choose(&window, "选择空项目文件夹").await? else {
        return Ok(None);
    };
    store.run(move |s| s.choose(path).map(Some)).await
}

#[tauri::command]
pub async fn release_directory(store: State<'_, Desktop>, selection: String) -> Result<(), String> {
    store
        .with_lock(move |s| {
            if s.pending.as_ref().is_some_and(|v| v.0 == selection) {
                s.pending = None;
            }
            Ok(())
        })
        .await
}

#[tauri::command]
pub async fn create_project(
    store: State<'_, Desktop>,
    search: State<'_, crate::project_search::runtime::SearchState>,
    name: String,
    selection: String,
) -> Result<ProjectView, String> {
    search.clear()?;
    let state = search.inner().clone();
    store
        .run(move |s| {
            let result = s.create(&name, &selection);
            state.clear()?;
            result
        })
        .await
}

#[tauri::command]
pub async fn open_project(
    window: Window,
    store: State<'_, Desktop>,
    search: State<'_, crate::project_search::runtime::SearchState>,
) -> Result<Option<ProjectView>, String> {
    let Some(path) = choose(&window, "打开 vss 项目文件夹").await? else {
        return Ok(None);
    };
    search.clear()?;
    let state = search.inner().clone();
    store
        .run(move |s| {
            let result = s.open(&path, None).map(Some);
            state.clear()?;
            result
        })
        .await
}

#[tauri::command]
pub async fn open_recent(
    window: Window,
    store: State<'_, Desktop>,
    search: State<'_, crate::project_search::runtime::SearchState>,
    id: String,
) -> Result<ProjectView, String> {
    owner(&window)?;
    search.clear()?;
    let state = search.inner().clone();
    store
        .run(move |s| {
            let binding = Binding::read(s.profile.path(), &id)?;
            let result = s.open(&binding.path, Some(&id));
            state.clear()?;
            result
        })
        .await
}

#[tauri::command]
pub async fn close_project(
    window: Window,
    store: State<'_, Desktop>,
    windows: State<'_, workspace_windows::WorkspaceWindows>,
    search: State<'_, crate::project_search::runtime::SearchState>,
    project_id: String,
) -> Result<(), String> {
    owner(&window)?;
    search.clear()?;
    let state = search.inner().clone();
    let windows = windows.inner().clone();
    let app = window.app_handle().clone();
    let detached = store
        .with_lock(move |s| {
            if !s.active.as_ref().is_some_and(|p| p.id() == project_id) {
                return Err("当前项目已变化。".into());
            }
            let detached = windows.detach_project(&project_id);
            s.active = None;
            s.export = None;
            state.clear()?;
            Ok(detached)
        })
        .await?;
    workspace_windows::close_detached(&app, &detached);
    Ok(())
}

#[tauri::command]
pub async fn create_work(
    store: State<'_, Desktop>,
    project_id: String,
    name: String,
    command_id: String,
) -> Result<Work, String> {
    store
        .run(move |s| s.active(&project_id)?.create_work(&name, &command_id))
        .await
}

#[tauri::command]
pub async fn import_manuscript(
    store: State<'_, Desktop>,
    project_id: String,
    request: crate::save::ImportManuscript,
) -> Result<Work, String> {
    store
        .run(move |s| s.active(&project_id)?.import_manuscript(&request))
        .await
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditRequest {
    project_id: String,
    document_id: String,
    chapter_id: Option<String>,
    expected_revision: i64,
    text: String,
    command_id: String,
}

#[tauri::command]
pub async fn save_document(store: State<'_, Desktop>, request: EditRequest) -> Result<i64, String> {
    store
        .run(move |s| {
            save_current(
                s.active(&request.project_id)?,
                &request.document_id,
                request.chapter_id.as_deref(),
                request.expected_revision,
                &request.text,
                &request.command_id,
            )
        })
        .await
}

#[tauri::command]
pub async fn check_document_save(
    store: State<'_, Desktop>,
    request: EditRequest,
    previous: String,
) -> Result<bool, String> {
    store
        .run(move |s| {
            s.active(&request.project_id)?.check_save(
                &request.document_id,
                request.chapter_id.as_deref(),
                request.expected_revision,
                &request.text,
                &request.command_id,
                &previous,
            )
        })
        .await
}

#[tauri::command]
pub async fn edit_chapters(
    store: State<'_, Desktop>,
    project_id: String,
    document_id: String,
    expected_revision: i64,
    chapter_id: String,
    action: crate::chapters::ChapterAction,
    command_id: String,
) -> Result<crate::chapters::ChapterResult, String> {
    store
        .run(move |s| {
            s.active(&project_id)?.edit_chapters(
                &document_id,
                expected_revision,
                &chapter_id,
                &action,
                &command_id,
            )
        })
        .await
}

// The active native binding supplies permission and actor identity. Webview
// hashes/counts are confirmation evidence; the transaction checks the raw text.
#[tauri::command]
pub async fn replace_chapters(
    store: State<'_, Desktop>,
    project_id: String,
    request: crate::project::replace::ReplaceRequest,
) -> Result<Work, String> {
    store
        .run(move |s| s.active(&project_id)?.replace_chapters(&request))
        .await
}

#[tauri::command]
pub async fn writing_activity(
    store: State<'_, Desktop>,
    request: crate::writing_activity::ActivityQuery,
) -> Result<crate::writing_activity::ActivityReport, String> {
    store
        .run(move |s| {
            s.active(&request.project_id.clone())?
                .writing_activity(request)
        })
        .await
}

#[tauri::command]
pub async fn list_annotations(
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
    document_id: String,
    expected_revision: i64,
) -> Result<Vec<crate::annotations::Annotation>, String> {
    store
        .run(move |s| {
            s.active(&project_id)?
                .list_annotations(crate::annotations::Scope {
                    work_id,
                    document_id,
                    expected_revision,
                })
        })
        .await
}
#[tauri::command]
pub async fn change_annotation(
    store: State<'_, Desktop>,
    project_id: String,
    request: crate::annotations::ChangeRequest,
) -> Result<crate::annotations::Version, String> {
    store
        .run(move |s| s.active(&project_id)?.change_annotation(request))
        .await
}

// A replay acknowledges the original command, even if later edits have replaced
// its result. Only tell the editor "saved" when the current draft still matches.
fn save_current(
    project: &mut Project,
    document: &str,
    chapter: Option<&str>,
    expected_revision: i64,
    text: &str,
    command: &str,
) -> Result<i64, String> {
    let saved = match chapter {
        Some(id) => project.save_chapter(document, id, expected_revision, text, command)?,
        None => project.save_text(document, expected_revision, text, command)?,
    };
    let current = project
        .current_work(document)
        .map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
    if current.revision != saved || crate::save::selected(&current, chapter)?.text != text {
        return Err("REVISION_CONFLICT".into());
    }
    Ok(saved)
}

#[tauri::command]
pub async fn export_draft(
    window: Window,
    title: String,
    text: String,
) -> Result<Option<String>, String> {
    // Always available, even if the original drive or profile has failed.
    let Some(path) = choose(&window, "选择正文副本保存位置").await? else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || {
        copy_text::save_copy(&path, &title, &text).map(Some)
    })
    .await
    .map_err(|_| "未能导出正文副本，请保留当前输入。")?
}

#[tauri::command]
pub fn request_exit(window: Window) -> Result<(), String> {
    window
        .close()
        .map_err(|_| "请通过窗口关闭按钮退出。".to_string())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn stale_receipt_cannot_mark_the_editor_saved() {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("bindings");
        let root = temp.path().join("试写");
        fs::create_dir(&profile).unwrap();
        fs::create_dir(&root).unwrap();
        let mut project =
            Project::create(&profile, FolderGuard::open(&root).unwrap(), "合成项目").unwrap();
        let command = || ids::new_id().unwrap();
        let work = project.create_work("试写", &command()).unwrap();
        let doc = &work.document_id;
        let first = command();
        let replay = |p: &mut Project| save_current(p, doc, None, 1, "旧稿", &first);
        assert_eq!(replay(&mut project).unwrap(), 2);
        assert_eq!(replay(&mut project).unwrap(), 2);
        assert_eq!(
            save_current(&mut project, doc, None, 2, "续写", &command()).unwrap(),
            3
        );

        // The command still has its original receipt. The desktop cannot use
        // that receipt to close a window showing the superseded draft.
        assert_eq!(project.save_text(doc, 1, "旧稿", &first).unwrap(), 2);
        assert_eq!(replay(&mut project).unwrap_err(), "REVISION_CONFLICT");
        let current = project.current_work(doc).unwrap();
        assert_eq!(current.revision, 3);
        assert_eq!(current.chapters[0].text, "续写");

        // Even identical text after a later undo must not reset the base revision.
        assert_eq!(
            save_current(&mut project, doc, None, 3, "旧稿", &command()).unwrap(),
            4
        );
        assert_eq!(replay(&mut project).unwrap_err(), "REVISION_CONFLICT");
        assert_eq!(project.current_work(doc).unwrap().revision, 4);
    }
}

#[tauri::command]
pub async fn open_screenplay(
    store: State<'_, Desktop>,
    project_id: String,
    document_id: String,
) -> Result<crate::screenplay::Snapshot, String> {
    store
        .run(move |s| s.active(&project_id)?.script(&document_id))
        .await
}
#[tauri::command]
pub async fn create_screenplay(
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
    title: String,
    command_id: String,
) -> Result<crate::screenplay::Snapshot, String> {
    store
        .run(move |s| {
            s.active(&project_id)?
                .create_script(&work_id, &title, &command_id)
        })
        .await
}
#[tauri::command]
pub async fn save_screenplay(
    store: State<'_, Desktop>,
    request: crate::screenplay::Request,
) -> Result<crate::screenplay::Receipt, String> {
    store
        .run(move |s| s.active(&request.project_id)?.save_script(&request))
        .await
}
#[tauri::command]
pub async fn check_screenplay_save(
    store: State<'_, Desktop>,
    request: crate::screenplay::Request,
) -> Result<Option<crate::screenplay::Receipt>, String> {
    store
        .run(move |s| s.active(&request.project_id)?.check_script(&request))
        .await
}

#[tauri::command]
pub async fn list_assemblies(
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
) -> Result<crate::assembly::Catalog, String> {
    store
        .run(move |s| s.active(&project_id)?.assemblies(&work_id))
        .await
}
#[tauri::command]
pub async fn assembly_history(
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
    document_id: String,
) -> Result<Vec<crate::assembly::history::Version>, String> {
    store
        .run(move |s| {
            s.active(&project_id)?
                .assembly_history(&work_id, &document_id)
        })
        .await
}
#[tauri::command]
pub async fn save_assembly(
    store: State<'_, Desktop>,
    request: crate::assembly::Request,
) -> Result<crate::assembly::Saved, String> {
    store
        .run(move |s| s.active(&request.project_id)?.save_assembly(&request))
        .await
}
#[tauri::command]
pub async fn list_variants(
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
) -> Result<crate::variants::Catalog, String> {
    store
        .run(move |s| s.active(&project_id)?.variants(&work_id))
        .await
}
#[tauri::command]
pub async fn variant_origin(
    store: State<'_, Desktop>,
    request: crate::variants::origins::Request,
) -> Result<crate::variants::origins::Inspection, String> {
    store
        .run(move |s| s.active(&request.project_id)?.variant_origin(&request))
        .await
}
#[tauri::command]
pub async fn variant_history(
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
    variant_id: String,
) -> Result<Vec<crate::variants::Version>, String> {
    store
        .run(move |s| {
            s.active(&project_id)?
                .variant_history(&work_id, &variant_id)
        })
        .await
}
#[tauri::command]
pub async fn create_node_screenplay(
    store: State<'_, Desktop>,
    request: crate::screenplay::node::Create,
) -> Result<crate::screenplay::Snapshot, String> {
    store
        .run(move |s| {
            s.active(&request.project_id)?
                .create_node_screenplay(&request)
        })
        .await
}
#[tauri::command]
pub async fn create_variant(
    store: State<'_, Desktop>,
    request: crate::variants::Create,
) -> Result<crate::variants::Variant, String> {
    store
        .run(move |s| s.active(&request.project_id)?.create_variant(&request))
        .await
}
#[tauri::command]
pub async fn save_variant(
    store: State<'_, Desktop>,
    request: crate::variants::Edit,
) -> Result<crate::variants::Variant, String> {
    store
        .run(move |s| s.active(&request.project_id)?.save_variant(&request))
        .await
}
#[tauri::command]
pub async fn check_variant_save(
    store: State<'_, Desktop>,
    request: crate::variants::Edit,
) -> Result<Option<crate::variants::Variant>, String> {
    store
        .run(move |s| s.active(&request.project_id)?.check_variant(&request))
        .await
}
#[tauri::command]
pub async fn set_primary_variant(
    store: State<'_, Desktop>,
    request: crate::variants::Primary,
) -> Result<crate::variants::Variant, String> {
    store
        .run(move |s| s.active(&request.project_id)?.primary_variant(&request))
        .await
}

#[tauri::command]
pub async fn list_creative_drafts(
    store: State<'_, Desktop>,
    project_id: String,
) -> Result<Vec<crate::creative_recovery::Draft>, String> {
    store
        .run(move |s| s.active(&project_id)?.creative_drafts())
        .await
}
#[tauri::command]
pub async fn stage_creative_draft(
    store: State<'_, Desktop>,
    request: crate::creative_recovery::Stage,
) -> Result<(), String> {
    store
        .run(move |s| s.active(&request.project_id)?.stage_creative(&request))
        .await
}
#[tauri::command]
pub async fn resolve_creative_draft(
    store: State<'_, Desktop>,
    request: crate::creative_recovery::Resolve,
) -> Result<ProjectView, String> {
    store
        .run(move |s| s.active(&request.project_id)?.resolve_creative(&request))
        .await
}
#[tauri::command]
pub async fn screenplay_history(
    store: State<'_, Desktop>,
    project_id: String,
    work_id: String,
    document_id: String,
) -> Result<Vec<crate::screenplay_history::Version>, String> {
    store
        .run(move |s| {
            s.active(&project_id)?
                .script_history(&work_id, &document_id)
        })
        .await
}
#[tauri::command]
pub async fn restore_screenplay(
    store: State<'_, Desktop>,
    request: crate::screenplay_history::Restore,
) -> Result<crate::screenplay::Snapshot, String> {
    store
        .run(move |s| s.active(&request.project_id)?.restore_script(&request))
        .await
}

#[tauri::command]
pub async fn merge_sources(
    window: Window,
    store: State<'_, Desktop>,
    request: crate::advanced_history::SourceRequest,
) -> Result<crate::advanced_history::Sources, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&request.project_id)?.merge_sources(&request))
        .await
}
#[tauri::command]
pub async fn merge_preview(
    window: Window,
    store: State<'_, Desktop>,
    request: crate::advanced_history::Selection,
) -> Result<crate::advanced_history::Plan, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&request.project_id)?.merge_preview(&request))
        .await
}
#[tauri::command]
pub async fn merge_review(
    window: Window,
    store: State<'_, Desktop>,
    request: crate::advanced_history::ReviewRequest,
) -> Result<crate::advanced_history::Review, String> {
    owner(&window)?;
    store
        .run(move |s| {
            s.active(&request.selection.project_id)?
                .merge_review(&request)
        })
        .await
}
#[tauri::command]
pub async fn merge_current(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    target: crate::advanced_history::Target,
) -> Result<crate::advanced_history::Outcome, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.merge_current(&target))
        .await
}
#[tauri::command]
pub async fn merge_commit(
    window: Window,
    store: State<'_, Desktop>,
    request: crate::advanced_history::Commit,
) -> Result<crate::advanced_history::Outcome, String> {
    owner(&window)?;
    store
        .run(move |s| {
            s.active(&request.review.selection.project_id)?
                .merge_commit(&request)
        })
        .await
}
