use super::*;
use crate::{project, save, studio_tests};
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

fn spec() -> Spec {
    Spec {
        role: Role::Reference,
        target: Target {
            work_id: ids::new_id().unwrap(),
            document_id: ids::new_id().unwrap(),
            chapter_id: ids::new_id().unwrap(),
        },
        placement: None,
    }
}

fn confirm(state: &WorkspaceWindows, label: &str) -> String {
    let target = state.slot(label).unwrap().spec.target;
    let token = state.delivery(label, &target, 7).unwrap().unwrap();
    state.acknowledge(label, &token, &target, 7).unwrap();
    token
}

fn source(state: &WorkspaceWindows, project: &str) -> String {
    let (mut group, old) = state.reserve(project, &[spec()], false, false).unwrap();
    let label = group.labels[0].clone();
    confirm(state, &label);
    group.publish(&old, |_| Ok(7)).unwrap();
    label
}

#[test]
fn a_visible_empty_window_or_one_failed_sibling_never_retires_the_source() {
    let state = WorkspaceWindows::default();
    let project = ids::new_id().unwrap();
    let original = source(&state, &project);
    let before = state.snapshot(&project).unwrap();
    let (mut group, old) = state
        .reserve(&project, &[spec(), spec()], true, false)
        .unwrap();
    let label = group.labels[0].clone();
    let token = confirm(&state, &label);
    assert!(state.wait_for_group(&group.labels, Duration::ZERO).is_err());
    assert!(state.slot(&label).unwrap().stage.active().is_err());
    assert!(group.publish(&old, |_| Ok(7)).is_err());
    state.remove(&group.labels[1..]);
    assert!(
        state
            .wait_for_group(&group.labels, Duration::from_secs(3))
            .is_err()
    );
    assert!(group.publish(&old, |_| Ok(7)).is_err());
    drop(group);
    assert!(
        state
            .wait_for_activation(&label, &token, Duration::ZERO)
            .is_err()
    );
    assert_eq!(before, state.snapshot(&project).unwrap());
    state.slot(&original).unwrap().stage.active().unwrap();
}

#[test]
fn delivery_is_per_label_per_target_per_read_and_cannot_be_replayed() {
    let state = WorkspaceWindows::default();
    let project = ids::new_id().unwrap();
    let same = spec();
    let (mut group, old) = state
        .reserve(&project, &[same.clone(), same.clone()], true, false)
        .unwrap();
    let [a, b] = group.labels.as_slice() else {
        unreachable!()
    };
    let target = &same.target;
    let first = state.delivery(a, target, 7).unwrap().unwrap();
    let next = state.delivery(a, target, 7).unwrap().unwrap();
    let other = state.delivery(b, target, 7).unwrap().unwrap();
    assert!(state.acknowledge(a, &first, target, 7).is_err());
    assert!(state.acknowledge(a, &other, target, 7).is_err());
    assert!(state.acknowledge(a, &next, &spec().target, 7).is_err());
    assert!(state.acknowledge(a, &next, target, 6).is_err());
    state.acknowledge(a, &next, target, 7).unwrap();
    assert!(state.acknowledge(a, &next, target, 7).is_err());
    state.acknowledge(b, &other, target, 7).unwrap();
    state.wait_for_group(&group.labels, Duration::ZERO).unwrap();
    // Reload after the wake-up but before final publication invalidates the proof.
    state.delivery(b, target, 7).unwrap();
    assert!(group.publish(&old, |_| Ok(7)).is_err());
}

#[test]
fn a_stale_saved_revision_aborts_all_views_after_every_acknowledgement() {
    let state = WorkspaceWindows::default();
    let project = ids::new_id().unwrap();
    let original = source(&state, &project);
    let stale = spec();
    let (mut group, old) = state
        .reserve(&project, &[spec(), stale.clone()], true, false)
        .unwrap();
    for label in &group.labels {
        confirm(&state, label);
    }
    assert!(
        group
            .publish(&old, |target| Ok(if target == &stale.target {
                8
            } else {
                7
            }))
            .is_err()
    );
    for label in &group.labels {
        assert!(state.slot(label).unwrap().stage.active().is_err());
    }
    drop(group);
    assert_eq!(state.project_labels(Some(&project)), vec![original]);
}

#[test]
fn publishing_the_group_wakes_waiters_and_only_retires_its_predecessors() {
    let state = WorkspaceWindows::default();
    let project = ids::new_id().unwrap();
    let original = source(&state, &project);
    let (mut group, old) = state
        .reserve(&project, &[spec(), spec()], true, false)
        .unwrap();
    let labels = group.labels.clone();
    let token = confirm(&state, &labels[0]);
    std::thread::scope(|scope| {
        let worker =
            scope.spawn(|| state.wait_for_activation(&labels[0], &token, Duration::from_secs(5)));
        let other = scope.spawn(|| confirm(&state, &labels[1]));
        state
            .wait_for_group(&labels, Duration::from_secs(5))
            .unwrap();
        group.publish(&old, |_| Ok(7)).unwrap();
        other.join().unwrap();
        worker.join().unwrap().unwrap();
    });
    drop(group);
    assert_eq!(state.project_labels(None), labels);
    assert!(state.slot(&original).is_err());
    let target = state.slot(&labels[0]).unwrap().spec.target;
    assert_eq!(state.delivery(&labels[0], &target, 8).unwrap(), None);
    assert!(state.acknowledge(&labels[0], &token, &target, 7).is_err());
}

#[test]
fn closing_a_project_invalidates_an_inflight_replacement() {
    let state = WorkspaceWindows::default();
    let project = ids::new_id().unwrap();
    source(&state, &project);
    let (mut group, old) = state.reserve(&project, &[spec()], true, true).unwrap();
    let label = &group.labels[0];
    let target = state.slot(label).unwrap().spec.target;
    let token = state.delivery(label, &target, 1).unwrap().unwrap();
    assert_eq!(state.detach_project(&project).len(), 2);
    assert!(state.acknowledge(label, &token, &target, 1).is_err());
    assert!(group.publish(&old, |_| Ok(1)).is_err());
    drop(group);
    assert!(state.snapshot(&project).unwrap().is_empty());
}

// Chromium supplies no native window label. Assign each test page one
// pre-reserved slot on the pipe and keep the project and actor in Rust.
#[test]
#[ignore = "driven by tests/workspace-handoff.mjs"]
fn chromium_group() {
    let (mut db, project) = studio_tests::migrated_memory();
    let actor = ids::new_id().unwrap();
    let saved = ["渡口的钟响了🌊", "另一条时间线里的港湾"];
    for (name, text) in ["远山", "长河"].into_iter().zip(saved) {
        let work =
            save::create_work(&mut db, &project, &actor, name, &ids::new_id().unwrap()).unwrap();
        save::save(
            &mut db,
            &project,
            &actor,
            save::Edit {
                document: &work.document_id,
                chapter: Some(&work.chapters[0].id),
                expected: work.revision,
                text,
                command: &ids::new_id().unwrap(),
            },
        )
        .unwrap();
    }
    db.execute_batch("PRAGMA query_only=ON").unwrap();
    let view = || {
        project::project_view(
            &db,
            project::Summary {
                id: project.clone(),
                title: "合成工作空间".into(),
                path: Default::default(),
            },
            &actor,
        )
        .unwrap()
    };
    let specs: Vec<_> = ["远山", "长河"]
        .iter()
        .enumerate()
        .map(|(i, title)| {
            let work = view()
                .works
                .into_iter()
                .find(|work| &work.title == title)
                .unwrap();
            Spec {
                role: if i == 0 {
                    Role::Reference
                } else {
                    Role::Navigator
                },
                target: Target {
                    work_id: work.id,
                    document_id: work.document_id,
                    chapter_id: work.chapters[0].id.clone(),
                },
                placement: None,
            }
        })
        .collect();
    let state = WorkspaceWindows::default();
    let original = source(&state, &project);
    let (group, old) = state.reserve(&project, &specs, true, true).unwrap();
    let labels = group.labels.clone();
    let mut opening = Some(group);
    let reply = |v: Value| {
        println!("VSS_TEST {v}");
        io::stdout().flush().unwrap();
    };
    reply(
        json!({"ready":true,"schema":vss_migration_runner::desktop_development::MAXIMUM_SCHEMA,"labels":labels}),
    );
    for input in io::stdin().lock().lines() {
        let msg: Value = serde_json::from_str(&input.unwrap()).unwrap();
        let args = &msg["args"];
        let command = msg["command"].as_str().unwrap();
        let result = (|| -> Result<Value, String> {
            if command == "check_group" {
                return Ok(json!({
                    "source":state.slot(&original).is_ok(),
                    "prepared":state.wait_for_group(&labels,Duration::ZERO).is_ok(),
                    "targets":state.project_labels(None).len(),
                }));
            }
            if command == "publish_group" {
                let data = view();
                opening
                    .as_mut()
                    .ok_or(DENIED)?
                    .publish(&old, |target| Ok(saved_target(&data, target)?.0.revision))?;
                drop(opening.take());
                return Ok(Value::Null);
            }
            let label = labels
                .get(args["index"].as_u64().unwrap() as usize)
                .ok_or(DENIED)?;
            if !allowed(label, command) {
                return Err(DENIED.into());
            }
            let slot = state.slot(label)?;
            match command {
                "workspace_read_slot" => {
                    let mut content = pane(&view(), &slot.spec, slot.light)?;
                    content.delivery =
                        state.delivery(label, &content.target, content.document_revision)?;
                    Ok(json!(content))
                }
                "workspace_slot_ready" => {
                    let target = serde_json::from_value(args["target"].clone()).unwrap();
                    state.acknowledge(
                        label,
                        args["delivery"].as_str().unwrap(),
                        &target,
                        args["revision"].as_i64().unwrap(),
                    )?;
                    Ok(Value::Null)
                }
                "workspace_slot_status" => Ok(Value::Null),
                _ => Err(DENIED.into()),
            }
        })();
        reply(match result {
            Ok(value) => json!({"id":msg["id"],"value":value}),
            Err(error) => json!({"id":msg["id"],"error":error}),
        });
    }
    assert!(opening.is_none());
    assert_eq!(state.project_labels(Some(&project)), labels);
    assert_eq!(
        db.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
}

#[test]
fn an_activation_timeout_withdraws_even_a_previously_ready_view() {
    let state = WorkspaceWindows::default();
    let project = ids::new_id().unwrap();
    let original = source(&state, &project);
    let (mut group, old) = state.reserve(&project, &[spec()], true, false).unwrap();
    let label = &group.labels[0];
    let token = confirm(&state, label);
    assert!(
        state
            .wait_for_activation(label, &token, Duration::ZERO)
            .is_err()
    );
    assert!(group.publish(&old, |_| Ok(7)).is_err());
    drop(group);
    assert_eq!(state.project_labels(None), vec![original]);
}
