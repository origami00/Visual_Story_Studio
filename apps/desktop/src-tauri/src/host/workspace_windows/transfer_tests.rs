//! Test transport for the editor, one new native slot and the resulting view.
//! Native Window supplies the label in production. This isolated driver allows
//! only the slot just created by the fixture to take part in the handshake.
use super::*;
use crate::{asset_library::fixture::Picker, bootstrap, project, save, studio_tests};
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

#[test]
#[ignore = "driven by tests/workspace-transfer.mjs"]
fn chromium_reader() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("data")).unwrap();
    let path = root.path().join("data/project.sqlite3");
    let project = ids::new_id().unwrap();
    let actor = ids::new_id().unwrap();
    bootstrap::initialize(root.path(), &path, &project, "合成事件项目").unwrap();
    let mut db = studio_tests::migrate_and_connect(root.path(), &path, &project);
    save::create_work(&mut db, &project, &actor, "远山", &ids::new_id().unwrap()).unwrap();
    let mut picker = Picker::default();
    let windows = WorkspaceWindows::default();
    let mut pending: Option<Preparation> = None;
    let reply = |v: Value| {
        println!("VSS_TEST {v}");
        io::stdout().flush().unwrap();
    };
    reply(json!({"ready":true,"schema":vss_migration_runner::desktop_development::MAXIMUM_SCHEMA}));
    for input in io::stdin().lock().lines() {
        let msg: Value = serde_json::from_str(&input.unwrap()).unwrap();
        let command = msg["command"].as_str().unwrap();
        let args = &msg["args"];
        if command == "open_recent" {
            drop(pending.take());
            windows.detach_project(&project);
            drop(db);
            db = studio_tests::connect(&path);
        }
        let operation = (|| -> Result<Value, String> {
            let current = || {
                project::project_view(
                    &db,
                    project::Summary {
                        id: project.clone(),
                        title: "合成事件项目".to_owned(),
                        path: "Synthetic".into(),
                    },
                    &actor,
                )
            };
            match command {
                "workspace_open_slots" => {
                    let request: OpenSlots =
                        serde_json::from_value(args["request"].clone()).map_err(|_| INVALID)?;
                    if request.project_id != project
                        || request.resume.is_none()
                        || pending.is_some()
                    {
                        return Err(INVALID.into());
                    }
                    let (group, old) = request.prepare(&windows, &current()?)?;
                    assert!(old.is_empty());
                    let label = group.labels[0].clone();
                    pending = Some(group);
                    Ok(json!(label))
                }
                "abort_open_fixture" => {
                    drop(pending.take());
                    Ok(json!(windows.snapshot(&project)?.len()))
                }
                "workspace_read_slot" | "workspace_slot_ready" | "workspace_slot_status" => {
                    let label = args["slot"].as_str().ok_or(DENIED)?;
                    if !allowed(label, command) || windows.slot(label)?.project != project {
                        return Err(DENIED.into());
                    }
                    if command == "workspace_read_slot" {
                        return Ok(json!(windows.read_bound(label, &current()?)?));
                    }
                    if command == "workspace_slot_status" {
                        return Ok(Value::Null);
                    }
                    let target =
                        serde_json::from_value(args["target"].clone()).map_err(|_| INVALID)?;
                    windows.acknowledge(
                        label,
                        args["delivery"].as_str().ok_or(INVALID)?,
                        &target,
                        args["revision"].as_i64().ok_or(INVALID)?,
                    )?;
                    let mut group = pending.take().ok_or(DENIED)?;
                    windows.wait_for_group(&group.labels, Duration::ZERO)?;
                    let view = current()?;
                    group.publish(&[], |t| Ok(saved_target(&view, t)?.0.revision))?;
                    assert!(windows.slot(label)?.resume.is_none());
                    Ok(Value::Null)
                }
                _ => studio_tests::invoke(
                    root.path(),
                    &mut picker,
                    &mut db,
                    &project,
                    &actor,
                    command,
                    args,
                ),
            }
        })();
        reply(match operation {
            Ok(value) => json!({"id":msg["id"],"value":value}),
            Err(error) => json!({"id":msg["id"],"error":error}),
        });
    }
    assert!(pending.is_none());
    assert_eq!(
        db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
            .get::<_, i64>(
            0
        ))
        .unwrap(),
        0
    );
}
