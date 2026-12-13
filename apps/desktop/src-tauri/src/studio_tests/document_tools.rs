//! Sends fixed, synthetic picker attempts through the same grants as the desktop host.
use crate::{
    extensions::{self, ChangeRequest, Manifest, RunRequest, SelectionState, Settings},
    interchange::{self, ExchangeSelections, ExportRequest, ImportRequest},
    screenplay,
};
use rusqlite::Connection;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{fs::OpenOptions, io::Write};

const REVIEW: &[u8] = include_bytes!("../../../tests/extensions-review.vss-extension.json");
const FDX: &[u8] = include_bytes!("../../../tests/interchange-sample.fdx");
const FOUNTAIN: &[u8] = include_bytes!("../../../tests/interchange-sample.fountain");

pub(super) struct DocumentTools {
    fixtures: tempfile::TempDir,
    extensions: SelectionState,
    exchange: ExchangeSelections,
    imports: usize,
}

fn string<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args[key].as_str().ok_or_else(|| "COMMAND_INVALID".into())
}

fn decode<T: DeserializeOwned>(args: &Value) -> Result<T, String> {
    serde_json::from_value(args["request"].clone()).map_err(|_| "COMMAND_INVALID".into())
}

fn verify_scope(project: &str, requested: &str) -> Result<(), String> {
    if project == requested {
        Ok(())
    } else {
        Err("TARGET_NOT_FOUND".into())
    }
}

impl Default for DocumentTools {
    fn default() -> Self {
        let fixtures = tempfile::tempdir().unwrap();
        std::fs::create_dir(fixtures.path().join("exports")).unwrap();
        Self {
            fixtures,
            extensions: SelectionState::default(),
            exchange: ExchangeSelections::default(),
            imports: 0,
        }
    }
}

impl DocumentTools {
    pub(super) fn dispatch(
        &mut self,
        db: &mut Connection,
        project: &str,
        actor: &str,
        command: &str,
        args: &Value,
    ) -> Option<Result<Value, String>> {
        (command.starts_with("extension_") || command.ends_with("_screenplay_exchange"))
            .then(|| self.invoke(db, project, actor, command, args))
    }

    fn invoke(
        &mut self,
        db: &mut Connection,
        project: &str,
        actor: &str,
        command: &str,
        args: &Value,
    ) -> Result<Value, String> {
        let settings = || Settings::fixture(&self.fixtures.path().join("synthetic-extensions"));
        match command {
            "extension_list" => Ok(json!(settings()?.list()?)),
            "extension_inspect" => Ok(json!(self.extensions.issue(
                "synthetic.vss-extension.json".into(),
                Manifest::parse(REVIEW)?
            )?)),
            "extension_release" => {
                self.extensions.release(string(args, "token")?)?;
                Ok(Value::Null)
            }
            "extension_install" => Ok(json!(self.extensions.install(
                &settings()?,
                string(args, "token")?,
                string(args, "manifestSha256")?,
                args["expectedRevision"].as_i64().ok_or("COMMAND_INVALID")?,
                string(args, "commandId")?,
            )?)),
            "extension_change" => Ok(json!(settings()?.change(decode::<ChangeRequest>(args)?)?)),
            "extension_preview" => {
                let request: RunRequest = decode(args)?;
                Ok(json!(settings()?.run(&request, |manifest| {
                    extensions::preview_saved(db, project, manifest, &request)
                })?))
            }
            "inspect_screenplay_exchange" => {
                verify_scope(project, string(args, "projectId")?)?;
                let (name, bytes) = if self.imports.is_multiple_of(2) {
                    ("合成.fdx", FDX)
                } else {
                    ("合成.fountain", FOUNTAIN)
                };
                self.imports += 1;
                let source = interchange::parse(name, bytes)?;
                Ok(json!(self.exchange.issue_import(project.into(), source)?))
            }
            "import_screenplay_exchange" => {
                let request: ImportRequest = decode(args)?;
                verify_scope(project, &request.project_id)?;
                Ok(json!(self.exchange.import(&request, |source| {
                    screenplay::import(
                        db,
                        project,
                        actor,
                        &request.work_id,
                        &request.title,
                        &request.command_id,
                        source,
                    )
                })?))
            }
            "preview_screenplay_exchange" => {
                let request: ExportRequest = decode(args)?;
                let output = interchange::render_saved(db, project, actor, &request)?;
                Ok(json!(self.exchange.issue_export(request, &output)?))
            }
            "publish_screenplay_exchange" => {
                verify_scope(project, string(args, "projectId")?)?;
                let token = string(args, "token")?;
                Ok(json!(self.exchange.publish(
                    project,
                    token,
                    |request, digest| {
                        let output = interchange::render_saved(db, project, actor, request)?;
                        let (name, bytes) = output.into_bytes(digest)?;
                        let destination = self.fixtures.path().join("exports").join(name);
                        let mut file = OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .open(&destination)
                            .map_err(|_| "INTERCHANGE_DESTINATION_EXISTS")?;
                        file.write_all(&bytes).map_err(|_| "INTERCHANGE_IO")?;
                        file.sync_all().map_err(|_| "INTERCHANGE_IO")?;
                        drop(file);
                        let published =
                            std::fs::read(&destination).map_err(|_| "INTERCHANGE_IO")?;
                        if published != bytes {
                            return Err("INTERCHANGE_CHANGED".into());
                        }
                        interchange::parse(
                            destination
                                .file_name()
                                .and_then(|part| part.to_str())
                                .ok_or("INTERCHANGE_INVALID")?,
                            &published,
                        )?;
                        Ok(destination.to_string_lossy().into_owned())
                    }
                )?))
            }
            "release_screenplay_exchange" => {
                self.exchange.release(string(args, "token")?)?;
                Ok(Value::Null)
            }
            _ => Err("COMMAND_INVALID".into()),
        }
    }
}
