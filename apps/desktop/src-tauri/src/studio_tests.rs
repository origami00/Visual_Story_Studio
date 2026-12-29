//! Test-only stdin/stdout adapter for the Chromium flow in tests/studio-sqlite.mjs.
//! There is no network listener and no path, credentials or SQL in its protocol.
//! The Windows binding, file picker and webview are deliberately outside this test.
mod document_tools;
#[cfg(not(windows))]
#[path = "project/backup/schema027_sqlite_tests.rs"]
mod schema027_sqlite_tests;

use crate::{bootstrap, checkpoints, events, history, ids, manuscripts, save, structure_undo};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Write},
    path::Path,
};
use vss_migration_runner::desktop_development;
#[path = "history_pack_fixture.rs"]
mod history_pack_fixture;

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
    invoke_with_search(
        root,
        picker,
        db,
        &crate::project_search::runtime::SearchState::default(),
        (project, actor),
        cmd,
        args,
    )
}

fn invoke_with_search(
    root: &Path,
    picker: &mut crate::asset_library::fixture::Picker,
    db: &mut Connection,
    search: &crate::project_search::runtime::SearchState,
    identity: (&str, &str),
    cmd: &str,
    args: &Value,
) -> Result<Value, String> {
    use crate::asset_library::{self, fixture};
    let (project, actor) = identity;
    if cmd.starts_with("history_pack_") {
        return history_pack_fixture::invoke(root, db, project, cmd, args);
    }
    if matches!(
        cmd,
        "preview_shot_subtitles" | "publish_shot_subtitles" | "reopen_shot_subtitles_fixture"
    ) {
        return crate::shots::subtitles::fixture_dispatch(root, db, project, cmd, args);
    }
    let summary = json!({"id":project,"title":"合成事件项目","path":"Synthetic"});
    let request = &args["request"];
    let scope = match cmd {
        "project_search_catalog" => &args["scope"]["projectId"],
        "project_search"
        | "project_search_page"
        | "project_search_resolve"
        | "project_search_follow" => &request["projectId"],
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
        | "restore_asset_file"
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
        | "test_verbatim_digest"
        | "test_verbatim_compare"
        | "save_assembly"
        | "save_variant"
        | "create_variant"
        | "variant_origin"
        | "mutate_node_screenplay_lifecycle"
        | "create_node_screenplay"
        | "check_variant_save"
        | "set_primary_variant"
        | "stage_checkpoint"
        | "save_document"
        | "check_document_save"
        | "writing_activity"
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
        | "mutate_work_relation"
        | "create_prompt_task"
        | "mutate_project_workspace"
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
    if cmd == "test_search_script_status" {
        let document = args["documentId"].as_str().ok_or("COMMAND_INVALID")?;
        let (variant,node):(String,String)=db.query_row("SELECT l.content_variant_id,l.node_id FROM document_node_links l JOIN documents d ON d.id=l.document_id JOIN works w ON w.id=d.work_id WHERE d.id=?1 AND w.project_id=?2 AND d.document_type='screenplay' AND json_extract(d.settings_json,'$.vss_node_screenplay')=1",rusqlite::params![document,project],|row|Ok((row.get(0)?,row.get(1)?))).map_err(|_|"TARGET_NOT_FOUND")?;
        let status = if args["archived"] == true {
            "archived"
        } else {
            "draft"
        };
        let tx = db.transaction().unwrap();
        tx.execute(
            "UPDATE documents SET status=?1,revision=revision+1 WHERE id=?2",
            rusqlite::params![status, document],
        )
        .unwrap();
        tx.execute(
            "UPDATE content_variants SET status=?1,revision=revision+1 WHERE id=?2",
            rusqlite::params![status, variant],
        )
        .unwrap();
        tx.execute(
            "UPDATE story_nodes SET revision=revision+1 WHERE id=?1",
            [node],
        )
        .unwrap();
        tx.commit().unwrap();
        return Ok(Value::Null);
    }
    if cmd == "test_search_second_document" {
        let work_id = args["workId"].as_str().ok_or("COMMAND_INVALID")?;
        if !manuscripts::list(db, project)?
            .0
            .iter()
            .any(|work| work.id == work_id)
        {
            return Err("TARGET_NOT_FOUND".into());
        }
        let document = ids::new_id()?;
        let block = ids::new_id()?;
        let item = ids::new_id()?;
        let tx = db.transaction().unwrap();
        tx.execute("INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES(?1,?2,'检索副稿',1,1)",rusqlite::params![document,work_id]).unwrap();
        tx.execute("INSERT INTO content_blocks(id,origin_document_id,owner_document_id,block_type,content_json,created_at,updated_at) VALUES(?1,?2,?2,'vss.plain_text.v1',?3,1,1)",rusqlite::params![block,document,json!({"text":"🌊副稿\r\n副稿精确定位灯塔。"}).to_string()]).unwrap();
        tx.execute("INSERT INTO document_items(id,document_id,item_type,standalone_content_block_id,created_at,updated_at) VALUES(?1,?2,'standalone_content',?3,1,1)",rusqlite::params![item,document,block]).unwrap();
        tx.commit().unwrap();
        return Ok(json!({"documentId":document,"chapterId":item}));
    }
    if cmd == "test_search_seed" {
        let source = manuscripts::list(db, project)?
            .0
            .into_iter()
            .next()
            .ok_or("TARGET_NOT_FOUND")?;
        let work = save::create_work(db, project, actor, "检索目标作品", &ids::new_id()?)?;
        save::save(
            db,
            project,
            actor,
            save::Edit {
                document: &work.document_id,
                chapter: Some(&work.chapters[0].id),
                expected: work.revision,
                text: "🌊甲\r\n这里是合成检索灯塔。\n第二行仍在。",
                command: &ids::new_id()?,
            },
        )?;
        let current = manuscripts::get(db, project, &work.document_id)?;
        crate::chapters::edit(
            db,
            project,
            actor,
            crate::chapters::Request {
                document: &work.document_id,
                expected: current.revision,
                id: &current.chapters[0].id,
                action: &crate::chapters::ChapterAction::Create {
                    title: "可见备用章".into(),
                },
                command: &ids::new_id()?,
            },
        )?;
        let a = ids::new_id()?;
        let character = ids::new_id()?;
        let world = ids::new_id()?;
        let other_world = ids::new_id()?;
        let lore = ids::new_id()?;
        let other_lore = ids::new_id()?;
        let event = ids::new_id()?;
        let timeline = ids::new_id()?;
        let rule = ids::new_id()?;
        for id in [&a, &character] {
            db.execute("INSERT INTO characters(id,project_id,name,description,character_type,metadata_json,created_at,updated_at) VALUES(?1,?2,'同名旅人',?3,'人物','{\"aliases\":[\"检索别名\"],\"profile\":{\"goal\":\"档案目标\"}}',0,0)",rusqlite::params![id,project,if id==&character{"记号🌊\r\n人物精确定位片段。"}else{"不是此处的档案。"}]).unwrap();
        }
        db.execute("INSERT INTO character_work_links(id,project_id,character_id,work_id,usage_role,role_description,created_at,updated_at) VALUES(?1,?2,?3,?4,'访客','在目标作品中出现',0,0)",rusqlite::params![ids::new_id()?,project,character,work.id]).unwrap();
        for (id, name) in [(&world, "检索原世界"), (&other_world, "检索平行世界")] {
            db.execute("INSERT INTO worlds(id,project_id,name,world_type,description,created_at,updated_at) VALUES(?1,?2,?3,'parallel','世界精确定位片段',0,0)",rusqlite::params![id,project,name]).unwrap();
        }
        for (id, world_id, name) in [
            (&lore, &world, "检索设定源"),
            (&other_lore, &other_world, "检索设定终点"),
        ] {
            db.execute("INSERT INTO lore_entities(id,project_id,world_id,entity_type,name,description,metadata_json,created_at,updated_at) VALUES(?1,?2,?3,'地点',?4,'设定精确定位片段','{\"attributes\":[{\"name\":\"方向\",\"value\":\"属性定位片段\"}],\"sources\":[\"来源定位片段\"]}',0,0)",rusqlite::params![id,project,world_id,name]).unwrap();
        }
        db.execute("INSERT INTO lore_relations(id,project_id,source_entity_id,target_entity_id,relation_type,description,created_at,updated_at) VALUES(?1,?2,?3,?4,'对应地点','有记录的跨世界对应',0,0)",rusqlite::params![ids::new_id()?,project,lore,other_lore]).unwrap();
        db.execute("INSERT INTO story_events(id,project_id,title,description,event_category,importance,narrative_functions_json,created_at,updated_at) VALUES(?1,?2,'检索事件','事件精确定位片段','来信',3,'[]',0,0)",rusqlite::params![event,project]).unwrap();
        db.execute("INSERT INTO timelines(id,project_id,world_id,name,time_model,description,created_at,updated_at) VALUES(?1,?2,?3,'检索时间线','linear','时间线精确定位片段',0,0)",rusqlite::params![timeline,project,world]).unwrap();
        db.execute("INSERT INTO setting_rules(id,project_id,rule_scope,rule_set_id,name,description,inheritance_mode,created_at,updated_at) VALUES(?1,?2,'project','检索规则组','检索规则','规则精确定位片段','inherit',0,0)",rusqlite::params![rule,project]).unwrap();
        return Ok(
            json!({"sourceDocumentId":source.document_id,"targetWorkId":work.id,"targetDocumentId":work.document_id,"targetChapterId":work.chapters[0].id,"characterId":character,"worldId":world,"otherWorldId":other_world,"loreId":lore,"eventId":event,"timelineId":timeline,"ruleId":rule}),
        );
    }
    if cmd == "test_save_fault" {
        // Fail after the manuscript update and checkpoint retirement but before
        // the receipt is sealed. The entire chapter transaction must roll back.
        if args["enabled"] == true {
            db.execute_batch(
                "CREATE TEMP TRIGGER reject_chapter_save BEFORE INSERT ON command_receipts
                 WHEN NEW.command_type='chapter.save'
                 BEGIN SELECT RAISE(ABORT,'synthetic receipt failure'); END;",
            )
            .unwrap();
        } else {
            db.execute_batch("DROP TRIGGER IF EXISTS temp.reject_chapter_save;")
                .unwrap();
        }
        return Ok(Value::Null);
    }
    if cmd == "test_search_fault" {
        if args["enabled"] == true {
            db.execute_batch("CREATE TEMP TRIGGER search_fail_update BEFORE UPDATE OF content_json ON content_blocks BEGIN SELECT RAISE(ABORT,'synthetic save failure');END;CREATE TEMP TRIGGER search_fail_insert BEFORE INSERT ON content_blocks BEGIN SELECT RAISE(ABORT,'synthetic save failure');END;").unwrap();
        } else {
            db.execute_batch("DROP TRIGGER IF EXISTS temp.search_fail_update;DROP TRIGGER IF EXISTS temp.search_fail_insert;").unwrap();
        }
        return Ok(Value::Null);
    }
    if cmd == "test_search_change" {
        let work = manuscripts::get(
            db,
            project,
            args["documentId"].as_str().ok_or("COMMAND_INVALID")?,
        )?;
        save::save(
            db,
            project,
            actor,
            save::Edit {
                document: &work.document_id,
                chapter: Some(&work.chapters[0].id),
                expected: work.revision,
                text: "🌊新的开头。\r\n合成检索灯塔已经变化。",
                command: &ids::new_id()?,
            },
        )?;
        return Ok(Value::Null);
    }
    if cmd == "test_search_hide" {
        let document = args["documentId"].as_str().ok_or("COMMAND_INVALID")?;
        let current = manuscripts::get(db, project, document)?;
        let action = if args["enabled"] == true {
            crate::chapters::ChapterAction::Archive
        } else {
            crate::chapters::ChapterAction::Restore
        };
        crate::chapters::edit(
            db,
            project,
            actor,
            crate::chapters::Request {
                document,
                expected: current.revision,
                id: args["chapterId"].as_str().ok_or("COMMAND_INVALID")?,
                action: &action,
                command: &ids::new_id()?,
            },
        )?;
        return Ok(Value::Null);
    }
    if cmd == "test_search_archive" {
        db.execute(
            "UPDATE works SET archived_at=?1,revision=revision+1 WHERE id=?2 AND project_id=?3",
            rusqlite::params![
                ids::now_ms(),
                args["workId"].as_str().ok_or("COMMAND_INVALID")?,
                project
            ],
        )
        .unwrap();
        return Ok(Value::Null);
    }
    if cmd.starts_with("project_search") {
        use crate::project_search::{self as service, *};
        fn encoded<T: serde::Serialize>(result: Result<T, String>) -> Result<Value, String> {
            result.map(|data| serde_json::to_value(data).unwrap())
        }
        return match cmd {
            "project_search_catalog" => encoded(service::catalog(
                db,
                &serde_json::from_value(args["scope"].clone()).unwrap(),
            )),
            "project_search" => {
                let query: Query = serde_json::from_value(request.clone()).unwrap();
                let ticket = search.begin(project, &query.request_id)?;
                let _connection = search.attach(&ticket, db)?;
                encoded(
                    service::capture(db, query, &ticket.flag)
                        .and_then(|data| search.publish(&ticket, data)),
                )
            }
            "project_search_page" => {
                let data = search.get(project, request["snapshotId"].as_str().unwrap())?;
                encoded(data.page(request["offset"].as_u64().unwrap() as usize))
            }
            "project_search_resolve" => {
                let data = search.get(project, request["snapshotId"].as_str().unwrap())?;
                let _reader = search.reader(&data, db)?;
                encoded(service::resolve(
                    db,
                    &data,
                    request["hitId"].as_str().unwrap(),
                ))
            }
            "project_search_follow" => {
                let data = search.get(project, request["snapshotId"].as_str().unwrap())?;
                let _reader = search.reader(&data, db)?;
                encoded(service::follow(
                    db,
                    &data,
                    request["hitId"].as_str().unwrap(),
                    request["referenceId"].as_str().unwrap(),
                ))
            }
            "project_search_return" => {
                let data = search.get(project, args["snapshotId"].as_str().unwrap())?;
                encoded(service::origin(db, &data))
            }
            "project_search_cancel" => {
                encoded(search.cancel(project, args["requestId"].as_str().unwrap()))
            }
            "project_search_release" => {
                search.release(project, args["snapshotId"].as_str().unwrap())?;
                Ok(Value::Null)
            }
            _ => Err("UNSUPPORTED_TEST_COMMAND".into()),
        };
    }
    match cmd {
        "open_recent" | "refresh_project" => view(db),
        // Acknowledge only this synthetic project. The next open_recent
        // drops the connection, checks the on-disk file and reconnects.
        "close_project" => Ok(Value::Null),
        // Replace only the Windows chooser with synthetic in-memory bytes.
        // Decode, import, project readback and reopen use application code.
        "choose_manuscript_source" => {
            if let Some(text) = args["testManuscriptUtf8"].as_str() {
                return Ok(json!(crate::manuscript_source::read(
                    Path::new("潮痕.txt"),
                    text.len() as u64,
                    text.as_bytes()
                )?));
            }
            let text = "# 河堤上的信箱\r\n　末班船离岸时，灯塔闪了三下。\n\r\n# 回信\r林遥把信装进旧船票，写下明天的潮汐。\r\n";
            let mut raw = vec![0xff, 0xfe];
            raw.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
            Ok(json!(crate::manuscript_source::read(
                Path::new("退潮之前.md"),
                raw.len() as u64,
                raw.as_slice()
            )?))
        }
        "import_manuscript" => Ok(json!(save::import_manuscript(
            db,
            project,
            actor,
            decode!()
        )?)),
        // Run the real transaction. Only the Windows folder guard is absent.
        "replace_chapters" => Ok(json!(crate::project::replace::transaction(
            db,
            project,
            actor,
            decode!(),
            || Ok(())
        )?)),
        "project_workspace_directory" => Ok(json!(crate::project_workspaces::load(
            db, project, document
        )?)),
        "mutate_project_workspace" => Ok(json!(crate::project_workspaces::commit(
            db,
            project,
            actor,
            decode!()
        )?)),
        "edit_chapters" => {
            let action: crate::chapters::ChapterAction =
                serde_json::from_value(args["action"].clone()).map_err(|_| "COMMAND_INVALID")?;
            Ok(json!(crate::chapters::edit(
                db,
                project,
                actor,
                crate::chapters::Request {
                    document,
                    expected: args["expectedRevision"].as_i64().ok_or("COMMAND_INVALID")?,
                    id: args["chapterId"].as_str().ok_or("COMMAND_INVALID")?,
                    action: &action,
                    command: args["commandId"].as_str().ok_or("COMMAND_INVALID")?,
                },
            )?))
        }
        "prompt_task_directory" => Ok(json!(crate::prompt_tasks::load(db, project, document)?)),
        "create_prompt_task" => Ok(json!(crate::prompt_tasks::commit(
            db,
            project,
            actor,
            decode!()
        )?)),
        "work_relation_directory" => Ok(json!(crate::work_relations::load(db, project, document)?)),
        "mutate_work_relation" => Ok(json!(crate::work_relations::commit(
            db,
            project,
            actor,
            decode!()
        )?)),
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
        "preview_export" | "test_verbatim_digest" | "test_verbatim_compare"
            if args["token"].is_null() =>
        {
            let req: crate::export::Request =
                serde_json::from_value(request.clone()).map_err(|_| "COMMAND_INVALID")?;
            let work = if req.assembly_source_hash.is_some() {
                crate::assembly::export::project(db, project, &req)?
            } else {
                crate::project::Project::fixture_export_work(db, project, actor, &req)?
            };
            // The test pipe can compare actual, freshly rendered bytes. No
            // folder token, path or write operation is exposed by this check.
            if cmd == "test_verbatim_digest" {
                let (bytes, sha256) = crate::export::fixture_verbatim_digest(&work, &req.options)?;
                return Ok(json!({ "bytes": bytes, "sha256": sha256 }));
            }
            if cmd == "test_verbatim_compare" {
                if args.get("token") != Some(&Value::Null)
                    || args.as_object().is_none_or(|a| a.len() != 3)
                {
                    return Err("COMMAND_INVALID".into());
                }
                let existing = args["existing"].as_str().ok_or("COMMAND_INVALID")?;
                return Ok(json!(crate::export::fixture_verbatim_compare(
                    &work,
                    &req.options,
                    existing
                )?));
            }
            if !args["review"].is_null() {
                let cursor = serde_json::from_value(args["review"].clone())
                    .map_err(|_| "COMMAND_INVALID")?;
                return Ok(json!(crate::export::review::read(
                    &work,
                    &req.options,
                    cursor
                )?));
            }
            Ok(json!(crate::export::preview(&work, &req.options, None)?))
        }
        "list_assemblies" => Ok(json!(crate::assembly::list(db, project, work_id)?)),
        "assembly_history" => Ok(json!(crate::assembly::history::list(
            db, project, work_id, document
        )?)),
        "save_assembly" => Ok(json!(crate::assembly::save(db, project, actor, decode!())?)),
        "list_variants" => Ok(json!(crate::variants::list(db, project, work_id)?)),
        "variant_origin" => {
            let tx = db.unchecked_transaction().map_err(crate::save::sql_error)?;
            let result = crate::variants::origins::inspect(&tx, project, decode!())?;
            tx.commit().map_err(crate::save::sql_error)?;
            Ok(json!(result))
        }
        "variant_history" => Ok(json!(crate::variants::history(
            db,
            project,
            work_id,
            args["variantId"].as_str().ok_or("COMMAND_INVALID")?
        )?)),
        "list_node_screenplays" => Ok(json!(crate::screenplay::node::lifecycle::list(
            db, project, work_id
        )?)),
        "mutate_node_screenplay_lifecycle" => Ok(json!(
            crate::screenplay::node::lifecycle::mutate(db, project, actor, decode!())?
        )),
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
        "resolve_draft" => Ok(json!(history::resolve_draft(
            db,
            project,
            actor,
            decode!()
        )?)),
        "history_list" => Ok(json!(history::list(
            db,
            project,
            document,
            args["chapterId"].as_str().ok_or("COMMAND_INVALID")?
        )?)),
        "writing_activity" => {
            let query = serde_json::from_value(request.clone()).map_err(|_| "COMMAND_INVALID")?;
            let tx = db.unchecked_transaction().map_err(save::sql_error)?;
            let report = crate::writing_activity::report(&tx, project, actor, query)?;
            tx.commit().map_err(save::sql_error)?;
            Ok(json!(report))
        }
        "change_annotation" => Ok(json!(crate::annotations::change(
            db,
            project,
            actor,
            serde_json::from_value(request.clone()).map_err(|_| "COMMAND_INVALID")?,
        )?)),
        "list_annotations" => Ok(json!(crate::annotations::list(
            db,
            project,
            actor,
            &crate::annotations::Scope {
                work_id: work_id.to_owned(),
                document_id: document.to_owned(),
                expected_revision: args["expectedRevision"].as_i64().ok_or("COMMAND_INVALID")?,
            }
        )?)),
        "stage_checkpoint" | "save_document" | "check_document_save" => {
            let edit = save::Edit {
                document: request["documentId"].as_str().ok_or("COMMAND_INVALID")?,
                chapter: request["chapterId"].as_str(),
                expected: request["expectedRevision"]
                    .as_i64()
                    .ok_or("COMMAND_INVALID")?,
                text: request["text"].as_str().ok_or("COMMAND_INVALID")?,
                command: request["commandId"].as_str().ok_or("COMMAND_INVALID")?,
            };
            match cmd {
                "check_document_save" => Ok(json!(save::check(
                    db,
                    project,
                    actor,
                    edit,
                    args["previous"].as_str().ok_or("COMMAND_INVALID")?,
                )?)),
                "save_document" => Ok(json!(save::save(db, project, actor, edit)?)),
                _ => {
                    checkpoints::stage(db, project, actor, edit)?;
                    Ok(Value::Null)
                }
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
        "list_works" => Ok(json!(crate::project::works::test_list(
            db,
            project,
            args["query"].as_str().unwrap_or("")
        )?)),
        "character_directory" => Ok(json!(crate::characters::load(db, project)?)),
        "worldbook_trace" => Ok(json!(crate::worldbook::trace::load(
            db,
            project,
            actor,
            args["documentId"].as_str().ok_or("COMMAND_INVALID")?,
            serde_json::from_value(args["kind"].clone()).map_err(|_| "COMMAND_INVALID")?,
            args["id"].as_str()
        )?)),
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
        "restore_asset_file" => Ok(json!(picker.restore(db, root, actor, decode!())?)),
        "test_lose_asset_fixture" => {
            fixture::simulate_missing(
                db,
                root,
                project,
                args["assetId"].as_str().ok_or("COMMAND_INVALID")?,
                args["versionId"].as_str().ok_or("COMMAND_INVALID")?,
            )?;
            Ok(Value::Null)
        }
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
        "read_visual_boards" => Ok(json!(crate::boards::read(
            db,
            project,
            work_id,
            args["referenceBoardId"].as_str()
        )?)),
        "save_visual_board" => Ok(json!(crate::boards::save(
            db,
            project,
            actor,
            decode!(),
            |tx, asset, version| fixture::pin_image(tx, root, project, asset, version)
        )?)),
        "mutate_character_arcs" => Ok(json!(crate::character_arcs::mutate(db, actor, decode!())?)),
        "read_curve_evidence" => Ok(json!(crate::curves::evidence::load(
            db,
            project,
            document,
            work_id,
            args["seriesId"].as_str().ok_or("COMMAND_INVALID")?,
            args["characterId"].as_str()
        )?)),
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
fn verbatim_compare_uses_only_the_saved_selected_order_and_has_no_file_capability() {
    let (mut db, project) = migrated_memory();
    let actor = ids::new_id().unwrap();
    let root = tempfile::tempdir().unwrap();
    let mut picker = crate::asset_library::fixture::Picker::default();
    let work = save::import_manuscript(
        &mut db,
        &project,
        &actor,
        &save::ImportManuscript {
            name: "合成稿".into(),
            command_id: ids::new_id().unwrap(),
            chapters: ["尾", "跳过", "", "开头"]
                .map(|text| save::ImportChapter {
                    title: "同名".into(),
                    text: text.into(),
                })
                .into(),
        },
    )
    .unwrap();
    let before = db.total_changes();
    let ids = [3, 2, 0].map(|i| &work.chapters[i].id);
    let request = json!({
        "projectId": project, "workId": work.id, "documentId": work.document_id,
        "revision": work.revision, "chapterIds": ids,
        "options":{"format":"txt","split":false,"includeWork":false,"includeChapter":false,
            "separation":"verbatim","indent":false,"lineEnding":"original","bom":false,"fileStem":""}
    });
    let mut run = |args: Value| {
        invoke(
            root.path(),
            &mut picker,
            &mut db,
            &project,
            &actor,
            "test_verbatim_compare",
            &args,
        )
    };
    let args = json!({"request":request,"token":null,"existing":"开头"});
    let result = run(args.clone()).unwrap();
    assert_eq!(result["sample"], "开头尾");
    assert_eq!(
        result["difference"],
        json!({"kind":"existingShorter","byteOffset":6,
        "chapterId":ids[2],"page":1,"pageStartByte":6,"line":1,"column":1})
    );
    for (key, value) in [
        ("token", json!("not-authorized")),
        ("existing", json!(123)),
        ("path", json!("ignored")),
        ("review", json!(null)),
    ] {
        let mut bad = args.clone();
        bad[key] = value;
        assert!(run(bad).is_err());
    }
    for (key, value) in [
        ("revision", json!(2)),
        ("projectId", json!("wrong")),
        ("chapterIds", json!([ids[0], ids[0]])),
    ] {
        let mut bad = args.clone();
        bad["request"][key] = value;
        assert!(run(bad).is_err());
    }
    assert_eq!(db.total_changes(), before);
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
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
        |_, _, _, _| {},
    );
}

#[test]
#[ignore = "interactive synthetic transport driven by node tests/studio-asset-restore.mjs"]
fn chromium_asset_restore_transport() {
    run_chromium_transport(
        crate::asset_library::fixture::Picker::for_restore(),
        |_, _, _, _| {},
        |path, project, _, _| {
            let db = connect(path);
            let (versions, available, restores, references): (i64, i64, i64, i64) = db.query_row(
                "SELECT
                    (SELECT count(*) FROM asset_library_versions WHERE project_id=?1),
                    (SELECT count(*) FROM assets WHERE project_id=?1 AND availability_status='available'),
                    (SELECT count(*) FROM edit_operations WHERE project_id=?1 AND operation_type='asset.restore_file'
                        AND target_type='asset_version' AND target_id=(SELECT id FROM asset_library_versions WHERE project_id=?1 AND version_no=1)),
                    (SELECT count(*) FROM image_maps WHERE project_id=?1 AND asset_version_id=(SELECT id FROM asset_library_versions WHERE project_id=?1 AND version_no=1))",
                [project],
                |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)),
            ).unwrap();
            assert_eq!((versions, available, restores, references), (2, 2, 1, 1));
        },
    );
}

pub(crate) fn serve_seeded(seed: impl FnOnce(&mut Connection, &str, &str, &manuscripts::Work)) {
    run_chromium_transport(
        crate::asset_library::fixture::Picker::default(),
        seed,
        |_, _, _, _| {},
    );
}
pub(crate) fn run_chromium_transport(
    mut picker: crate::asset_library::fixture::Picker,
    seed: impl FnOnce(&mut Connection, &str, &str, &manuscripts::Work),
    finish: impl FnOnce(&Path, &str, &str, &manuscripts::Work),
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
    let search = crate::project_search::runtime::SearchState::default();
    for input in io::stdin().lock().lines() {
        let msg: Value = serde_json::from_str(&input.unwrap()).unwrap();
        let cmd = msg["command"].as_str().unwrap();
        if cmd == "open_recent" {
            search.clear().unwrap();
            picker.release();
            drop(db);
            verify();
            db = connect(&path);
        }
        let args = &msg["args"];
        let operation = tools
            .dispatch(&mut db, &project, &actor, cmd, args)
            .unwrap_or_else(|| {
                invoke_with_search(
                    root.path(),
                    &mut picker,
                    &mut db,
                    &search,
                    (&project, &actor),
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
    finish(&path, &project, &actor, &first);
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
