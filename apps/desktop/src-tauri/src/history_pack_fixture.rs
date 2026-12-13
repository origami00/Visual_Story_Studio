//! Test-only disk transport for real Rust/SQLite archive services. The fixed
//! synthetic destination stands in for dialog selection, not Windows admission.
use crate::{
    history_pack::{self as service, Package, Request},
    ids,
};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{cell::RefCell, io::Write, path::Path, sync::atomic::AtomicBool};
#[derive(Default)]
struct Fixture {
    plan: Option<(String, Package, Vec<u8>)>,
    opened: Option<(String, Package)>,
    published: Option<std::path::PathBuf>,
}
thread_local! {static STATE:RefCell<Fixture>=RefCell::new(Fixture::default());}
pub(super) fn invoke(
    root: &Path,
    db: &Connection,
    project: &str,
    cmd: &str,
    args: &Value,
) -> Result<Value, String> {
    STATE.with(|state| invoke_inner(&mut state.borrow_mut(), root, db, project, cmd, args))
}
fn invoke_inner(
    state: &mut Fixture,
    root: &Path,
    db: &Connection,
    project: &str,
    cmd: &str,
    args: &Value,
) -> Result<Value, String> {
    let flag = AtomicBool::new(false);
    let bad = || "HISTORY_PACK_INVALID".to_owned();
    let get = |key: &str| args[key].as_str().ok_or_else(bad);

    match cmd {
        "history_pack_list" => {
            if get("projectId")? != project {
                return Err(bad());
            }
            let target = serde_json::from_value(args["target"].clone()).map_err(|_| bad())?;
            Ok(json!(service::list(
                db,
                project,
                &target,
                args["before"].as_i64()
            )?))
        }
        "history_pack_preview" => {
            let request: Request =
                serde_json::from_value(args["request"].clone()).map_err(|_| bad())?;
            let p = service::build(db, project, &request, &flag)?;
            let bytes = service::encode(&p, &flag)?;
            let mut summary = p.summary(&bytes)?;
            summary.source_authenticated = true;
            let token = ids::new_id()?;
            state.plan = Some((token.clone(), p, bytes));
            Ok(json!({"token":token,"summary":summary}))
        }
        "history_pack_write" => {
            let input = &args["input"];
            let (token, p, bytes) = state.plan.as_ref().ok_or_else(bad)?;
            let path = root.join(format!("synthetic-history-{token}.vsshist"));
            if input["token"] != *token
                || input["expectedSha256"] != service::hash(bytes)
                || input["confirmed"] != true
            {
                return Err(bad());
            }
            let current = service::encode(&service::build(db, project, &p.request, &flag)?, &flag)?;
            if current != *bytes {
                return Err("HISTORY_PACK_STALE".into());
            }
            if path.exists() {
                if std::fs::read(&path).map_err(|_| bad())? != *bytes {
                    return Err(bad());
                }
            } else {
                let mut file = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)
                    .map_err(|_| bad())?;
                file.write_all(bytes)
                    .and_then(|()| file.sync_all())
                    .map_err(|_| bad())?;
            }
            let reread = std::fs::read(&path).map_err(|_| bad())?;
            service::decode(&reread, &flag)?;
            state.published = Some(path);
            Ok(
                json!({"path":"Synthetic/history.vsshist","sha256":service::hash(&reread),"bytes":reread.len()}),
            )
        }
        "history_pack_open" => {
            let path = state.published.as_ref().ok_or_else(bad)?;
            let bytes = std::fs::read(path).map_err(|_| bad())?;
            let p = service::decode(&bytes, &flag)?;
            let summary = p.summary(&bytes)?;
            let token = ids::new_id()?;
            state.opened = Some((token.clone(), p));
            Ok(json!({"token":token,"summary":summary}))
        }
        "history_pack_read" => {
            let r = &args["request"];
            let (token, p) = state.opened.as_ref().ok_or_else(bad)?;
            if r["token"] != *token {
                return Err(bad());
            }
            Ok(json!(p.text_page(
                r["versionId"].as_str().ok_or_else(bad)?,
                r["unitId"].as_str().ok_or_else(bad)?,
                r["start"].as_u64().ok_or_else(bad)? as usize
            )?))
        }
        "history_pack_compare" => {
            if get("projectId")? != project {
                return Err(bad());
            }
            let (token, p) = state.opened.as_ref().ok_or_else(bad)?;
            if args["token"] != *token {
                return Err(bad());
            }
            Ok(json!(service::compare(db, project, p, &flag)?))
        }
        "history_pack_release" => {
            let token = get("token")?;
            if state.plan.as_ref().is_some_and(|p| p.0 == token) {
                state.plan = None
            }
            if state.opened.as_ref().is_some_and(|p| p.0 == token) {
                state.opened = None
            }
            Ok(Value::Null)
        }
        _ => Err(bad()),
    }
}
