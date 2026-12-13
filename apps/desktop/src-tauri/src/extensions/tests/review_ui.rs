//! Isolated synthetic picker + registry; all chapter reads use production guards.
use super::*;
use rusqlite::OptionalExtension;
use serde::de::DeserializeOwned;
use std::io::{self, BufRead, Write};
fn decode<T: DeserializeOwned>(args: &Value) -> Result<T, String> {
    serde_json::from_value(args["request"].clone()).map_err(|_| "COMMAND_INVALID".into())
}
fn string<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args[key].as_str().ok_or_else(|| "COMMAND_INVALID".into())
}
#[test]
#[ignore = "synthetic real Studio transport for tests/studio-extension-review.mjs"]
fn studio_transport() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("synthetic.sqlite");
    let project = ids::new_id().unwrap();
    let actor = ids::new_id().unwrap();
    crate::bootstrap::initialize(root.path(), &path, &project, "合成事件项目").unwrap();
    let mut db = studio_tests::migrate_and_connect(root.path(), &path, &project);
    save::create_work(
        &mut db,
        &project,
        &actor,
        "合成扩展原稿",
        &ids::new_id().unwrap(),
    )
    .unwrap();
    let directory = root.path().join("extension-settings");
    let mut settings = Settings::fixture(&directory).unwrap();
    let selections = SelectionState::default();
    let mut picks = 0;
    let mut reads = 0usize;
    let mut picker = crate::asset_library::fixture::Picker::default();
    let reply = |value: Value| {
        println!("VSS_TEST {value}");
        io::stdout().flush().unwrap();
    };
    reply(json!({"ready":true,"schema":vss_migration_runner::desktop_development::MAXIMUM_SCHEMA}));
    for input in io::stdin().lock().lines() {
        let msg: Value = serde_json::from_str(&input.unwrap()).unwrap();
        let cmd = msg["command"].as_str().unwrap();
        let args = &msg["args"];
        if cmd == "open_recent" {
            db = rusqlite::Connection::open(&path).unwrap();
            db.execute_batch(
                "PRAGMA foreign_keys=ON;PRAGMA recursive_triggers=ON;PRAGMA trusted_schema=OFF;",
            )
            .unwrap();
            settings = Settings::fixture(&directory).unwrap();
        }
        let result = (|| -> Result<Value, String> {
            match cmd {
                "extension_list" => Ok(json!(settings.list()?)),
                "extension_inspect" => {
                    let mut value: Value = serde_json::from_slice(include_bytes!(
                        "../../../../tests/extensions-author-review.vss-extension.json"
                    ))
                    .unwrap();
                    if picks > 0 {
                        value["version"] = json!("1.1.0");
                    }
                    picks += 1;
                    let manifest = Manifest::parse(&serde_json::to_vec(&value).unwrap())?;
                    Ok(json!(selections.issue(
                        "synthetic-author-review.vss-extension.json".into(),
                        manifest
                    )?))
                }
                "extension_install" => Ok(json!(selections.install(
                    &settings,
                    string(args, "token")?,
                    string(args, "manifestSha256")?,
                    args["expectedRevision"].as_i64().ok_or("COMMAND_INVALID")?,
                    string(args, "commandId")?
                )?)),
                "extension_release" => {
                    selections.release(string(args, "token")?)?;
                    Ok(Value::Null)
                }
                "extension_change" => Ok(json!(settings.change(decode(args)?)?)),
                "extension_preview" => {
                    let request: RunRequest = decode(args)?;
                    Ok(json!(settings.run(&request, |manifest| {
                        reads += 1;
                        preview_saved(&db, &project, manifest, &request)
                    })?))
                }
                "review_fixture_stats" => {
                    if args["projectId"] != project {
                        return Err("TARGET_NOT_FOUND".into());
                    }
                    Ok(json!({"reads":reads,"registry":settings.list()?}))
                }
                "review_fixture_revoke" => {
                    if args["projectId"] != project {
                        return Err("TARGET_NOT_FOUND".into());
                    }
                    let catalog = serde_json::to_value(settings.list()?).unwrap();
                    let row = &catalog["entries"][0];
                    let request=serde_json::from_value(json!({"expectedRevision":catalog["revision"],"commandId":ids::new_id().unwrap(),"edit":{"kind":"setEnabled","extensionId":row["manifest"]["extensionId"],"manifestSha256":row["manifestSha256"],"enabled":false,"approvedCapabilities":[]}})).unwrap();
                    Ok(json!(settings.change(request)?))
                }
                _ => studio_tests::invoke(
                    root.path(),
                    &mut picker,
                    &mut db,
                    &project,
                    &actor,
                    cmd,
                    args,
                ),
            }
        })();
        let mut response = match result {
            Ok(v) => json!({"value":v}),
            Err(e) => json!({"error":e}),
        };
        response["id"] = msg["id"].clone();
        reply(response);
    }
    assert_eq!(
        db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    assert!(
        db.query_row("PRAGMA foreign_key_check", [], |_| Ok(()))
            .optional()
            .unwrap()
            .is_none()
    );
    let context = crate::bootstrap::context(root.path(), &path, &project).unwrap();
    assert_eq!(
        vss_migration_runner::desktop_development::verify(&context, || Ok(()))
            .unwrap()
            .version,
        vss_migration_runner::desktop_development::MAXIMUM_SCHEMA
    );
}
