use super::{Desktop, owner};
use crate::{folder::FolderGuard, ids, project::Project};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, State, Theme, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, Window, WindowEvent, ipc::Invoke,
};

const PREFIX: &str = "vss-workspace-";
const MAX_SLOTS: usize = 3;
const DENIED: &str = "辅助窗口与当前项目的绑定已失效。";
const INVALID: &str = "辅助窗口的面板或章节不可用。";

/// Only this short list is callable by an auxiliary WebView. The application
/// handler must apply this filter before any command extractor runs.
pub(crate) fn restrict(invoke: Invoke, dispatch: impl FnOnce(Invoke) -> bool) -> bool {
    if allowed(
        invoke.message.webview_ref().label(),
        invoke.message.command(),
    ) {
        dispatch(invoke)
    } else {
        invoke.resolver.reject("COMMAND_PERMISSION_DENIED");
        true
    }
}

fn allowed(label: &str, command: &str) -> bool {
    label == "main"
        || (label.strip_prefix(PREFIX).is_some_and(ids::valid_id)
            && matches!(
                command,
                "workspace_read_slot"
                    | "workspace_slot_status"
                    | "workspace_select_target"
                    | "workspace_locate_main"
                    | "workspace_close_slot"
            ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Role {
    Reference,
    Navigator,
}

impl Role {
    fn title(self) -> &'static str {
        match self {
            Self::Reference => "独立对照",
            Self::Navigator => "章节定位",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Target {
    work_id: String,
    chapter_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Spec {
    role: Role,
    target: Target,
}

#[derive(Clone)]
struct Slot {
    project: String,
    spec: Spec,
    pending: Option<Pending>,
}

#[derive(Clone)]
struct Pending {
    id: String,
    started: Instant,
    accepted: Option<bool>,
}

#[derive(Default)]
struct Registry {
    slots: BTreeMap<String, Slot>,
    order: Vec<String>,
    pending_open: bool,
}

#[derive(Clone, Default)]
pub(crate) struct WorkspaceWindows(Arc<Mutex<Registry>>);

struct Preparation {
    state: WorkspaceWindows,
    labels: Vec<String>,
    committed: bool,
}

impl Drop for Preparation {
    fn drop(&mut self) {
        if let Ok(mut registry) = self.state.0.lock() {
            if !self.committed {
                for label in &self.labels {
                    registry.slots.remove(label);
                }
                registry.order.retain(|label| !self.labels.contains(label));
            }
            registry.pending_open = false;
        }
    }
}

impl WorkspaceWindows {
    fn slot(&self, label: &str) -> Result<Slot, String> {
        self.0
            .lock()
            .map_err(|_| DENIED)?
            .slots
            .get(label)
            .cloned()
            .ok_or_else(|| DENIED.into())
    }

    fn reserve(
        &self,
        project_id: &str,
        specs: &[Spec],
        replace: bool,
    ) -> Result<(Preparation, Vec<String>), String> {
        if !ids::valid_id(project_id) || specs.is_empty() || specs.len() > MAX_SLOTS {
            return Err(INVALID.into());
        }
        let mut registry = self.0.lock().map_err(|_| DENIED)?;
        if registry.pending_open
            || registry
                .slots
                .values()
                .any(|slot| slot.project != project_id)
        {
            return Err("正在切换辅助窗口，请稍候。".into());
        }
        let previous = if replace {
            registry.order.clone()
        } else {
            vec![]
        };
        if !replace && registry.slots.len() + specs.len() > MAX_SLOTS {
            return Err("此项目最多可打开三个辅助窗口。".into());
        }
        let labels = specs
            .iter()
            .map(|_| ids::new_id().map(|id| format!("{PREFIX}{id}")))
            .collect::<Result<Vec<_>, _>>()?;
        for (label, spec) in labels.iter().zip(specs) {
            registry.slots.insert(
                label.clone(),
                Slot {
                    project: project_id.into(),
                    spec: spec.clone(),
                    pending: None,
                },
            );
        }
        registry.order.extend(labels.iter().cloned());
        registry.pending_open = true;
        Ok((
            Preparation {
                state: self.clone(),
                labels,
                committed: false,
            },
            previous,
        ))
    }

    fn remove(&self, labels: &[String]) {
        if let Ok(mut registry) = self.0.lock() {
            for label in labels {
                registry.slots.remove(label);
            }
            registry.order.retain(|label| !labels.contains(label));
        }
    }

    fn project_labels(&self, project: Option<&str>) -> Vec<String> {
        self.0
            .lock()
            .map(|registry| {
                registry
                    .order
                    .iter()
                    .filter(|label| {
                        registry
                            .slots
                            .get(*label)
                            .is_some_and(|slot| project.is_none_or(|id| slot.project == id))
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn retire(app: &AppHandle, state: &WorkspaceWindows, labels: &[String]) {
    state.remove(labels);
    for label in labels {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.destroy();
        }
    }
}

pub(crate) fn close_for_project(app: &AppHandle, project: &str) {
    if let Some(state) = app.try_state::<WorkspaceWindows>() {
        retire(app, &state, &state.project_labels(Some(project)));
    }
}

pub(crate) fn close_all(app: &AppHandle) {
    if let Some(state) = app.try_state::<WorkspaceWindows>() {
        retire(app, &state, &state.project_labels(None));
    }
}

pub(crate) fn on_window_event(window: &Window, event: &WindowEvent) {
    if matches!(event, WindowEvent::Destroyed)
        && window.label().starts_with(PREFIX)
        && let Some(state) = window.try_state::<WorkspaceWindows>()
    {
        state.remove(&[window.label().into()]);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChapterInfo {
    id: String,
    title: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkInfo {
    id: String,
    title: String,
    chapters: Vec<ChapterInfo>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Pane {
    project_title: String,
    role: Role,
    target: Target,
    works: Vec<WorkInfo>,
    chapter_title: String,
    work_title: String,
    document_revision: i64,
    text: String,
}

fn valid_target(target: &Target) -> bool {
    ids::valid_id(&target.work_id) && ids::valid_id(&target.chapter_id)
}

fn pane(project: &Project, spec: &Spec) -> Result<Pane, String> {
    if !valid_target(&spec.target) {
        return Err(INVALID.into());
    }
    let view = project.view()?;
    let work = view
        .works
        .iter()
        .find(|work| work.id == spec.target.work_id)
        .ok_or(INVALID)?;
    let chapter = work
        .chapters
        .iter()
        .find(|chapter| chapter.id == spec.target.chapter_id && !chapter.archived)
        .ok_or(INVALID)?;
    Ok(Pane {
        project_title: view.summary.title,
        role: spec.role,
        target: spec.target.clone(),
        works: view
            .works
            .iter()
            .map(|work| WorkInfo {
                id: work.id.clone(),
                title: work.title.clone(),
                chapters: work
                    .chapters
                    .iter()
                    .filter(|chapter| !chapter.archived)
                    .map(|chapter| ChapterInfo {
                        id: chapter.id.clone(),
                        title: chapter.title.clone(),
                    })
                    .collect(),
            })
            .collect(),
        chapter_title: chapter.title.clone(),
        work_title: work.title.clone(),
        document_revision: work.revision,
        text: chapter.text.clone(),
    })
}

fn place(window: &WebviewWindow, main: &Window, index: usize) {
    let Ok(monitors) = main.available_monitors() else {
        return;
    };
    let current = main.current_monitor().ok().flatten();
    let chosen = monitors
        .iter()
        .find(|monitor| {
            current
                .as_ref()
                .is_some_and(|home| home.position() != monitor.position())
        })
        .or(current.as_ref())
        .or(monitors.first());
    let Some(monitor) = chosen else { return };
    let area = monitor.work_area();
    let Ok(size) = window.outer_size() else {
        return;
    };
    let offset = (index as i32) * 38;
    let max_x = area.size.width.saturating_sub(size.width) as i32;
    let max_y = area.size.height.saturating_sub(size.height) as i32;
    let x = area.position.x + (max_x / 2 + offset).clamp(0, max_x);
    let y = area.position.y + (max_y / 2 + offset).clamp(0, max_y);
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

#[tauri::command]
pub(crate) async fn workspace_open_slots(
    window: Window,
    app: AppHandle,
    desktop: State<'_, Desktop>,
    windows: State<'_, WorkspaceWindows>,
    project_id: String,
    specs: Vec<Spec>,
    replace: bool,
    light: bool,
) -> Result<(), String> {
    owner(&window)?;
    if specs.is_empty() || specs.len() > MAX_SLOTS {
        return Err(INVALID.into());
    }
    let windows = windows.inner().clone();
    let shared = windows.clone();
    let (mut opening, previous, title) = desktop
        .run(move |state| {
            let project = state.active(&project_id)?;
            let mut title = String::new();
            for spec in &specs {
                title = pane(project, spec)?.project_title;
            }
            let (prepared, previous) = shared.reserve(&project_id, &specs, replace)?;
            Ok((prepared, previous, title))
        })
        .await?;
    let directory = app.try_state::<FolderGuard>().ok_or(DENIED)?;
    directory.verify()?;
    let initial_index = if replace {
        0
    } else {
        windows
            .project_labels(None)
            .len()
            .saturating_sub(opening.labels.len())
    };
    let create = (|| {
        for (index, label) in opening.labels.iter().enumerate() {
            let slot = windows.slot(label)?;
            let width = if slot.spec.role == Role::Reference {
                760.0
            } else {
                620.0
            };
            let secondary = WebviewWindowBuilder::new(
                &app,
                label.clone(),
                WebviewUrl::App("index.html".into()),
            )
            .title(format!("vss · {} · {}", slot.spec.role.title(), title))
            .theme(Some(if light { Theme::Light } else { Theme::Dark }))
            .inner_size(width, 640.0)
            .min_inner_size(420.0, 320.0)
            .center()
            .visible(false)
            .disable_drag_drop_handler()
            .data_directory(directory.path().to_owned())
            .on_navigation(|url| {
                matches!(
                    (url.scheme(), url.host_str()),
                    ("http" | "https", Some("tauri.localhost")) | ("tauri", Some("localhost"))
                ) && matches!(url.path(), "/" | "/index.html")
            })
            .build()
            .map_err(|_| "无法创建辅助窗口，当前工作台保持打开。")?;
            place(&secondary, &window, initial_index + index);
        }
        directory.verify()?;
        for label in &opening.labels {
            windows.slot(label)?;
            app.get_webview_window(label)
                .ok_or(DENIED)?
                .show()
                .map_err(|_| "无法显示辅助窗口，当前工作台保持打开。")?;
        }
        Ok::<(), String>(())
    })();
    if let Err(reason) = create {
        retire(&app, &windows, &opening.labels);
        return Err(reason);
    }
    opening.committed = true;
    retire(&app, &windows, &previous);
    if let Some(last) = opening
        .labels
        .last()
        .and_then(|label| app.get_webview_window(label))
    {
        let _ = last.set_focus();
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn workspace_list_slots(
    window: Window,
    desktop: State<'_, Desktop>,
    windows: State<'_, WorkspaceWindows>,
    project_id: String,
) -> Result<Vec<Spec>, String> {
    owner(&window)?;
    let windows = windows.inner().clone();
    desktop
        .run(move |state| {
            state.active(&project_id)?;
            windows
                .project_labels(Some(&project_id))
                .iter()
                .map(|label| windows.slot(label).map(|slot| slot.spec))
                .collect()
        })
        .await
}

#[tauri::command]
pub(crate) async fn workspace_read_slot(
    window: Window,
    desktop: State<'_, Desktop>,
    windows: State<'_, WorkspaceWindows>,
) -> Result<Pane, String> {
    let label = window.label().to_owned();
    let windows = windows.inner().clone();
    desktop
        .run(move |state| {
            let slot = windows.slot(&label)?;
            pane(state.active(&slot.project)?, &slot.spec)
        })
        .await
}

#[tauri::command]
pub(crate) async fn workspace_select_target(
    window: Window,
    desktop: State<'_, Desktop>,
    windows: State<'_, WorkspaceWindows>,
    target: Target,
) -> Result<Pane, String> {
    let label = window.label().to_owned();
    let windows = windows.inner().clone();
    desktop
        .run(move |state| {
            let slot = windows.slot(&label)?;
            let spec = Spec {
                role: slot.spec.role,
                target,
            };
            let view = pane(state.active(&slot.project)?, &spec)?;
            windows
                .0
                .lock()
                .map_err(|_| DENIED)?
                .slots
                .get_mut(&label)
                .ok_or(DENIED)?
                .spec = spec;
            Ok(view)
        })
        .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Locate {
    project_id: String,
    target: Target,
    request_id: String,
    slot: String,
}

#[tauri::command]
pub(crate) async fn workspace_locate_main(
    window: Window,
    app: AppHandle,
    desktop: State<'_, Desktop>,
    windows: State<'_, WorkspaceWindows>,
    request_id: String,
) -> Result<(), String> {
    if !ids::valid_id(&request_id) {
        return Err(INVALID.into());
    }
    let label = window.label().to_owned();
    let windows = windows.inner().clone();
    let result = desktop
        .run(move |state| {
            let slot = windows.slot(&label)?;
            pane(state.active(&slot.project)?, &slot.spec)?;
            windows
                .0
                .lock()
                .map_err(|_| DENIED)?
                .slots
                .get_mut(&label)
                .ok_or(DENIED)?
                .pending = Some(Pending {
                id: request_id.clone(),
                started: Instant::now(),
                accepted: None,
            });
            Ok(Locate {
                project_id: slot.project,
                target: slot.spec.target,
                request_id,
                slot: label,
            })
        })
        .await?;
    let main = app.get_webview_window("main").ok_or(DENIED)?;
    main.set_focus().map_err(|_| DENIED)?;
    app.emit_to("main", "vss:workspace-locate", result)
        .map_err(|_| DENIED.into())
}

#[tauri::command]
pub(crate) fn workspace_locate_result(
    window: Window,
    windows: State<'_, WorkspaceWindows>,
    slot: String,
    request_id: String,
    accepted: bool,
) -> Result<(), String> {
    owner(&window)?;
    let mut registry = windows.0.lock().map_err(|_| DENIED)?;
    let pending = registry
        .slots
        .get_mut(&slot)
        .and_then(|slot| slot.pending.as_mut())
        .filter(|pending| {
            pending.id == request_id && pending.started.elapsed() < Duration::from_secs(12)
        })
        .ok_or(DENIED)?;
    pending.accepted = Some(accepted);
    Ok(())
}

#[tauri::command]
pub(crate) async fn workspace_slot_status(
    window: Window,
    desktop: State<'_, Desktop>,
    windows: State<'_, WorkspaceWindows>,
    request_id: Option<String>,
) -> Result<Option<bool>, String> {
    let label = window.label().to_owned();
    let windows = windows.inner().clone();
    desktop
        .run(move |state| {
            let current = windows.slot(&label)?;
            state.active(&current.project)?;
            let Some(id) = request_id else {
                return Ok(None);
            };
            let mut registry = windows.0.lock().map_err(|_| DENIED)?;
            let slot = registry.slots.get_mut(&label).ok_or(DENIED)?;
            let Some(pending) = slot.pending.as_ref().filter(|pending| pending.id == id) else {
                return Ok(None);
            };
            let result = if pending.started.elapsed() >= Duration::from_secs(12) {
                Some(false)
            } else {
                pending.accepted
            };
            if result.is_some() {
                slot.pending = None;
            }
            Ok(result)
        })
        .await
}

#[tauri::command]
pub(crate) fn workspace_close_slot(
    window: Window,
    app: AppHandle,
    windows: State<'_, WorkspaceWindows>,
) -> Result<(), String> {
    let label = window.label().to_owned();
    if !label.strip_prefix(PREFIX).is_some_and(ids::valid_id) {
        return Err(DENIED.into());
    }
    windows.remove(std::slice::from_ref(&label));
    app.get_webview_window(&label)
        .ok_or(DENIED)?
        .destroy()
        .map_err(|_| DENIED.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(role: Role) -> Spec {
        Spec {
            role,
            target: Target {
                work_id: ids::new_id().unwrap(),
                chapter_id: ids::new_id().unwrap(),
            },
        }
    }

    #[test]
    fn auxiliary_sources_have_distinct_read_only_authority() {
        let aux = format!("{PREFIX}{}", ids::new_id().unwrap());
        assert!(allowed(&aux, "workspace_read_slot"));
        assert!(allowed(&aux, "workspace_slot_status"));
        for command in [
            "save_document",
            "close_project",
            "open_recent",
            "backup_create",
            "workspace_open_slots",
            "workspace_locate_result",
            "confirm_close",
            "mark_editor_ready",
        ] {
            assert!(!allowed(&aux, command), "{command} must be rejected");
        }
        assert!(!allowed("vss-workspace-forged", "workspace_read_slot"));
        assert!(allowed("main", "save_document"));
    }

    #[test]
    fn group_preparation_rolls_back_without_replacing_previous_slots() {
        let state = WorkspaceWindows::default();
        let project = ids::new_id().unwrap();
        let initial = [spec(Role::Navigator), spec(Role::Reference)];
        let (mut prepared, previous) = state.reserve(&project, &initial, false).unwrap();
        assert!(previous.is_empty());
        let original = prepared.labels.clone();
        prepared.committed = true;
        drop(prepared);
        assert!(
            state
                .reserve(&ids::new_id().unwrap(), &initial, true)
                .is_err()
        );
        let (pending, previous) = state.reserve(&project, &initial, true).unwrap();
        assert_eq!(previous, original);
        assert!(state.reserve(&project, &initial, true).is_err());
        drop(pending);
        assert_eq!(state.project_labels(Some(&project)), original);
        assert_eq!(state.slot(&original[0]).unwrap().spec, initial[0]);
        assert_eq!(state.slot(&original[1]).unwrap().spec, initial[1]);
    }
}
