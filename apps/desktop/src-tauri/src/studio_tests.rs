//! Test-only stdin/stdout adapter for the Chromium flow in tests/studio-sqlite.mjs.
//! There is no network listener and no path, credentials or SQL in its protocol.
//! The Windows binding, file picker and webview are deliberately outside this test.
mod document_tools;

use crate::{bootstrap, checkpoints, events, history, ids, manuscripts, save, structure_undo};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Write},
    path::Path,
};
use vss_migration_runner::desktop_development;

pub(crate) fn migrate_and_connect(root: &Path, path: &Path, project: &str) -> Connection {
    let ctx = bootstrap::context(root, path, project).unwrap();
    let applied = desktop_development::migrate(&ctx, || Ok(())).unwrap();
    assert_eq!(applied.from_version, 4);
    assert_eq!(applied.to_version, desktop_development::MAXIMUM_SCHEMA);
    assert!(applied.backup.is_some());
    connect(path)
}

pub(crate) fn migrated_memory() -> (Connection, String) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("data/project.sqlite3");
    std::fs::create_dir(temp.path().join("data")).unwrap();
    let seed = ids::new_id().unwrap();
    bootstrap::initialize(temp.path(), &path, &seed, "合成文档源").unwrap();
    let source = migrate_and_connect(temp.path(), &path, &seed);
    let mut db = Connection::open_in_memory().unwrap();
    {
        let backup = rusqlite::backup::Backup::new(&source, &mut db).unwrap();
        assert_eq!(backup.step(-1).unwrap(), rusqlite::backup::StepResult::Done);
    }
    db.execute_batch(
        "PRAGMA foreign_keys=ON;PRAGMA recursive_triggers=ON;PRAGMA trusted_schema=OFF;",
    )
    .unwrap();
    (db, seed)
}

pub(crate) fn connect(path: &Path) -> Connection {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
    db.execute_batch(
        "PRAGMA foreign_keys=ON;PRAGMA recursive_triggers=ON;PRAGMA trusted_schema=OFF;",
    )
    .unwrap();
    db
}

pub(crate) fn invoke(
    root: &Path,
    picker: &mut crate::asset_library::fixture::Picker,
    db: &mut Connection,
    project: &str,
    actor: &str,
    cmd: &str,
    args: &Value,
) -> Result<Value, String> {
    use crate::asset_library::{self, fixture};
    let summary = json!({"id":project,"title":"合成事件项目","path":"Synthetic"});
    let request = &args["request"];
    let scope = match cmd {
        "list_projects" => return Ok(json!([summary])),
        "open_recent" => &args["id"],
        "release_asset_file" => {
            picker.release();
            return Ok(Value::Null);
        }
        "name_version" | "restore_version" => &request["projectId"],
        "merge_sources" | "merge_preview" => &request["projectId"],
        "merge_review" => &request["selection"]["projectId"],
        "merge_commit" => &request["review"]["selection"]["projectId"],
        "import_asset"
        | "preview_asset_playback"
        | "copy_asset_attachment"
        | "mutate_asset_library"
        | "asset_link_targets"
        | "image_map_preview"
        | "atlas_generate_preview"
        | "atlas_commit"
        | "image_map_commit"
        | "character_commit"
        | "worldbook_commit"
        | "stage_creative_draft"
        | "resolve_creative_draft"
        | "restore_screenplay"
        | "save_screenplay"
        | "check_screenplay_save"
        | "preview_export"
        | "save_assembly"
        | "save_variant"
        | "create_variant"
        | "create_node_screenplay"
        | "check_variant_save"
        | "set_primary_variant"
        | "stage_checkpoint"
        | "save_document"
        | "mutate_shot_list"
        | "preview_edit_exchange"
        | "publish_edit_exchange"
        | "verify_edit_exchange_no_clobber_fixture"
        | "save_visual_board"
        | "preview_board_handoff"
        | "publish_board_handoff"
        | "verify_board_handoff_no_clobber_fixture"
        | "mutate_story_usage"
        | "mutate_character_arcs"
        | "mutate_curves"
        | "recheck_narrative_diagnostic"
        | "mutate_timeline_graph"
        | "mutate_event_graph" => &request["projectId"],
        _ => &args["projectId"],
    };
    if scope != project {
        return Err("TARGET_NOT_FOUND".into());
    }
    let document = args["documentId"].as_str().unwrap_or_default();
    let work_id = args["workId"].as_str().unwrap_or_default();
    let view = |db: &Connection| -> Result<Value, String> {
        let summary = crate::project::Summary {
            id: project.to_owned(),
            title: "合成事件项目".into(),
            path: "Synthetic".into(),
        };
        Ok(json!(crate::project::project_view(db, summary, actor)?))
    };
    macro_rules! decode {
        () => {
            &serde_json::from_value(request.clone()).map_err(|_| "COMMAND_INVALID")?
        };
    }
    match cmd {
        "open_recent" | "refresh_project" => view(db),
        "merge_sources" => Ok(json!(crate::advanced_history::sources(
            db,
            project,
            decode!()
        )?)),
        "merge_preview" => Ok(json!(crate::advanced_history::preview(
            db,
            project,
            decode!()
        )?)),
        "merge_review" => Ok(json!(crate::advanced_history::review(
            db,
            project,
            decode!()
        )?)),
        "merge_current" => Ok(json!(crate::advanced_history::current(
            db,
            project,
            &serde_json::from_value(args["target"].clone()).map_err(|_| "COMMAND_INVALID")?
        )?)),
        "merge_commit" => Ok(json!(crate::advanced_history::commit(
            db,
            project,
            actor,
            decode!()
        )?)),

        "open_screenplay" => Ok(json!(crate::screenplay::get(db, project, document)?)),
        "create_screenplay" => Ok(json!(crate::screenplay::create(
            db,
            project,
            actor,
            work_id,
            args["title"].as_str().ok_or("COMMAND_INVALID")?,
            args["commandId"].as_str().ok_or("COMMAND_INVALID")?
        )?)),
        "save_screenplay" => {
            let input: &crate::screenplay::Request = decode!();
            crate::screenplay::save(db, project, actor, input)?;
            Ok(json!(
                crate::screenplay::check(db, project, actor, input)?
                    .ok_or("MIGRATION_COMMIT_UNKNOWN")?
            ))
        }
        "check_screenplay_save" => Ok(json!(crate::screenplay::check(
            db,
            project,
            actor,
            decode!()
        )?)),
        "screenplay_history" => Ok(json!(crate::screenplay_history::list(
            db, project, work_id, document
        )?)),
        "restore_screenplay" => Ok(json!(crate::screenplay_history::restore(
            db,
            project,
            actor,
            decode!()
        )?)),
        "list_creative_drafts" => Ok(json!(crate::creative_recovery::pending(
            db, project, actor
        )?)),
        "stage_creative_draft" => {
            crate::creative_recovery::stage(db, project, actor, decode!())?;
            Ok(Value::Null)
        }
        "resolve_creative_draft" => {
            crate::creative_recovery::resolve(db, project, actor, decode!())?;
            view(db)
        }
        "preview_export"
            if args["token"].is_null() && request["assemblySourceHash"].is_string() =>
        {
            let req: crate::export::Request =
                serde_json::from_value(request.clone()).map_err(|_| "COMMAND_INVALID")?;
            let work = crate::assembly::export::project(db, project, &req)?;
            Ok(json!(crate::export::preview(&work, &req.options, None)?))
        }
        "list_assemblies" => Ok(json!(crate::assembly::list(db, project, work_id)?)),
        "assembly_history" => Ok(json!(crate::assembly::history::list(
            db, project, work_id, document
        )?)),
        "save_assembly" => Ok(json!(crate::assembly::save(db, project, actor, decode!())?)),
        "list_variants" => Ok(json!(crate::variants::list(db, project, work_id)?)),
        "variant_history" => Ok(json!(crate::variants::history(
            db,
            project,
            work_id,
            args["variantId"].as_str().ok_or("COMMAND_INVALID")?
        )?)),
        "create_node_screenplay" => Ok(json!(crate::screenplay::node::create(
            db,
            project,
            actor,
            decode!()
        )?)),
        "create_variant" => Ok(json!(crate::variants::create(
            db,
            project,
            actor,
            decode!()
        )?)),
        "save_variant" => Ok(json!(crate::variants::save(db, project, actor, decode!())?)),
        "check_variant_save" => Ok(json!(crate::variants::check(
            db,
            project,
            actor,
            decode!()
        )?)),
        "set_primary_variant" => Ok(json!(crate::variants::primary(
            db,
            project,
            actor,
            decode!()
        )?)),
        "undo_candidate" => {
            let work = manuscripts::get(db, project, document)?;
            Ok(json!(structure_undo::candidate(db, project, &work)?))
        }
        "name_version" => Ok(json!(history::name_version(
            db,
            project,
            actor,
            history::Named {
                document: request["documentId"].as_str().ok_or("COMMAND_INVALID")?,
                chapter: request["chapterId"].as_str().ok_or("COMMAND_INVALID")?,
                expected: request["expectedRevision"]
                    .as_i64()
                    .ok_or("COMMAND_INVALID")?,
                name: args["name"].as_str().ok_or("COMMAND_INVALID")?,
                note: args["note"].as_str().ok_or("COMMAND_INVALID")?,
                command: request["commandId"].as_str().ok_or("COMMAND_INVALID")?,
            }
        )?)),
        "history_preview" => Ok(json!(history::preview(
            db,
            project,
            actor,
            document,
            args["chapterId"].as_str().ok_or("COMMAND_INVALID")?,
            args["id"].as_str().ok_or("COMMAND_INVALID")?
        )?)),
        "restore_version" => Ok(json!(history::restore_version(
            db,
            project,
            actor,
            history::Restore {
                document: request["documentId"].as_str().ok_or("COMMAND_INVALID")?,
                chapter: request["chapterId"].as_str().ok_or("COMMAND_INVALID")?,
                expected: request["expectedRevision"]
                    .as_i64()
                    .ok_or("COMMAND_INVALID")?,
                id: args["id"].as_str().ok_or("COMMAND_INVALID")?,
                preview: args["preview"].as_str().ok_or("COMMAND_INVALID")?,
                command: request["commandId"].as_str().ok_or("COMMAND_INVALID")?,
            }
        )?)),
        "history_list" => Ok(json!(history::list(
            db,
            project,
            document,
            args["chapterId"].as_str().ok_or("COMMAND_INVALID")?
        )?)),
        "stage_checkpoint" | "save_document" => {
            let edit = save::Edit {
                document: request["documentId"].as_str().ok_or("COMMAND_INVALID")?,
                chapter: request["chapterId"].as_str(),
                expected: request["expectedRevision"]
                    .as_i64()
                    .ok_or("COMMAND_INVALID")?,
                text: request["text"].as_str().ok_or("COMMAND_INVALID")?,
                command: request["commandId"].as_str().ok_or("COMMAND_INVALID")?,
            };
            if cmd == "save_document" {
                Ok(json!(save::save(db, project, actor, edit)?))
            } else {
                checkpoints::stage(db, project, actor, edit)?;
                Ok(Value::Null)
            }
        }
        "structure_read" | "structure_history" | "structure_edit" => {
            crate::project::structure::test_dispatch(db, project, actor, cmd, args)
        }
        "read_character_context" => Ok(json!(crate::characters::context::load(
            db,
            project,
            args["characterId"].as_str().ok_or("COMMAND_INVALID")?
        )?)),
        "character_directory" => Ok(json!(crate::characters::load(db, project)?)),
        "worldbook_directory" => Ok(json!(crate::worldbook::load(db, project)?)),
        "character_commit" => {
            let change = serde_json::from_value(request.clone()).map_err(|_| "COMMAND_INVALID")?;
            Ok(json!(crate::characters::commit(
                db,
                project,
                actor,
                args["documentId"].as_str().ok_or("COMMAND_INVALID")?,
                change
            )?))
        }
        "worldbook_commit" => {
            let change = serde_json::from_value(request.clone()).map_err(|_| "COMMAND_INVALID")?;
            Ok(json!(crate::worldbook::commit(
                db,
                project,
                actor,
                args["documentId"].as_str().ok_or("COMMAND_INVALID")?,
                change
            )?))
        }
        "asset_link_targets" => Ok(json!(asset_library::search_targets(
            db,
            project,
            decode!()
        )?)),
        "read_asset_library" => Ok(json!(asset_library::read(db, project)?)),
        "pick_asset_file" => picker.choose(),
        "import_asset" => Ok(json!(picker.import(db, root, actor, decode!())?)),
        "mutate_asset_library" => Ok(json!(asset_library::mutate(
            db,
            actor,
            decode!(),
            |file| fixture::verify(root, file)
        )?)),
        "preview_asset_playback" => Ok(json!(fixture::playback(db, root, project, decode!())?)),
        "copy_asset_attachment" => {
            let destination = tempfile::tempdir().map_err(|_| "COMMAND_INVALID")?;
            let result =
                fixture::copy_attachment(db, root, project, decode!(), destination.path())?;
            let bytes = std::fs::read(destination.path().join("合成说明.txt"))
                .map_err(|_| "ASSET_NOT_AVAILABLE")?;
            assert_eq!(bytes, "合成天色记录。\n".as_bytes());
            assert_eq!(
                fixture::copy_attachment(db, root, project, decode!(), destination.path())
                    .err()
                    .as_deref(),
                Some("ASSET_COPY_EXISTS")
            );
            Ok(json!(result))
        }
        "preview_asset_image" => Ok(json!(fixture::image(
            db,
            root,
            project,
            args["assetId"].as_str().ok_or("COMMAND_INVALID")?,
            args["versionId"].as_str()
        )?)),
        "image_map_directory" => Ok(json!(crate::maps::load(db, project)?)),
        "image_map_preview" => {
            let req: crate::maps::PreviewRequest =
                serde_json::from_value(request.clone()).map_err(|_| "COMMAND_INVALID")?;
            let (asset, version) = req.image_version();
            fixture::image(db, root, project, asset, Some(version))?;
            Ok(json!(crate::maps::preview(db, project, req)?))
        }
        "atlas_directory" => Ok(json!(crate::atlas::load(db, project)?)),
        "atlas_generate_preview" => {
            let req = serde_json::from_value(request.clone()).map_err(|_| "COMMAND_INVALID")?;
            Ok(json!(crate::atlas::preview(db, project, req)?))
        }
        "atlas_commit" => {
            let req = serde_json::from_value(request.clone()).map_err(|_| "COMMAND_INVALID")?;
            Ok(json!(crate::atlas::commit(
                db,
                project,
                actor,
                document,
                req,
                |tx, a, v| fixture::pin_image(tx, root, project, a, v)
            )?))
        }
        "image_map_commit" => {
            let req: crate::maps::Request =
                serde_json::from_value(request.clone()).map_err(|_| "COMMAND_INVALID")?;
            Ok(json!(crate::maps::commit(
                db,
                project,
                actor,
                document,
                req,
                |tx, asset, version| fixture::pin_image(tx, root, project, asset, version)
            )?))
        }
        "read_character_arcs" => Ok(json!(crate::character_arcs::read(db, project, work_id)?)),
        "preview_edit_exchange"
        | "publish_edit_exchange"
        | "verify_edit_exchange_no_clobber_fixture" => {
            use crate::shots::exchange;
            let req: &exchange::Request = decode!();
            let rendered = exchange::render(db, project, req, |physical, full| {
                fixture::inspect_edit_media(root, physical, full)
            })?;
            if cmd == "preview_edit_exchange" {
                return Ok(json!(rendered.preview));
            }
            let seal = args["seal"].as_str().ok_or("COMMAND_INVALID")?;
            let folder = root.join("synthetic-edit-exchange");
            std::fs::create_dir_all(&folder).map_err(|_| "EDIT_EXCHANGE_IO")?;
            let duplicate = if cmd == "verify_edit_exchange_no_clobber_fixture" {
                let name = rendered
                    .preview
                    .file_name
                    .as_deref()
                    .ok_or("EDIT_EXCHANGE_IO")?;
                let path = folder.join(name);
                let bytes = std::fs::read(&path).map_err(|_| "EDIT_EXCHANGE_IO")?;
                Some((path, bytes))
            } else {
                None
            };
            #[cfg(windows)]
            let result = rendered.publish(&crate::folder::FolderGuard::open(&folder)?, seal);
            #[cfg(not(windows))]
            let result = (|| -> Result<String, String> {
                let (name, bytes) = rendered.into_publication(seal)?;
                let mut file =
                    tempfile::NamedTempFile::new_in(&folder).map_err(|_| "EDIT_EXCHANGE_IO")?;
                file.write_all(&bytes).map_err(|_| "EDIT_EXCHANGE_IO")?;
                file.as_file().sync_all().map_err(|_| "EDIT_EXCHANGE_IO")?;
                file.persist_noclobber(folder.join(&name))
                    .map_err(|_| "EDIT_EXCHANGE_IO")?;
                Ok(name)
            })();
            if let Some((path, original)) = duplicate {
                if result.err().as_deref() != Some("EDIT_EXCHANGE_IO")
                    || std::fs::read(path).map_err(|_| "EDIT_EXCHANGE_IO")? != original
                {
                    return Err("EDIT_EXCHANGE_NO_CLOBBER_FAILED".into());
                }
                return Ok(json!(true));
            }
            Ok(json!(result?))
        }
        "reopen_edit_exchange_fixture" => {
            let name = args["name"].as_str().ok_or("COMMAND_INVALID")?;
            let digest = name
                .strip_prefix("edit-timeline-")
                .and_then(|value| value.strip_suffix(".otio"))
                .filter(|value| {
                    value.len() == 20 && value.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
                })
                .ok_or("COMMAND_INVALID")?;
            let file = root
                .join("synthetic-edit-exchange")
                .join(format!("edit-timeline-{digest}.otio"));
            let content = std::fs::read_to_string(file).map_err(|_| "EDIT_EXCHANGE_IO")?;
            Ok(json!(content))
        }
        "read_shot_list" => Ok(json!(crate::shots::read(db, project, work_id)?)),
        "mutate_shot_list" => Ok(json!(crate::shots::mutate(
            db,
            project,
            actor,
            decode!(),
            |tx, a, v| fixture::pin_version(tx, root, project, a, v)
        )?)),
        "preview_board_handoff"
        | "publish_board_handoff"
        | "verify_board_handoff_no_clobber_fixture" => {
            use crate::boards::handoff;
            let req: &handoff::Request = decode!();
            let rendered = handoff::render(db, project, req, |tx, asset, version| {
                fixture::handoff_image(tx, root, project, asset, version)
            })?;
            if cmd == "preview_board_handoff" {
                return Ok(json!(rendered.preview));
            }
            let seal = args["seal"].as_str().ok_or("COMMAND_INVALID")?;
            let folder = root.join("synthetic-board-delivery");
            std::fs::create_dir_all(&folder).map_err(|_| "BOARD_HANDOFF_IO")?;
            let duplicate = if cmd == "verify_board_handoff_no_clobber_fixture" {
                let name = rendered
                    .preview
                    .file_name
                    .as_deref()
                    .ok_or("BOARD_HANDOFF_IO")?;
                let path = folder.join(name);
                let original = std::fs::read(&path).map_err(|_| "BOARD_HANDOFF_IO")?;
                Some((path, original))
            } else {
                None
            };
            #[cfg(windows)]
            let result = rendered.publish(&crate::folder::FolderGuard::open(&folder)?, seal);
            #[cfg(not(windows))]
            let result = (|| -> Result<String, String> {
                let (name, bytes) = rendered.into_publication(seal)?;
                let mut file =
                    tempfile::NamedTempFile::new_in(&folder).map_err(|_| "BOARD_HANDOFF_IO")?;
                file.write_all(&bytes).map_err(|_| "BOARD_HANDOFF_IO")?;
                file.as_file().sync_all().map_err(|_| "BOARD_HANDOFF_IO")?;
                file.persist_noclobber(folder.join(&name))
                    .map_err(|_| "BOARD_HANDOFF_IO")?;
                Ok(name)
            })();
            if let Some((path, original)) = duplicate {
                if result.err().as_deref() != Some("BOARD_HANDOFF_IO")
                    || std::fs::read(path).map_err(|_| "BOARD_HANDOFF_IO")? != original
                {
                    return Err("BOARD_HANDOFF_NO_CLOBBER_FAILED".into());
                }
                return Ok(json!(true));
            }
            Ok(json!(result?))
        }
        "reopen_board_handoff_fixture" => {
            let name = args["name"].as_str().ok_or("COMMAND_INVALID")?;
            let digest = name
                .strip_prefix("storyboard-")
                .and_then(|value| value.strip_suffix(".html"))
                .filter(|value| {
                    value.len() == 20 && value.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
                })
                .ok_or("COMMAND_INVALID")?;
            let file = root
                .join("synthetic-board-delivery")
                .join(format!("storyboard-{digest}.html"));
            let content = std::fs::read_to_string(file).map_err(|_| "BOARD_HANDOFF_IO")?;
            Ok(json!(content))
        }
        "read_visual_boards" => Ok(json!(crate::boards::read(db, project, work_id)?)),
        "save_visual_board" => Ok(json!(crate::boards::save(
            db,
            project,
            actor,
            decode!(),
            |tx, asset, version| fixture::pin_image(tx, root, project, asset, version)
        )?)),
        "mutate_character_arcs" => Ok(json!(crate::character_arcs::mutate(db, actor, decode!())?)),
        "read_curves" => Ok(json!(crate::curves::read(db, project, document, work_id)?)),
        "mutate_curves" => Ok(json!(crate::curves::mutate(
            db,
            project,
            actor,
            decode!(),
            || Ok(())
        )?)),
        "preview_curve_history" => Ok(json!(crate::curves::preview(
            db,
            project,
            document,
            work_id,
            args["id"].as_str().ok_or("COMMAND_INVALID")?
        )?)),
        "read_temporal_proof" => Ok(json!(crate::timelines::proof::read(db, project, document)?)),
        "read_timeline_graph" => Ok(json!(crate::timelines::read(db, project)?)),
        "mutate_timeline_graph" => {
            let change = serde_json::from_value(request.clone()).map_err(|_| "COMMAND_INVALID")?;
            Ok(json!(crate::timelines::mutate(db, actor, &change)?))
        }
        "read_story_usage" => Ok(json!(crate::presentations::load(
            db,
            project,
            args["documentId"].as_str().ok_or("COMMAND_INVALID")?
        )?)),
        "mutate_story_usage" => {
            let change = serde_json::from_value(request.clone()).map_err(|_| "COMMAND_INVALID")?;
            Ok(json!(crate::presentations::mutate(
                db,
                project,
                actor,
                &change,
                || Ok(())
            )?))
        }
        "read_narrative_diagnostics" => Ok(json!(crate::narrative_diagnostics::read(
            db, project, document, work_id
        )?)),
        "recheck_narrative_diagnostic" => {
            let request = serde_json::from_value(request.clone()).map_err(|_| "COMMAND_INVALID")?;
            Ok(json!(crate::narrative_diagnostics::recheck(
                db, project, &request
            )?))
        }
        "read_event_graph" => Ok(json!(events::read(db, project)?)),
        "mutate_event_graph" => {
            let action = serde_json::from_value(request.clone()).map_err(|_| "COMMAND_INVALID")?;
            Ok(json!(events::mutate(db, project, actor, &action)?))
        }
        _ => Err("UNSUPPORTED_TEST_COMMAND".into()),
    }
}

#[test]
#[ignore = "interactive synthetic transport driven by node tests/studio-sqlite.mjs"]
fn chromium_transport() {
    serve_seeded(|_, _, _, _| {});
}

#[test]
#[ignore = "interactive synthetic transport driven by node tests/studio-playback.mjs"]
fn chromium_playback_transport() {
    run_chromium_transport(
        crate::asset_library::fixture::Picker::playback(),
        |_, _, _, _| {},
    );
}

pub(crate) fn serve_seeded(seed: impl FnOnce(&mut Connection, &str, &str, &manuscripts::Work)) {
    run_chromium_transport(crate::asset_library::fixture::Picker::default(), seed);
}
fn run_chromium_transport(
    mut picker: crate::asset_library::fixture::Picker,
    seed: impl FnOnce(&mut Connection, &str, &str, &manuscripts::Work),
) {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("data")).unwrap();
    let path = root.path().join("data/project.sqlite3");
    let project = ids::new_id().unwrap();
    let actor = ids::new_id().unwrap();
    bootstrap::initialize(root.path(), &path, &project, "合成事件项目").unwrap();
    let mut db = migrate_and_connect(root.path(), &path, &project);
    let verify = || {
        let ctx = bootstrap::context(root.path(), &path, &project).unwrap();
        let result = desktop_development::verify(&ctx, || Ok(())).unwrap();
        assert_eq!(result.version, desktop_development::MAXIMUM_SCHEMA);
    };
    let first =
        save::create_work(&mut db, &project, &actor, "远山", &ids::new_id().unwrap()).unwrap();
    seed(&mut db, &project, &actor, &first);
    let reply = |data: Value| {
        println!("VSS_TEST {data}");
        io::stdout().flush().unwrap();
    };
    reply(json!({"ready":true,"schema":desktop_development::MAXIMUM_SCHEMA}));
    let mut tools = document_tools::DocumentTools::default();
    for input in io::stdin().lock().lines() {
        let msg: Value = serde_json::from_str(&input.unwrap()).unwrap();
        let cmd = msg["command"].as_str().unwrap();
        if cmd == "open_recent" {
            picker.release();
            drop(db);
            verify();
            db = connect(&path);
        }
        let args = &msg["args"];
        let operation = tools
            .dispatch(&mut db, &project, &actor, cmd, args)
            .unwrap_or_else(|| {
                invoke(
                    root.path(),
                    &mut picker,
                    &mut db,
                    &project,
                    &actor,
                    cmd,
                    args,
                )
            });
        let mut result = match operation {
            Ok(value) => json!({"value":value}),
            Err(code) => json!({"error":code}),
        };
        result["id"] = msg["id"].clone();
        reply(result);
    }
    drop(db);
    verify();
}

#[test]
fn windows_evidence_oracle_matches_every_migration_and_checksum() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("synthetic.sqlite");
    let project = ids::new_id().unwrap();
    bootstrap::initialize(root.path(), &path, &project, "校验清单").unwrap();
    let db = migrate_and_connect(root.path(), &path, &project);
    let actual = db.prepare("SELECT version,migration_name,checksum FROM schema_migrations WHERE execution_state='applied' ORDER BY version").unwrap()
        .query_map([], |row| Ok((row.get::<_,i64>(0)?,row.get::<_,String>(1)?,row.get::<_,String>(2)?))).unwrap()
        .collect::<rusqlite::Result<Vec<_>>>().unwrap();
    let pinned: Value =
        serde_json::from_str(include_str!("../../tests/development-lineage.json")).unwrap();
    assert_eq!(json!(actual), pinned);
}
