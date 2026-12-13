use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
};
use tauri::{Emitter, Manager, State, Window, WindowEvent};

enum CloseState {
    Ready,
    Requested,
    Closing,
}

#[derive(Default)]
pub struct ExitGuard {
    editors: Mutex<HashMap<String, CloseState>>,
    pub ready: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl ExitGuard {
    fn editors(&self) -> MutexGuard<'_, HashMap<String, CloseState>> {
        self.editors.lock().unwrap_or_else(|err| err.into_inner())
    }

    fn confirm(
        &self,
        label: &str,
        destroy: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        {
            let mut editors = self.editors();
            let Some(editor @ CloseState::Requested) = editors.get_mut(label) else {
                return Err("No pending close request for this editor".into());
            };
            *editor = CloseState::Closing;
        }
        // Destroyed may run synchronously. Release the lock before calling Windows.
        destroy().inspect_err(|_| {
            // The unsaved-draft dialog may still offer another attempt.
            if let Some(editor @ CloseState::Closing) = self.editors().get_mut(label) {
                *editor = CloseState::Requested;
            }
        })
    }
}

// The frontend installs its close listener before enabling editing.
#[tauri::command]
pub fn mark_editor_ready(window: Window, state: State<'_, ExitGuard>) {
    state
        .ready
        .store(true, std::sync::atomic::Ordering::Release);
    state
        .editors()
        .insert(window.label().to_owned(), CloseState::Ready);
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            let state = window.state::<ExitGuard>();
            {
                let mut editors = state.editors();
                let Some(editor) = editors.get_mut(window.label()) else {
                    // Startup may fail before a listener exists. No editing is possible yet.
                    return;
                };
                // Even a clean editor may have an input event still queued in the webview.
                api.prevent_close();
                if matches!(editor, CloseState::Closing) {
                    return;
                }
                *editor = CloseState::Requested;
            }
            // A cancelled or failed save must allow a fresh request on the next Alt+F4.
            if let Err(err) = window.emit_to(window.label(), "vss:close-requested", ()) {
                eprintln!("Failed to notify the editor. Window kept open: {err}");
            }
        }
        WindowEvent::Destroyed => {
            window.state::<ExitGuard>().editors().remove(window.label());
        }
        _ => {}
    }
}

#[tauri::command]
pub fn confirm_close(window: Window, state: State<'_, ExitGuard>) -> Result<(), String> {
    // close() would dispatch another CloseRequested and restart the handshake.
    state.confirm(window.label(), || {
        crate::host::workspace_windows::close_all(window.app_handle());
        window.destroy().map_err(|err| {
            eprintln!("Failed to close the editor window: {err}");
            "无法关闭窗口，请重试。".to_string()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_destroy_allows_retry_but_success_rejects_duplicate_confirmation() {
        let guard = ExitGuard::default();
        guard.editors().insert("main".into(), CloseState::Requested);
        assert!(guard.confirm("main", || Err("blocked".into())).is_err());
        guard.confirm("main", || Ok(())).unwrap();
        assert!(
            guard
                .confirm("main", || panic!("duplicate destroy"))
                .is_err()
        );
    }
}
