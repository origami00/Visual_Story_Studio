#![cfg_attr(windows, windows_subsystem = "windows")]

mod advanced_history;
mod binding;
mod bootstrap;
mod chapter_cut;
mod chapter_store;
mod chapters;
mod checkpoints;
mod copy_text;
mod creative_recovery;
mod documents;
mod exit_guard;
mod folder;
mod history;
mod host;
mod ids;
mod manuscripts;
mod merge_engine;
mod picker;
mod project;
#[cfg(test)]
mod project_tests;
mod save;
mod screenplay;
mod screenplay_history;
mod snapshots;
mod structure_undo;
mod variants;

use folder::FolderGuard;
use std::{fs, io, path::Path};
use tauri::{Manager, Theme, WebviewUrl, WebviewWindowBuilder};

const APP_ID: &str = "com.visualstorystudio.desktop.development";

// Verify an existing parent before creating each component. A redirected
// profile or WebView directory must not silently enroll projects elsewhere.
fn child_directory(parent: &FolderGuard, name: &str) -> io::Result<FolderGuard> {
    let path = parent.path().join(name);
    match fs::create_dir(&path) {
        Ok(()) => (),
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => (),
        Err(err) => return Err(err),
    }
    FolderGuard::open(&path).map_err(io::Error::other)
}

fn profile_dirs(base: &Path, exercise: Option<&str>) -> io::Result<(FolderGuard, FolderGuard)> {
    if exercise.is_some_and(|id| !ids::valid_id(id)) {
        return Err(io::Error::other("Invalid exercise identifier"));
    }
    let local = FolderGuard::open(base).map_err(io::Error::other)?;
    let app = child_directory(&local, APP_ID)?;
    let mut root = child_directory(&app, "writer-v1")?;
    if let Some(id) = exercise {
        root = child_directory(&child_directory(&root, "exercises")?, id)?;
    }
    Ok((
        child_directory(&root, "bindings")?,
        child_directory(&root, "webview")?,
    ))
}

fn run() -> tauri::Result<()> {
    let guard = exit_guard::ExitGuard::default();
    let ready = std::sync::Arc::clone(&guard.ready);
    tauri::Builder::default()
        .manage(guard)
        .on_window_event(exit_guard::on_window_event)
        .invoke_handler(tauri::generate_handler![
            host::list_projects,
            host::select_directory,
            host::release_directory,
            host::create_project,
            host::open_project,
            host::open_recent,
            host::close_project,
            host::create_work,
            host::merge_sources,
            host::merge_preview,
            host::merge_review,
            host::merge_current,
            host::merge_commit,
            host::list_creative_drafts,
            host::stage_creative_draft,
            host::resolve_creative_draft,
            host::screenplay_history,
            host::restore_screenplay,
            host::list_variants,
            host::variant_history,
            host::create_variant,
            host::save_variant,
            host::check_variant_save,
            host::set_primary_variant,
            host::open_screenplay,
            host::create_screenplay,
            host::save_screenplay,
            host::check_screenplay_save,
            host::edit_chapters,
            host::history::history_list,
            host::history::history_preview,
            host::history::name_version,
            host::history::star_version,
            host::history::restore_version,
            host::history::stage_checkpoint,
            host::history::resolve_draft,
            host::history::undo_candidate,
            host::history::undo_structure,
            host::save_document,
            host::check_document_save,
            host::export_draft,
            host::request_exit,
            exit_guard::mark_editor_ready,
            exit_guard::confirm_close,
        ])
        .setup(move |app| {
            if app.config().identifier != APP_ID {
                return Err("This executable is Development-only".into());
            }
            let exercise =
                std::env::args().find_map(|arg| arg.strip_prefix("--exercise=").map(str::to_owned));
            let (registrations, webview) =
                profile_dirs(&app.path().local_data_dir()?, exercise.as_deref())?;
            app.manage(host::Desktop::new(registrations.path()).map_err(io::Error::other)?);
            let webview_path = webview.path().to_owned();
            app.manage(webview);
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("vss  ·  写作工作台  ·  版本历史开发版")
                .theme(Some(Theme::Dark))
                .inner_size(1320.0, 840.0)
                .min_inner_size(750.0, 510.0)
                .center()
                .data_directory(webview_path)
                .disable_drag_drop_handler()
                .on_navigation(move |url| {
                    // Refresh would discard the webview draft without a CloseRequested event.
                    !ready.load(std::sync::atomic::Ordering::Acquire)
                        && matches!(
                            (url.scheme(), url.host_str()),
                            ("http" | "https", Some("tauri.localhost"))
                                | ("tauri", Some("localhost"))
                        )
                })
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
}

#[cfg(all(test, windows))]
mod profile_tests {
    use super::*;

    #[test]
    fn only_valid_exercises_get_an_isolated_development_profile() {
        let temp = tempfile::tempdir().unwrap();
        assert!(profile_dirs(temp.path(), Some("../")).is_err());
        assert!(temp.path().read_dir().unwrap().next().is_none());
        let (normal, webview) = profile_dirs(temp.path(), None).unwrap();
        let id = ids::new_id().unwrap();
        let (test, test_view) = profile_dirs(temp.path(), Some(&id)).unwrap();
        let root = temp.path().join(APP_ID).join("writer-v1");
        let exercise = root.join("exercises").join(id);
        assert_eq!(normal.path(), root.join("bindings"));
        assert_eq!(webview.path(), root.join("webview"));
        assert_eq!(test.path(), exercise.join("bindings"));
        assert_eq!(test_view.path(), exercise.join("webview"));
    }
}

fn main() {
    if let Err(err) = run() {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        use windows::core::HSTRING;
        let explanation = HSTRING::from(format!(
            "无法启动 vss 开发版。请检查本地用户目录与 WebView2。\n\n{err}"
        ));
        unsafe {
            let _ = MessageBoxW(
                None,
                &explanation,
                &HSTRING::from("vss"),
                MB_OK | MB_ICONERROR,
            );
        }
        std::process::exit(1)
    }
}
