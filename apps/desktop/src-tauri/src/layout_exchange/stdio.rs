//! Synthetic adapter only: fixed temp files replace Windows dialogs/publication.
//! Codec and confirmation grants are the actual production services; no DB exists.
use super::*;
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
#[test]
#[ignore = "driven by tests/layout-exchange.mjs; real Chromium with native codec and synthetic file choices"]
fn chromium_transport() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("selected-layout.json");
    let output = root.path().join("shared-layout.json");
    let selections = Selections::default();
    let mut cancel = false;
    let mut fail_write = false;
    println!("VSS_TEST {}", json!({"ready":true,"deviceOnly":true}));
    io::stdout().flush().unwrap();
    for line in io::stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line.unwrap()).unwrap();
        if request["command"] == "__finish" {
            break;
        }
        let args = &request["args"];
        let result = (|| -> Result<Value, String> {
            match request["command"].as_str().ok_or(INVALID)? {
                "fixture_import" => {
                    std::fs::write(&source, args["text"].as_str().ok_or(INVALID)?).unwrap();
                    Ok(Value::Null)
                }
                "fixture_cancel" => {
                    cancel = true;
                    Ok(Value::Null)
                }
                "fixture_fail_write" => {
                    fail_write = true;
                    Ok(Value::Null)
                }
                "fixture_file" => Ok(json!(
                    std::fs::read_to_string(&output).map_err(|_| INVALID)?
                )),
                "preview_layout_exchange" => Ok(json!(selections.prepare(
                    serde_json::from_value(args["template"].clone()).map_err(|_| INVALID)?
                )?)),
                "inspect_layout_exchange" => {
                    selections.clear_import()?;
                    if cancel {
                        cancel = false;
                        return Ok(Value::Null);
                    }
                    let bytes = std::fs::read(&source).map_err(|_| INVALID)?;
                    Ok(json!(selections.inspect(&bytes)?))
                }
                "confirm_layout_exchange" => Ok(json!(selections.accept(
                    &serde_json::from_value(args["request"].clone()).map_err(|_| INVALID)?,
                    args["name"].as_str().ok_or(INVALID)?.into()
                )?)),
                "publish_layout_exchange" => {
                    let confirmed =
                        serde_json::from_value(args["request"].clone()).map_err(|_| INVALID)?;
                    if let Some(path) = selections.finished(&confirmed)? {
                        return Ok(json!(path));
                    }
                    if cancel {
                        cancel = false;
                        return Ok(Value::Null);
                    }
                    Ok(json!(selections.publish(&confirmed, |checked| {
                        if fail_write {
                            fail_write = false;
                            return Err("LAYOUT_EXCHANGE_IO".into());
                        }
                        let mut file = std::fs::OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .open(&output)
                            .map_err(|_| "LAYOUT_EXCHANGE_IO")?;
                        file.write_all(&checked.bytes)
                            .map_err(|_| "LAYOUT_EXCHANGE_IO")?;
                        file.sync_all().map_err(|_| "LAYOUT_EXCHANGE_IO")?;
                        let read = std::fs::read(&output).map_err(|_| "LAYOUT_EXCHANGE_IO")?;
                        assert_eq!(read, checked.bytes);
                        assert_eq!(inspect(&read)?.template, checked.template);
                        Ok("Synthetic/shared-layout.json".into())
                    })?))
                }
                "release_layout_exchange" => {
                    selections.release(args["token"].as_str().ok_or(INVALID)?)?;
                    Ok(Value::Null)
                }
                _ => Err(INVALID.into()),
            }
        })();
        let response = match result {
            Ok(value) => json!({"id":request["id"],"value":value}),
            Err(error) => json!({"id":request["id"],"error":error}),
        };
        println!("VSS_TEST {response}");
        io::stdout().flush().unwrap();
    }
}
