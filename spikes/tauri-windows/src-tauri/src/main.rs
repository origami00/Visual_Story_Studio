#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{env, fs::OpenOptions, io::Write, path::PathBuf};
use tauri::{Manager, State, WebviewUrl, WebviewWindowBuilder};

struct RunDirectory(PathBuf);

fn run_directory() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let requested =
        PathBuf::from(env::var_os("VSS_FND005_RUN_DIR").ok_or("missing run directory")?);
    let canonical = requested.canonicalize()?;
    let temp = env::temp_dir().canonicalize()?;
    if canonical.parent() != Some(temp.as_path())
        || !canonical
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix("vss-fnd005-tauri-"))
            .is_some_and(|suffix| {
                suffix.len() == 32 && suffix.bytes().all(|b| b.is_ascii_hexdigit())
            })
        || !canonical.is_dir()
        || canonical.join("webview").exists()
        || canonical.join("frontend-rust-reply.txt").exists()
    {
        return Err(
            "expected a fresh VSS FND-005 run directory under the system temp directory".into(),
        );
    }
    Ok(canonical)
}

fn expected_reply() -> String {
    format!("Rust replied: FND-005 ping OK (PID {})", std::process::id())
}

#[tauri::command]
fn ping() -> String {
    expected_reply()
}

#[tauri::command]
fn record_reply(reply: String, run: State<'_, RunDirectory>) -> Result<(), String> {
    if reply != expected_reply() {
        return Err("unexpected Rust reply".into());
    }
    let mut evidence = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(run.0.join("frontend-rust-reply.txt"))
        .map_err(|error| error.to_string())?;
    writeln!(evidence, "{reply}").map_err(|error| error.to_string())
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![ping, record_reply])
        .setup(|app| {
            let run = run_directory()?;
            let webview = run.join("webview");
            std::fs::create_dir(&webview)?;
            app.manage(RunDirectory(run));
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("FND-005 Tauri validation")
                .inner_size(720.0, 320.0)
                .data_directory(webview)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("FND-005 Tauri startup failed");
}
