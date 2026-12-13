use super::{Desktop, owner};
use crate::{
    folder::FolderGuard,
    ids,
    manuscripts::{Chapter, Work},
    project::ProjectView,
    workspace_geometry::{Area, Frame, PLACEMENT_SCALE, candidates},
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

const NOT_VISIBLE: &str = "未能确认辅助窗口完整可见。请检查显示器和缩放，再试一次。";
const NO_SNAPSHOT: &str = "无法确认所有辅助窗口的位置。请将窗口移回屏幕后刷新，原布局已保留。";

fn work_area(monitor: &tauri::Monitor) -> Area {
    let area = monitor.work_area();
    Area {
        origin: [area.position.x, area.position.y],
        size: [area.size.width, area.size.height],
        scale: monitor.scale_factor(),
    }
}

fn frame(window: &WebviewWindow) -> Option<Frame> {
    let position = window.outer_position().ok()?;
    let outer = window.outer_size().ok()?;
    let client = window.inner_size().ok()?;
    Some(Frame {
        position: [position.x, position.y],
        outer: [outer.width, outer.height],
        client: [client.width, client.height],
    })
}

fn areas(main: &Window, prefer_other: bool, index: usize) -> Vec<Area> {
    let Ok(monitors) = main.available_monitors() else {
        return Vec::new();
    };
    let areas = monitors.iter().map(work_area).collect::<Vec<_>>();
    let home = main
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| main.primary_monitor().ok().flatten());
    candidates(&areas, home.as_ref().map(work_area), prefer_other, index)
}

fn visible_in(window: &WebviewWindow, area: Area) -> bool {
    window
        .current_monitor()
        .ok()
        .flatten()
        .as_ref()
        .map(work_area)
        == Some(area)
        && frame(window).is_some_and(|actual| area.contains(actual))
}

fn place_in(
    window: &WebviewWindow,
    area: Area,
    index: usize,
    logical: [u32; 2],
    anchor: Option<[u16; 2]>,
) -> Option<()> {
    // Crossing a mixed-DPI boundary changes the non-client frame. Re-read
    // decorations after the move and verify the resulting physical bounds.
    for _ in 0..2 {
        let before = frame(window)?;
        let plan = area.fit(before, logical, index, anchor)?;
        if plan.client != before.client {
            window
                .set_size(PhysicalSize::new(plan.client[0], plan.client[1]))
                .ok()?;
        }
        window
            .set_position(PhysicalPosition::new(plan.position[0], plan.position[1]))
            .ok()?;
        let actual = frame(window)?;
        if area.fit(actual, logical, index, anchor)? == plan
            && actual.client == plan.client
            && visible_in(window, area)
        {
            return Some(());
        }
    }
    // Some drivers quantize the client size or offset by a pixel. A fully
    // reachable window is still preferable to discarding the user's layout.
    visible_in(window, area).then_some(())
}

fn place(
    window: &WebviewWindow,
    main: &Window,
    index: usize,
    placement: Option<Placement>,
    recover: bool,
) -> Result<Area, String> {
    let logical = match placement {
        Some(hint) => [u32::from(hint.width), u32::from(hint.height)],
        None => frame(window)
            .and_then(|f| f.logical(window.scale_factor().ok()?))
            .ok_or(NOT_VISIBLE)?,
    };
    let anchor = placement.map(|p| [p.x, p.y]);
    let prefer_other = !recover && placement.is_none_or(|hint| hint.prefer_other);
    areas(main, prefer_other, index)
        .into_iter()
        .find(|area| place_in(window, *area, index, logical, anchor).is_some())
        .ok_or_else(|| NOT_VISIBLE.into())
}

fn device_placement(window: &WebviewWindow, main: &Window) -> Option<Placement> {
    // A minimized HWND can report the sentinel -32000 instead of a display
    // position. Do not collapse it onto a corner and overwrite the last save.
    if window.is_minimized().ok()? {
        return None;
    }
    let monitor = window.current_monitor().ok().flatten()?;
    let area = work_area(&monitor);
    let actual = frame(window)?;
    let [x, y] = area.relative(actual)?;
    let [width, height] = actual.logical(area.scale)?;
    Some(Placement {
        prefer_other: main
            .current_monitor()
            .ok()
            .flatten()
            .is_some_and(|home| home.position() != monitor.position()),
        x,
        y,
        width: width.clamp(420, 3840) as u16,
        height: height.clamp(320, 2160) as u16,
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
        let mut targets = Vec::with_capacity(opening.labels.len());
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
            targets.push(place(
                &secondary,
                &window,
                initial_index + index,
                slot.spec.placement,
                false,
            )?);
        }
        directory.verify()?;
        for (label, target) in opening.labels.iter().zip(targets) {
            windows.slot(label)?;
            let secondary = app.get_webview_window(label).ok_or(DENIED)?;
            secondary
                .show()
                .map_err(|_| "无法显示辅助窗口，当前工作台保持打开。")?;
            if !visible_in(&secondary, target) {
                return Err(NOT_VISIBLE.into());
            }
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
    specs
        .into_iter()
        .map(|(label, mut spec)| {
            let secondary = app.get_webview_window(&label).ok_or(NO_SNAPSHOT)?;
            spec.placement = Some(device_placement(&secondary, &window).ok_or(NO_SNAPSHOT)?);
            Ok(spec)
        })
        .collect()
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
    let shared = windows.clone();
    let binding = project_id.clone();
    let slots = desktop
        .run(move |state| {
            state.active(&binding)?;
            shared.snapshot(&binding)
        })
        .await?;
    if slots.is_empty() {
        return Err("当前没有可找回的辅助窗口，请刷新。".into());
    }
    let mut incomplete = false;
    for (index, (label, _)) in slots.iter().enumerate() {
        // One missing or closing window must not prevent recovery of its siblings.
        let recovered = (|| {
            let secondary = app.get_webview_window(label)?;
            secondary.unminimize().ok()?;
            if secondary.is_maximized().ok()? {
                secondary.unmaximize().ok()?;
            }
            let target = place(&secondary, &window, index, None, true).ok()?;
            secondary.show().ok()?;
            visible_in(&secondary, target).then_some(())
        })();
        incomplete |= recovered.is_none();
    }
    if incomplete || windows.snapshot(&project_id)? != slots {
        return Err(NOT_VISIBLE.into());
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
}
