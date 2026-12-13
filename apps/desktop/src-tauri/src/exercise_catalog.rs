//! Windows Development exercise only. No debugger listener or additional IPC.
//! The controller identifies its own WebView2 process. Only a fixed, in-binary
//! check is evaluated, in the newly created, isolated catalog, never on a URL
//! or with program text selected by a caller.
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};
use tauri::WebviewWindow;

pub(super) fn start(window: WebviewWindow, exercise: Option<&str>) {
    let Some(id) = exercise.filter(|id| crate::ids::valid_id(id)) else {
        return;
    };
    if std::env::var("VSS_CATALOG_EXERCISE").as_deref() != Ok(id) {
        return;
    }
    // Safety: Tauri supplies a live controller on the owning STA. Do not
    // retain COM pointers outside the callback.
    if window
        .with_webview(|platform| {
            let mut pid = 0;
            let result = unsafe {
                platform
                    .controller()
                    .CoreWebView2()
                    .and_then(|core| core.BrowserProcessId(&mut pid))
            };
            if result.is_ok() && pid > 0 {
                eprintln!("VSS_EXERCISE webview-pid {pid}");
            } else {
                eprintln!("VSS_EXERCISE probe-failed");
            }
        })
        .is_err()
    {
        eprintln!("VSS_EXERCISE probe-failed");
        return;
    }
    std::thread::spawn(move || {
        if !check(&window) {
            eprintln!("VSS_EXERCISE probe-failed");
        }
    });
}

fn check(window: &WebviewWindow) -> bool {
    let deadline = Instant::now() + Duration::from_secs(100);
    let mut stage = String::new();
    while Instant::now() < deadline {
        let (send, recv) = sync_channel(1);
        if window
            .eval_with_callback(include_str!("exercise_catalog.js"), move |result| {
                let _ = send.try_send(result);
            })
            .is_err()
        {
            return false;
        }
        let Ok(result) = recv.recv_timeout(Duration::from_secs(10)) else {
            return false;
        };
        if let Ok(data) = serde_json::from_str::<serde_json::Value>(&result)
            && let Some(value) = data["stage"].as_str()
        {
            if !matches!(
                value,
                "library" | "images" | "recents" | "center" | "catalog" | "close" | "complete"
            ) {
                return false;
            }
            if stage != value {
                eprintln!("VSS_EXERCISE catalog {value}");
                stage = value.to_owned();
            }
            if !data["failed"].is_null() {
                return false;
            }
            if value == "complete" {
                let Some(agent) = data["agent"].as_str().filter(|agent| {
                    agent.len() <= 64
                        && agent
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'.'))
                }) else {
                    return false;
                };
                let (Some(w), Some(h), Some(scale)) = (
                    data["width"].as_u64(),
                    data["height"].as_u64(),
                    data["scale"].as_f64(),
                ) else {
                    return false;
                };
                let (Some(recent), Some(registered), Some(invalid)) = (
                    data["listProjects"].as_u64(),
                    data["registeredProjects"].as_u64(),
                    data["invalidRegistrations"].as_u64(),
                ) else {
                    return false;
                };
                if w == 0 || h == 0 || scale <= 0. || recent != 0 || registered != 0 || invalid != 0
                {
                    return false;
                }
                eprintln!(
                    "VSS_EXERCISE result {w} {h} {scale} {agent} {recent} {registered} {invalid}"
                );
                return true;
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}
