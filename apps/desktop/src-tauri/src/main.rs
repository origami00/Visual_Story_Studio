#![cfg_attr(windows, windows_subsystem = "windows")]
#![cfg_attr(all(test, not(windows)), allow(dead_code, unused_imports))]

// Keep the shipped binary Windows-only. Other hosts run service tests without
// linking a webview, opening project folders or granting a file capability.
#[cfg(all(not(windows), not(test)))]
compile_error!(
    "The VSS desktop executable requires Windows. Use cargo test for portable service checks."
);

// Worktrees can share a Cargo target folder. Reject a stale, externally
// compiled Runner before any command can open or migrate a project. The
// pinned manifest is an array of flat [version, name, sha256] triples.
// The database oracle test independently compares every name and checksum.
const _: () = {
    let manifest = include_bytes!("../../tests/development-lineage.json");
    let mut index = 0;
    let mut rows: i64 = -1; // Exclude the containing array.
    while index < manifest.len() {
        if manifest[index] == b'[' {
            rows += 1;
        }
        index += 1;
    }
    assert!(
        rows == vss_migration_runner::desktop_development::MAXIMUM_SCHEMA,
        "The compiled desktop Runner and checkout have different schema versions. Use a dedicated CARGO_TARGET_DIR for this checkout."
    );
};

mod advanced_history;
mod annotations;
mod assembly;
mod asset_library;
mod atlas;
mod binding;
mod boards;
mod bootstrap;
mod business_api;
mod chapter_cut;
mod chapter_store;
mod chapters;
mod character_arcs;
mod characters;
mod checkpoints;
mod copy_text;
mod creative_recovery;
mod curves;
mod documents;
mod events;
#[cfg(windows)]
mod exit_guard;
mod export;
mod extensions;
mod folder;
mod history;
mod history_pack;
#[cfg(windows)]
mod host;
mod ids;
mod interchange;
#[cfg(test)]
mod large_project_tests;
mod layout_exchange;
#[cfg(any(windows, test))]
mod manuscript_source;
mod manuscripts;
mod maps;
mod merge_engine;
mod narrative_diagnostics;
#[cfg(windows)]
mod picker;
mod presentations;
mod project;
mod project_search;
#[cfg(test)]
mod project_tests;
mod project_workspaces;
mod prompt_tasks;
mod recovery_read;
mod save;
mod screenplay;
mod screenplay_history;
mod shots;
mod snapshots;
mod structure_undo;
#[cfg(test)]
mod studio_tests;
mod timelines;
mod variants;
mod work_relations;
mod workspace_geometry;
#[cfg(all(test, not(windows)))]
#[path = "host/workspace_windows.rs"]
mod workspace_windows;
mod worldbook;
mod writing_activity;

use folder::FolderGuard;
use std::{fs, io, path::Path};
#[cfg(windows)]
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

#[cfg(windows)]
mod exercise_catalog;

#[cfg(windows)]
fn exercise_marker(stage: &str) {
    if std::env::args().any(|arg| arg.strip_prefix("--exercise=").is_some_and(ids::valid_id)) {
        eprintln!("VSS_EXERCISE {stage}");
    }
}

#[cfg(windows)]
fn start_workspace(
    app: &mut tauri::App,
    exercise: Option<&str>,
    backups: &host::backup::BackupState,
    ready: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<(), &'static str> {
    if app.config().identifier != APP_ID {
        return Err("应用标识与此程序不匹配。请重新解压完整的发行包。");
    }
    if exercise.is_some_and(ids::valid_id) {
        let runtime = tauri::webview_version().map_err(|_| {
            exercise_marker("runtime-unavailable");
            "未能读取 Microsoft Edge WebView2 Runtime。请安装或修复该运行时后重试。"
        })?;
        if !runtime.is_empty() && runtime.bytes().all(|c| c.is_ascii_digit() || c == b'.') {
            eprintln!("VSS_EXERCISE runtime {runtime}");
        }
    }
    exercise_marker("isolated-profile");
    let local_data = app
        .path()
        .local_data_dir()
        .map_err(|_| "无法取得当前用户的本地应用数据目录。请检查 Windows 用户配置。")?;
    let (registrations, webview) = profile_dirs(&local_data, exercise)
        .map_err(|_| "无法打开本地用户配置目录。请确认当前用户可读写自己的本地应用数据目录，且目录位于未重定向的本机 NTFS 磁盘。")?;
    let desktop = host::Desktop::new(registrations.path())
        .map_err(|_| "无法打开用户项目登记目录。请检查当前用户的读写权限后重试。")?;
    app.manage(desktop.clone());
    host::backup::start_scheduler(desktop, backups.clone())
        .map_err(|_| "备份服务未能启动。请重新打开应用。")?;
    let webview_path = webview.path().to_owned();
    app.manage(webview);
    exercise_marker("window-build");
    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("Visual Story Studio · 写作工作台")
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
                    ("http" | "https", Some("tauri.localhost")) | ("tauri", Some("localhost"))
                )
        })
        .build()
        .map_err(|_| {
            if tauri::webview_version().is_err() {
                "未能读取 Microsoft Edge WebView2 Runtime。请安装或修复该运行时后重试。"
            } else {
                "无法创建写作工作台窗口。请检查 WebView2 运行时和本地用户目录的读写权限后重试。"
            }
        })?;
    exercise_marker("window-built");
    exercise_catalog::start(window, exercise);
    Ok(())
}

#[cfg(windows)]
fn report_startup_failure(silent: bool, reason: &'static str) {
    if silent {
        exercise_marker("startup-failed");
        return;
    }
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    use windows::core::HSTRING;
    // Only fixed messages reach the desktop. OS errors can include user and project paths.
    let message = HSTRING::from(format!("无法启动 Visual Story Studio。\n\n{reason}"));
    unsafe {
        let _ = MessageBoxW(
            None,
            &message,
            &HSTRING::from("Visual Story Studio"),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(windows)]
fn run(exercise: Option<String>) -> tauri::Result<()> {
    exercise_marker("builder");
    let guard = exit_guard::ExitGuard::default();
    let ready = std::sync::Arc::clone(&guard.ready);
    let backups = host::backup::BackupState::default();
    let managed_backups = backups.clone();
    let result = tauri::Builder::default()
        .manage(guard)
        .manage(project_search::runtime::SearchState::default())
        .manage(host::asset_library::AssetSelections::default())
        .manage(backups.clone())
        .manage(host::export::Jobs::default())
        .manage(host::history_pack::Packs::default())
        .manage(extensions::SelectionState::default())
        .manage(interchange::ExchangeSelections::default())
        .manage(layout_exchange::Selections::default())
        .manage(host::workspace_windows::WorkspaceWindows::default())
        .on_window_event(|window, event| {
            host::workspace_windows::on_window_event(window, event);
            exit_guard::on_window_event(window, event);
        })
        .invoke_handler(host::workspace_windows::guarded_handler(
            tauri::generate_handler![
                host::workspace_windows::workspace_open_slots,
                host::workspace_windows::workspace_list_slots,
                host::workspace_windows::workspace_reveal_slots,
                host::workspace_windows::workspace_read_slot,
                host::workspace_windows::workspace_slot_ready,
                host::workspace_windows::workspace_select_target,
                host::workspace_windows::workspace_locate_main,
                host::workspace_windows::workspace_validate_locate,
                host::workspace_windows::workspace_locate_result,
                host::workspace_windows::workspace_close_slot,
                host::workspace_windows::workspace_slot_status,
                host::boards::read_visual_boards,
                host::boards::save_visual_board,
                host::boards::preview_board_handoff,
                host::boards::publish_board_handoff,
                host::shots::read_shot_list,
                host::shots::mutate_shot_list,
                host::shots::preview_edit_exchange,
                host::shots::publish_edit_exchange,
                host::shots::preview_shot_subtitles,
                host::shots::publish_shot_subtitles,
                host::asset_library::read_asset_library,
                host::asset_library::asset_link_targets,
                host::asset_library::list_asset_recovery_candidates,
                host::asset_library::select_asset_recovery_candidate,
                host::asset_library::pick_asset_file,
                host::asset_library::release_asset_file,
                host::asset_library::import_asset,
                host::asset_library::mutate_asset_library,
                host::asset_library::restore_asset_file,
                host::asset_library::preview_asset_image,
                host::asset_library::preview_asset_playback,
                host::asset_library::copy_asset_attachment,
                host::history_pack::history_pack_list,
                host::history_pack::history_pack_preview,
                host::history_pack::history_pack_write,
                host::history_pack::history_pack_open,
                host::history_pack::history_pack_read,
                host::history_pack::history_pack_compare,
                host::history_pack::history_pack_release,
                host::list_projects,
                host::diagnostics::list_registered_projects,
                host::diagnostics::diagnose_project,
                host::select_directory,
                host::release_directory,
                host::create_project,
                host::open_project,
                host::open_recent,
                host::close_project,
                host::create_work,
                host::import_manuscript,
                host::management::list_works,
                host::management::refresh_project,
                host::management::update_work,
                host::management::set_work_archived,
                host::management::prepare_upgrade,
                host::management::apply_upgrade,
                host::management::cancel_upgrade,
                host::backup::backup_state,
                host::backup::backup_choose,
                host::backup::backup_release,
                host::backup::backup_configure,
                host::backup::backup_create,
                host::backup::backup_import,
                host::backup::backup_verify,
                host::backup::backup_restore,
                host::backup::backup_cancel,
                host::character_arcs::read_character_arcs,
                host::character_arcs::mutate_character_arcs,
                host::characters::character_directory,
                host::characters::read_character_context,
                host::characters::character_commit,
                host::worldbook::worldbook_directory,
                host::worldbook::worldbook_trace,
                host::worldbook::worldbook_commit,
                host::timelines::read_timeline_graph,
                host::timelines::read_temporal_proof,
                host::timelines::mutate_timeline_graph,
                host::project_search::project_search_catalog,
                host::project_search::project_search,
                host::project_search::project_search_page,
                host::project_search::project_search_resolve,
                host::project_search::project_search_follow,
                host::project_search::project_search_return,
                host::project_search::project_search_cancel,
                host::project_search::project_search_release,
                host::events::read_event_graph,
                host::events::mutate_event_graph,
                host::list_creative_drafts,
                host::stage_creative_draft,
                host::resolve_creative_draft,
                host::screenplay_history,
                host::restore_screenplay,
                host::extensions::extension_list,
                host::extensions::extension_inspect,
                host::extensions::extension_release,
                host::extensions::extension_install,
                host::extensions::extension_change,
                host::extensions::extension_preview,
                host::layout_exchange::inspect_layout_exchange,
                host::layout_exchange::preview_layout_exchange,
                host::layout_exchange::confirm_layout_exchange,
                host::layout_exchange::publish_layout_exchange,
                host::layout_exchange::release_layout_exchange,
                host::manuscript_source::choose_manuscript_source,
                host::interchange::inspect_screenplay_exchange,
                host::interchange::import_screenplay_exchange,
                host::interchange::preview_screenplay_exchange,
                host::interchange::publish_screenplay_exchange,
                host::interchange::release_screenplay_exchange,
                host::backup::inspection::recovery_copy_sources,
                host::backup::inspection::recovery_copy_choose,
                host::backup::inspection::recovery_copy_inspect,
                host::backup::inspection::recovery_copy_read,
                host::backup::inspection::recovery_copy_export,
                host::merge_sources,
                host::merge_preview,
                host::merge_review,
                host::merge_current,
                host::merge_commit,
                host::list_assemblies,
                host::save_assembly,
                host::assembly_history,
                host::list_variants,
                host::variant_history,
                host::variant_origin,
                host::create_variant,
                host::create_node_screenplay,
                host::node_screenplays::list_node_screenplays,
                host::node_screenplays::mutate_node_screenplay_lifecycle,
                host::save_variant,
                host::check_variant_save,
                host::set_primary_variant,
                host::open_screenplay,
                host::create_screenplay,
                host::save_screenplay,
                host::check_screenplay_save,
                host::edit_chapters,
                host::structure::structure_read,
                host::structure::structure_edit,
                host::structure::structure_history,
                host::replace_chapters,
                host::writing_activity,
                host::list_annotations,
                host::change_annotation,
                host::narrative_diagnostics::read_narrative_diagnostics,
                host::narrative_diagnostics::recheck_narrative_diagnostic,
                host::curves::read_curves,
                host::curves::read_curve_evidence,
                host::curves::mutate_curves,
                host::curves::preview_curve_history,
                host::work_relations::work_relation_directory,
                host::work_relations::mutate_work_relation,
                host::prompt_tasks::prompt_task_directory,
                host::prompt_tasks::create_prompt_task,
                host::project_workspaces::project_workspace_directory,
                host::project_workspaces::mutate_project_workspace,
                host::maps::image_map_directory,
                host::maps::image_map_preview,
                host::maps::image_map_commit,
                host::presentations::read_story_usage,
                host::presentations::mutate_story_usage,
                host::atlas::atlas_directory,
                host::atlas::atlas_generate_preview,
                host::atlas::atlas_commit,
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
                host::export::choose_export_directory,
                host::export::release_export_directory,
                host::export::preview_export,
                host::export::write_export,
                host::export::cancel_export,
                host::export::reveal_export,
                host::request_exit,
                exit_guard::mark_editor_ready,
                exit_guard::confirm_close,
            ],
        ))
        .setup(move |app| {
            // Tauri panics on a returned setup error. Report it here before ending the event loop.
            if let Err(reason) = start_workspace(app, exercise.as_deref(), &managed_backups, ready)
            {
                managed_backups.shutdown();
                report_startup_failure(exercise.is_some(), reason);
                app.handle().exit(1);
            }
            Ok(())
        })
        .run(tauri::generate_context!());
    backups.shutdown();
    result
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

#[cfg(windows)]
fn main() {
    if let Some(status) = business_api::dispatch() {
        std::process::exit(status);
    }
    let exercise =
        std::env::args().find_map(|arg| arg.strip_prefix("--exercise=").map(str::to_owned));
    let silent = exercise.is_some();
    if run(exercise).is_err() {
        report_startup_failure(
            silent,
            "无法初始化桌面应用。请完整解压程序文件，并检查 Microsoft Edge WebView2 Runtime 后重试。",
        );
        std::process::exit(1)
    }
}
