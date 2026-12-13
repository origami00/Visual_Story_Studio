//! Test-only stdio adapter for the real SQLite service, not a desktop authority
//! or a Linux substitute for Windows filesystem admission.
use super::*;
use std::io::{self, BufRead, Write};

fn snapshot(f: &mut Fixture) -> Result<Value, String> {
    f.work = manuscripts::get(&f.db, &f.project, &f.work.document_id)?;
    Ok(
        json!({"id":f.project,"title":"合成批注项目","path":f.temp.path().to_string_lossy(),"works":[f.work]}),
    )
}
fn handle(f: &mut Fixture, cmd: &str, args: Value) -> Result<Value, String> {
    if cmd == "list_projects" {
        return Ok(
            json!([{"id":f.project,"title":"合成批注项目","path":f.temp.path().to_string_lossy()}]),
        );
    }
    if cmd == "open_recent" || cmd == "snapshot" {
        return snapshot(f);
    }
    if cmd == "reopen_database" {
        let old = std::mem::replace(&mut f.db, Connection::open_in_memory().map_err(sql_error)?);
        old.close().map_err(|_| INVALID)?;
        f.db = Connection::open(f.temp.path().join("data/project.sqlite3")).map_err(sql_error)?;
        f.db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;")
            .map_err(sql_error)?;
        return snapshot(f);
    }
    if args
        .get("projectId")
        .or_else(|| args.get("request").and_then(|r| r.get("projectId")))
        != Some(&json!(f.project))
    {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    let result = match cmd {
        "undo_candidate" => Value::Null,
        "history_list" => serde_json::to_value(history::list(
            &f.db,
            &f.project,
            &f.work.document_id,
            args["chapterId"].as_str().ok_or(INVALID)?,
        )?)
        .map_err(|_| INVALID)?,
        "list_annotations" => {
            let scope:Scope=serde_json::from_value(json!({"workId":args["workId"],"documentId":args["documentId"],"expectedRevision":args["expectedRevision"]})).map_err(|_|INVALID)?;
            serde_json::to_value(list(&f.db, &f.project, &f.actor, &scope)?).map_err(|_| INVALID)?
        }
        "change_annotation" => {
            let request: ChangeRequest =
                serde_json::from_value(args["request"].clone()).map_err(|_| INVALID)?;
            serde_json::to_value(change(&mut f.db, &f.project, &f.actor, request)?)
                .map_err(|_| INVALID)?
        }
        "save_document" | "stage_checkpoint" => {
            let r = &args["request"];
            let edit = save::Edit {
                document: r["documentId"].as_str().ok_or(INVALID)?,
                chapter: r["chapterId"].as_str(),
                expected: r["expectedRevision"].as_i64().ok_or(INVALID)?,
                text: r["text"].as_str().ok_or(INVALID)?,
                command: r["commandId"].as_str().ok_or(INVALID)?,
            };
            if cmd == "save_document" {
                json!(save::save(&mut f.db, &f.project, &f.actor, edit)?)
            } else {
                crate::checkpoints::stage(&mut f.db, &f.project, &f.actor, edit)?;
                Value::Null
            }
        }
        "replace_chapters" => {
            let request: replace::ReplaceRequest =
                serde_json::from_value(args["request"].clone()).map_err(|_| INVALID)?;
            serde_json::to_value(replace::transaction(
                &f.db,
                &f.project,
                &f.actor,
                &request,
                || Ok(()),
            )?)
            .map_err(|_| INVALID)?
        }
        _ => return Err(format!("Unsupported test RPC: {cmd}")),
    };
    Ok(result)
}
#[test]
#[ignore = "driven by tests/annotations-sqlite-ui.mjs against an isolated synthetic database"]
fn sqlite_ui_bridge() {
    assert_eq!(
        std::env::var("VSS_ANNOTATION_UI_BRIDGE").ok().as_deref(),
        Some("1")
    );
    let mut f = Fixture::new();
    f.save(0, "🌊甲\r\n回声\r尾");
    f.work = chapters::edit(
        &mut f.db,
        &f.project,
        &f.actor,
        chapters::Request {
            document: &f.work.document_id,
            expected: f.work.revision,
            id: &f.work.chapters[0].id,
            action: &ChapterAction::Create {
                title: "第二章".into(),
            },
            command: &ids::new_id().unwrap(),
        },
    )
    .unwrap()
    .work;
    f.save(1, "X 另一章");
    println!("VSS_RPC_READY");
    io::stdout().flush().unwrap();
    for line in io::stdin().lock().lines() {
        let message: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let cmd = message["cmd"].as_str().unwrap();
        let id = &message["id"];
        let result = if cmd == "quit" {
            Ok(Value::Null)
        } else {
            handle(&mut f, cmd, message["args"].clone())
        };
        let reply = match result {
            Ok(value) => json!({"id":id,"result":value}),
            Err(error) => json!({"id":id,"error":error}),
        };
        println!("VSS_RPC {reply}");
        io::stdout().flush().unwrap();
        if cmd == "quit" {
            break;
        }
    }
}
