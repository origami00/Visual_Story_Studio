use super::{Desktop, owner};
use crate::{
    folder::FolderGuard,
    ids,
    manuscripts::{Chapter, Work},
    project::ProjectView,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State, Theme, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, Window, WindowEvent, ipc::Invoke,
    webview::NewWindowResponse,
};

const PREFIX: &str = "vss-workspace-";
const MAX_SLOTS: usize = 3;
const PLACEMENT_SCALE: u16 = 10_000;
const DENIED: &str = "辅助窗口与当前项目的绑定已失效。";
const INVALID: &str = "辅助窗口的面板或章节不可用。";

/// Only this short list is callable by an auxiliary WebView. The application
/// handler must apply this filter before any command extractor runs.
pub(crate) fn guarded_handler(
    dispatch: impl Fn(Invoke) -> bool + Send + Sync + 'static,
) -> impl Fn(Invoke) -> bool + Send + Sync + 'static {
    move |invoke| {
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
    document_id: String,
    chapter_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Spec {
    role: Role,
    target: Target,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    placement: Option<Placement>,
}

/// Device-local hint. Fractions describe positions inside visible work areas;
/// logical dimensions survive changes of screen resolution and DPI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Placement {
    prefer_other: bool,
    x: u16,
    y: u16,
    width: u16,
    height: u16,
}

impl Placement {
    fn valid(self) -> bool {
        self.x <= PLACEMENT_SCALE
            && self.y <= PLACEMENT_SCALE
            && (420..=3840).contains(&self.width)
            && (320..=2160).contains(&self.height)
    }
}

#[derive(Clone)]
struct Slot {
    project: String,
    spec: Spec,
    light: bool,
    pending: Option<Pending>,
}

#[derive(Clone)]
struct Pending {
    id: String,
    target: Target,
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
    pub(crate) fn detach_project(&self, project: &str) -> Vec<String> {
        let Ok(mut registry) = self.0.lock() else {
            return vec![];
        };
        let labels: Vec<_> = registry
            .order
            .iter()
            .filter(|label| {
                registry
                    .slots
                    .get(*label)
                    .is_some_and(|slot| slot.project == project)
            })
            .cloned()
            .collect();
        for label in &labels {
            registry.slots.remove(label);
        }
        registry.order.retain(|label| !labels.contains(label));
        labels
    }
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
        light: bool,
    ) -> Result<(Preparation, Vec<String>), String> {
        if !ids::valid_id(project_id) || (specs.is_empty() && !replace) || specs.len() > MAX_SLOTS {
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
                    light,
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

    fn snapshot(&self, project_id: &str) -> Result<Vec<(String, Spec)>, String> {
        let registry = self.0.lock().map_err(|_| DENIED)?;
        if registry.pending_open {
            return Err("正在切换辅助窗口，请稍候。".into());
        }
        Ok(registry
            .order
            .iter()
            .filter_map(|label| {
                let slot = registry.slots.get(label)?;
                (slot.project == project_id).then(|| (label.clone(), slot.spec.clone()))
            })
            .collect())
    }
}

fn retire(app: &AppHandle, state: &WorkspaceWindows, labels: &[String]) {
    state.remove(labels);
    close_detached(app, labels);
}

pub(crate) fn close_detached(app: &AppHandle, labels: &[String]) {
    for label in labels {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.destroy();
        }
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
    document_id: String,
    document_title: String,
    chapters: Vec<ChapterInfo>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Pane {
    project_title: String,
    role: Role,
    light: bool,
    target: Target,
    works: Vec<WorkInfo>,
    chapter_title: String,
    work_title: String,
    document_title: String,
    document_revision: i64,
    text: String,
}

fn valid_target(target: &Target) -> bool {
    [&target.work_id, &target.document_id, &target.chapter_id]
        .iter()
        .all(|id| ids::valid_id(id))
}

fn saved_target<'a>(
    view: &'a ProjectView,
    target: &Target,
) -> Result<(&'a Work, &'a Chapter), String> {
    if !valid_target(target) {
        return Err(INVALID.into());
    }
    let work = view
        .works
        .iter()
        .find(|work| work.id == target.work_id && work.document_id == target.document_id)
        .ok_or(INVALID)?;
    let chapter = work
        .chapters
        .iter()
        .find(|chapter| chapter.id == target.chapter_id && !chapter.archived)
        .ok_or(INVALID)?;
    if !view
        .manuscript_documents
        .iter()
        .any(|doc| doc.document_id == work.document_id && doc.work_id == work.id)
    {
        return Err(INVALID.into());
    }
    Ok((work, chapter))
}

fn pane(view: &ProjectView, spec: &Spec, light: bool) -> Result<Pane, String> {
    let (work, chapter) = saved_target(view, &spec.target)?;
    let mut titles = BTreeMap::new();
    for doc in &view.manuscript_documents {
        titles.insert(&doc.document_id, &doc.title);
    }
    Ok(Pane {
        project_title: view.summary.title.clone(),
        role: spec.role,
        light,
        target: spec.target.clone(),
        works: view
            .works
            .iter()
            .filter_map(|work| {
                Some(WorkInfo {
                    id: work.id.clone(),
                    title: work.title.clone(),
                    document_id: work.document_id.clone(),
                    document_title: (*titles.get(&work.document_id)?).clone(),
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
            })
            .collect(),
        chapter_title: chapter.title.clone(),
        work_title: work.title.clone(),
        document_title: titles.get(&work.document_id).ok_or(INVALID)?.to_string(),
        document_revision: work.revision,
        text: chapter.text.clone(),
    })
}

fn placement_coordinate(
    origin: i32,
    extent: u32,
    size: u32,
    index: usize,
    fraction: Option<u16>,
) -> i32 {
    let available = i64::from(extent.saturating_sub(size));
    let offset = fraction.map_or_else(
        || (available / 2 + index as i64 * 38).clamp(0, available),
        |fraction| available * i64::from(fraction) / i64::from(PLACEMENT_SCALE),
    );
    i32::try_from(i64::from(origin) + offset).unwrap_or(i32::MAX)
}

fn place(window: &WebviewWindow, main: &Window, index: usize, placement: Option<Placement>) {
    let Ok(monitors) = main.available_monitors() else {
        return;
    };
    let current = main.current_monitor().ok().flatten().and_then(|reported| {
        monitors
            .iter()
            .find(|monitor| monitor.position() == reported.position())
    });
    let other = monitors
        .iter()
        .find(|monitor| current.is_some_and(|home| home.position() != monitor.position()));
    let chosen = other
        .filter(|_| placement.is_none_or(|hint| hint.prefer_other))
        .or(current)
        .or(monitors.first());
    let Some(monitor) = chosen else { return };
    let area = monitor.work_area();
    if let (Ok(inner), Ok(outer)) = (window.inner_size(), window.outer_size()) {
        let scale = monitor.scale_factor();
        let logical = |value: u16| (f64::from(value) * scale).round() as u32;
        let client_limit = |extent: u32, outer: u32, inner: u32| {
            extent.saturating_sub(outer.saturating_sub(inner)).max(1)
        };
        let size = PhysicalSize::new(
            placement
                .map_or(inner.width, |hint| logical(hint.width))
                .min(client_limit(area.size.width, outer.width, inner.width)),
            placement
                .map_or(inner.height, |hint| logical(hint.height))
                .min(client_limit(area.size.height, outer.height, inner.height)),
        );
        if size != inner {
            let _ = window.set_size(size);
        }
    }
    let Ok(size) = window.outer_size() else {
        return;
    };
    let x = placement_coordinate(
        area.position.x,
        area.size.width,
        size.width,
        index,
        placement.map(|hint| hint.x),
    );
    let y = placement_coordinate(
        area.position.y,
        area.size.height,
        size.height,
        index,
        placement.map(|hint| hint.y),
    );
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

fn device_placement(window: &WebviewWindow, main: &Window) -> Option<Placement> {
    let monitor = window.current_monitor().ok().flatten()?;
    let area = monitor.work_area();
    let pos = window.outer_position().ok()?;
    let outer = window.outer_size().ok()?;
    let inner = window.inner_size().ok()?;
    let scale = monitor.scale_factor();
    let fraction = |position: i32, origin: i32, extent: u32, window: u32| {
        let max = i64::from(extent.saturating_sub(window)).max(1);
        let offset = (i64::from(position) - i64::from(origin)).clamp(0, max);
        (offset * i64::from(PLACEMENT_SCALE) / max) as u16
    };
    let logical = |value: u32, min: u16, max: u16| {
        ((f64::from(value) / scale).round() as u16).clamp(min, max)
    };
    Some(Placement {
        prefer_other: main
            .current_monitor()
            .ok()
            .flatten()
            .is_some_and(|home| home.position() != monitor.position()),
        x: fraction(pos.x, area.position.x, area.size.width, outer.width),
        y: fraction(pos.y, area.position.y, area.size.height, outer.height),
        width: logical(inner.width, 420, 3840),
        height: logical(inner.height, 320, 2160),
    })
}

#[tauri::command]
pub(crate) async fn workspace_open_slots(
    window: Window,
    app: AppHandle,
    desktop: State<'_, Desktop>,
    windows: State<'_, WorkspaceWindows>,
    request: OpenSlots,
) -> Result<(), String> {
    owner(&window)?;
    let OpenSlots {
        project_id,
        specs,
        replace,
        light,
    } = request;
    if (specs.is_empty() && !replace)
        || specs.len() > MAX_SLOTS
        || specs
            .iter()
            .any(|spec| spec.placement.is_some_and(|hint| !hint.valid()))
    {
        return Err(INVALID.into());
    }
    let windows = windows.inner().clone();
    let shared = windows.clone();
    let (mut opening, previous, title) = desktop
        .run(move |state| {
            let project = state.active(&project_id)?;
            let title = if specs.is_empty() {
                String::new()
            } else {
                let view = project.view()?;
                for spec in &specs {
                    saved_target(&view, &spec.target)?;
                }
                view.summary.title
            };
            let (prepared, previous) = shared.reserve(&project_id, &specs, replace, light)?;
            Ok((prepared, previous, title))
        })
        .await?;
    if opening.labels.is_empty() {
        opening.committed = true;
        retire(&app, &windows, &previous);
        return Ok(());
    }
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
            // On Windows the main editor uses the HTTP app origin. This
            // window has a distinct origin and cannot access its local preferences.
            .use_https_scheme(true)
            .on_navigation(|url| {
                (url.scheme(), url.host_str()) == ("https", Some("tauri.localhost"))
                    && matches!(url.path(), "/" | "/index.html")
            })
            .on_new_window(|_, _| NewWindowResponse::Deny)
            .build()
            .map_err(|_| "无法创建辅助窗口，当前工作台保持打开。")?;
            place(
                &secondary,
                &window,
                initial_index + index,
                slot.spec.placement,
            );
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OpenSlots {
    project_id: String,
    specs: Vec<Spec>,
    replace: bool,
    light: bool,
}

#[tauri::command]
pub(crate) async fn workspace_list_slots(
    window: Window,
    app: AppHandle,
    desktop: State<'_, Desktop>,
    windows: State<'_, WorkspaceWindows>,
    project_id: String,
) -> Result<Vec<Spec>, String> {
    owner(&window)?;
    let windows = windows.inner().clone();
    let specs = desktop
        .run(move |state| {
            state.active(&project_id)?;
            windows.snapshot(&project_id)
        })
        .await?;
    Ok(specs
        .into_iter()
        .filter_map(|(label, mut spec)| {
            let secondary = app.get_webview_window(&label)?;
            spec.placement = device_placement(&secondary, &window);
            Some(spec)
        })
        .collect())
}

#[tauri::command]
pub(crate) async fn workspace_reveal_slots(
    window: Window,
    app: AppHandle,
    desktop: State<'_, Desktop>,
    windows: State<'_, WorkspaceWindows>,
    project_id: String,
) -> Result<(), String> {
    owner(&window)?;
    let windows = windows.inner().clone();
    let labels = desktop
        .run(move |state| {
            state.active(&project_id)?;
            Ok(windows.project_labels(Some(&project_id)))
        })
        .await?;
    for (index, label) in labels.iter().enumerate() {
        if let Some(secondary) = app.get_webview_window(label) {
            secondary.unminimize().map_err(|_| DENIED)?;
            place(&secondary, &window, index, None);
            secondary.show().map_err(|_| DENIED)?;
        }
    }
    Ok(())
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
            pane(
                &state.active(&slot.project)?.view()?,
                &slot.spec,
                slot.light,
            )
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
                placement: slot.spec.placement,
            };
            let view = pane(&state.active(&slot.project)?.view()?, &spec, slot.light)?;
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

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Locate {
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
            saved_target(&state.active(&slot.project)?.view()?, &slot.spec.target)?;
            let mut registry = windows.0.lock().map_err(|_| DENIED)?;
            let active = registry.slots.get_mut(&label).ok_or(DENIED)?;
            if active
                .pending
                .as_ref()
                .is_some_and(|previous| previous.started.elapsed() < Duration::from_secs(12))
            {
                return Err("主窗口仍在处理上一次定位。".into());
            }
            active.pending = Some(Pending {
                id: request_id.clone(),
                target: slot.spec.target.clone(),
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
pub(crate) async fn workspace_validate_locate(
    window: Window,
    desktop: State<'_, Desktop>,
    windows: State<'_, WorkspaceWindows>,
    request: Locate,
) -> Result<bool, String> {
    owner(&window)?;
    let windows = windows.inner().clone();
    desktop
        .run(move |state| {
            let slot = windows.slot(&request.slot)?;
            if slot.project != request.project_id
                || !slot.pending.is_some_and(|pending| {
                    pending.id == request.request_id
                        && pending.target == request.target
                        && pending.accepted.is_none()
                        && pending.started.elapsed() < Duration::from_secs(12)
                })
            {
                return Ok(false);
            }
            saved_target(&state.active(&slot.project)?.view()?, &request.target)?;
            Ok(true)
        })
        .await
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
                document_id: ids::new_id().unwrap(),
                chapter_id: ids::new_id().unwrap(),
            },
            placement: None,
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
            "workspace_reveal_slots",
            "workspace_validate_locate",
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
        let (mut prepared, previous) = state.reserve(&project, &initial, false, false).unwrap();
        assert!(previous.is_empty());
        let original = prepared.labels.clone();
        prepared.committed = true;
        drop(prepared);
        assert!(
            state
                .reserve(&ids::new_id().unwrap(), &initial, true, false)
                .is_err()
        );
        let (pending, previous) = state.reserve(&project, &initial, true, false).unwrap();
        assert_eq!(previous, original);
        assert!(state.reserve(&project, &initial, true, false).is_err());
        assert!(state.reserve(&project, &[], true, false).is_err());
        assert!(state.snapshot(&project).is_err());
        drop(pending);
        assert_eq!(state.project_labels(Some(&project)), original);
        assert_eq!(state.slot(&original[0]).unwrap().spec, initial[0]);
        assert_eq!(state.slot(&original[1]).unwrap().spec, initial[1]);
    }

    #[test]
    fn an_empty_task_can_replace_only_its_own_project_slot_set() {
        let state = WorkspaceWindows::default();
        let project = ids::new_id().unwrap();
        let initial = spec(Role::Reference);
        let (mut prepared, _) = state
            .reserve(&project, std::slice::from_ref(&initial), false, false)
            .unwrap();
        prepared.committed = true;
        drop(prepared);
        assert!(state.reserve(&project, &[], false, false).is_err());
        assert!(
            state
                .reserve(&ids::new_id().unwrap(), &[], true, false)
                .is_err()
        );
        let (mut empty, previous) = state.reserve(&project, &[], true, false).unwrap();
        assert!(empty.labels.is_empty());
        assert_eq!(previous.len(), 1);
        assert_eq!(state.slot(&previous[0]).unwrap().spec, initial);
        empty.committed = true;
        state.remove(&previous);
        drop(empty);
        assert!(state.snapshot(&project).unwrap().is_empty());
    }

    #[test]
    fn placement_projects_into_a_smaller_or_negatively_positioned_work_area() {
        assert_eq!(
            placement_coordinate(-1280, 1280, 620, 0, Some(PLACEMENT_SCALE)),
            -620
        );
        assert_eq!(
            placement_coordinate(0, 800, 620, 2, Some(PLACEMENT_SCALE)),
            180
        );
        assert_eq!(
            placement_coordinate(0, 620, 900, 2, Some(PLACEMENT_SCALE)),
            0
        );
        assert_eq!(placement_coordinate(-50, 700, 620, 2, None), 30);
    }
}
