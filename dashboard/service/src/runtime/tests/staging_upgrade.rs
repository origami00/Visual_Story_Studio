//! Registry-only seed; G05 creates reports and revisions with the old business CLI.

use super::*;
use crate::{EventSourceKind, InitialTaskStatus, NewEventSource, NewTask};
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::ptr;
use windows_sys::Win32::{
    Security::{
        CheckTokenMembership, CreateWellKnownSid, GetTokenInformation, TOKEN_QUERY,
        TokenElevationType, TokenElevationTypeDefault, WinBuiltinAdministratorsSid,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

const PROJECT: &str = "10000000-0000-4000-8000-000000000091";
const TASK: &str = "20000000-0000-4000-8000-000000000091";

#[link(name = "advapi32")]
unsafe extern "system" {
    fn GetUserNameW(buffer: *mut u16, count: *mut u32) -> i32;
}

fn require_disposable_standard_account() {
    for (name, expected) in [
        ("GITHUB_ACTIONS", "true"),
        ("RUNNER_ENVIRONMENT", "github-hosted"),
        ("VSS_STAGING_UPGRADE_FIXTURE", "1"),
    ] {
        assert_eq!(std::env::var(name).as_deref(), Ok(expected), "{name}");
    }
    let mut buffer = [0_u16; 257];
    let mut count = buffer.len() as u32;
    // SAFETY: buffer length includes the trailing UTF-16 NUL.
    assert_ne!(unsafe { GetUserNameW(buffer.as_mut_ptr(), &mut count) }, 0);
    assert!((1..=buffer.len() as u32).contains(&count));
    let username = String::from_utf16(&buffer[..count as usize - 1]).unwrap();
    assert!(
        username.strip_prefix("VssUpg").is_some_and(|suffix| {
            suffix.len() == 12
                && suffix
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }),
        "requires the disposable VssUpg Windows account"
    );
    let mut token = ptr::null_mut();
    // SAFETY: the output pointer and current-process handle are valid.
    assert_ne!(
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) },
        0
    );
    // SAFETY: OpenProcessToken transfers the successfully opened handle.
    let _owned = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut elevation = 0_i32;
    let mut bytes = 0;
    // SAFETY: output buffers are writable and have the declared sizes.
    assert_ne!(
        unsafe {
            GetTokenInformation(
                token,
                TokenElevationType,
                (&mut elevation as *mut i32).cast(),
                size_of::<i32>() as u32,
                &mut bytes,
            )
        },
        0
    );
    assert_eq!(
        elevation, TokenElevationTypeDefault,
        "requires a standard token"
    );
    let mut sid = [0_u32; 17];
    let mut size = size_of_val(&sid) as u32;
    // SAFETY: the aligned buffer holds SECURITY_MAX_SID_SIZE bytes.
    assert_ne!(
        unsafe {
            CreateWellKnownSid(
                WinBuiltinAdministratorsSid,
                ptr::null_mut(),
                sid.as_mut_ptr().cast(),
                &mut size,
            )
        },
        0
    );
    let mut admin = 0;
    // SAFETY: null selects the effective token; SID and output are valid.
    assert_ne!(
        unsafe { CheckTokenMembership(ptr::null_mut(), sid.as_mut_ptr().cast(), &mut admin) },
        0
    );
    assert_eq!(admin, 0, "requires a non-administrator account");
}

#[tokio::test]
#[ignore = "GitHub-hosted disposable standard-account installed Staging upgrade registry seed"]
async fn seed_installed_staging_upgrade_registry() {
    require_disposable_standard_account();
    // Known Folder is the only path authority; no arbitrary path input exists.
    let base = windows::local_app_data().unwrap();
    let environment = Environment::Staging;
    let root = windows::existing_root(&base, environment)
        .expect("initialize Staging with the old official launcher and stop it first");
    let _instance = root
        .hold_instance()
        .expect("Staging service must be stopped");
    let files = StoreFiles::in_root(&root);
    let state = files.inspect(&root).unwrap();
    assert!(
        state.config && state.database && !state.sidecars,
        "requires an initialized, closed Staging store"
    );
    let record = IdentityRecord::read(&files.config).unwrap();
    assert!(
        record.phase == IdentityPhase::Ready && record.environment == environment.as_str(),
        "old installed Staging identity must already be ready"
    );
    let (_store_root, mut store) = open_collection_store(&base, environment).await.unwrap();
    let seeded: Result<(), sqlx::Error> = async {
        let rows: i64 = sqlx::query_scalar(
            "SELECT (SELECT COUNT(*) FROM projects) + (SELECT COUNT(*) FROM agents)
                + (SELECT COUNT(*) FROM project_agents) + (SELECT COUNT(*) FROM development_tasks)
                + (SELECT COUNT(*) FROM task_projection) + (SELECT COUNT(*) FROM task_dependencies)
                + (SELECT COUNT(*) FROM development_sessions) + (SELECT COUNT(*) FROM development_session_tasks)
                + (SELECT COUNT(*) FROM agent_sessions) + (SELECT COUNT(*) FROM agent_session_tasks)
                + (SELECT COUNT(*) FROM event_sources) + (SELECT COUNT(*) FROM development_events)
                + (SELECT COUNT(*) FROM state_snapshots) + (SELECT COUNT(*) FROM worktree_registry)
                + (SELECT COUNT(*) FROM git_snapshots) + (SELECT COUNT(*) FROM file_changes)
                + (SELECT COUNT(*) FROM evidence) + (SELECT COUNT(*) FROM build_runs)
                + (SELECT COUNT(*) FROM test_runs) + (SELECT COUNT(*) FROM quality_checks)
                + (SELECT COUNT(*) FROM development_reports) + (SELECT COUNT(*) FROM report_sources)",
        ).fetch_one(&mut store.connection).await?;
        if rows != 0 {
            return Err(sqlx::Error::Protocol("refusing to seed a nonempty Staging store".into()));
        }
        store.register_project(NewProject {
            project_id: PROJECT, repository_id: "429591", name: "Synthetic Staging upgrade fixture",
        }).await?;
        store.register_task(NewTask {
            project_id: PROJECT, task_uuid: TASK, task_id: "DDP-09-STG-UPGRADE",
            title: "Synthetic installed Staging cross-version upgrade",
            initial_status: InitialTaskStatus::Ready,
        }).await?;
        store.register_event_source(NewEventSource {
            project_id: PROJECT, source_id: "staging-upgrade-fixture",
            principal_id: "staging-upgrade-operator", source_kind: EventSourceKind::Operator,
        }).await?;
        Ok(())
    }.await;
    // Close on success and SQL/refusal errors while directory and instance guards live.
    let closed = store.close().await;
    seeded.expect("register the isolated synthetic upgrade fixture");
    closed.expect("close Staging before the old business CLI runs");
}
