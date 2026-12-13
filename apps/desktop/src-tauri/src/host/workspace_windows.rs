//! Project-bound auxiliary views. The registry has no authority to write content.
#[path = "workspace_windows/handoff.rs"]
mod handoff;
use handoff::Stage;
#[path = "workspace_windows/reading.rs"]
mod reading;
use reading::Resume;
#[cfg(windows)]
mod native;
#[cfg(windows)]
pub(crate) use native::*;

use crate::{
    ids,
    manuscripts::{Chapter, Work},
    project::ProjectView,
    workspace_geometry::PLACEMENT_SCALE,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};
const PREFIX: &str = "vss-workspace-";
const MAX_SLOTS: usize = 3;
const DENIED: &str = "辅助窗口与当前项目的绑定已失效。";
const INVALID: &str = "辅助窗口的面板或章节不可用。";

fn allowed(label: &str, command: &str) -> bool {
    label == "main"
        || (label.strip_prefix(PREFIX).is_some_and(ids::valid_id)
            && matches!(
                command,
                "workspace_read_slot"
                    | "workspace_slot_ready"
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
    resume: Option<Resume>,
    stage: Stage,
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
pub(crate) struct WorkspaceWindows(Arc<Mutex<Registry>>, Arc<Condvar>);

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
            self.state.1.notify_all();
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
        self.1.notify_all();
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
                    stage: Stage::Created,
                    resume: None,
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
            self.1.notify_all();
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
    #[serde(skip_serializing_if = "Option::is_none")]
    resume: Option<Resume>,
    #[serde(skip_serializing_if = "Option::is_none")]
    delivery: Option<String>,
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OpenSlots {
    project_id: String,
    specs: Vec<Spec>,
    replace: bool,
    light: bool,
    resume: Option<Resume>,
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
        resume: None,
        delivery: None,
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
        assert!(allowed(&aux, "workspace_slot_ready"));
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
#[cfg(test)]
#[path = "workspace_windows/delivery_tests.rs"]
mod delivery_tests;
#[cfg(test)]
#[path = "workspace_windows/transfer_tests.rs"]
mod transfer_tests;
