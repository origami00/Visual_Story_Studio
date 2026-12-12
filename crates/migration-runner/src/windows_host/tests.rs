#[path = "command_tests.rs"]
mod command_tests;

#[path = "intake_tests.rs"]
mod intake_tests;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::{env, fs};

use tempfile::{Builder, TempDir};

use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_NO_TOKEN, HANDLE},
    Security::{
        DuplicateTokenEx, GetTokenInformation, RevertToSelf, SecurityImpersonation,
        SetTokenInformation, TOKEN_ADJUST_DEFAULT, TOKEN_DUPLICATE, TOKEN_IMPERSONATE,
        TOKEN_INFORMATION_CLASS, TOKEN_OWNER, TOKEN_QUERY, TOKEN_USER, TokenImpersonation,
        TokenOwner, TokenUser,
    },
    System::Threading::{
        GetCurrentProcess, GetCurrentThread, OpenProcessToken, OpenThreadToken, SetThreadToken,
    },
};

use super::*;

struct Token(HANDLE);

impl Drop for Token {
    fn drop(&mut self) {
        // SAFETY: this owns the token handle returned by Windows.
        unsafe { CloseHandle(self.0) };
    }
}

// Default owner can be an enabled group on an elevated runner. Use only this
// test thread's copy of the same process identity, with TokenUser as owner.
struct FixtureOwner(std::marker::PhantomData<std::rc::Rc<()>>);

impl FixtureOwner {
    fn install() -> Self {
        assert!(
            thread_token().is_none(),
            "unexpected prior fixture impersonation"
        );
        let mut raw = std::ptr::null_mut();
        // SAFETY: the process pseudo-handle is valid and raw is writable.
        assert_os(unsafe {
            OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE | TOKEN_QUERY, &mut raw)
        });
        let primary = Token(raw);
        let user = token_info(&primary, TokenUser, std::mem::size_of::<TOKEN_USER>());
        let owner = token_info(&primary, TokenOwner, std::mem::size_of::<TOKEN_OWNER>());
        // SAFETY: the OS populated these aligned buffers. Their pointers
        // remain live until after the queries and SetTokenInformation.
        let user_sid = unsafe { (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid };
        let original_owner = unsafe { (*owner.as_ptr().cast::<TOKEN_OWNER>()).Owner };
        let user_name = native_files::sid_string(user_sid).unwrap();
        let original_owner = native_files::sid_string(original_owner).unwrap();
        let classification = if original_owner == user_name {
            "token user"
        } else if original_owner == "S-1-5-32-544" {
            "Administrators group"
        } else {
            "another SID in the token"
        };
        eprintln!("D3 fixture primary token default owner is {classification}");

        let mut duplicate = std::ptr::null_mut();
        // SAFETY: this duplicates the same subject into a non-inheritable handle
        // with only the three access rights required by the fixture.
        assert_os(unsafe {
            DuplicateTokenEx(
                primary.0,
                TOKEN_QUERY | TOKEN_IMPERSONATE | TOKEN_ADJUST_DEFAULT,
                std::ptr::null(),
                SecurityImpersonation,
                TokenImpersonation,
                &mut duplicate,
            )
        });
        let duplicate = Token(duplicate);
        let default_owner = TOKEN_OWNER { Owner: user_sid };
        // SAFETY: the input is a live TOKEN_OWNER pointing at the valid user SID.
        assert_os(unsafe {
            SetTokenInformation(
                duplicate.0,
                TokenOwner,
                (&raw const default_owner).cast(),
                std::mem::size_of::<TOKEN_OWNER>() as u32,
            )
        });
        // SAFETY: Windows retains a reference to the valid duplicate for this thread.
        assert_os(unsafe { SetThreadToken(std::ptr::null(), duplicate.0) });
        let guard = Self(std::marker::PhantomData);
        let current = thread_token().expect("fixture thread must use its own token");
        let owner = token_info(&current, TokenOwner, std::mem::size_of::<TOKEN_OWNER>());
        // SAFETY: Windows returned the SID in the aligned buffer above.
        let scoped_owner = unsafe { (*owner.as_ptr().cast::<TOKEN_OWNER>()).Owner };
        assert_eq!(native_files::sid_string(scoped_owner).unwrap(), user_name);
        guard
    }
}

impl Drop for FixtureOwner {
    fn drop(&mut self) {
        // SAFETY: this non-Send guard stays on the thread it configured.
        if unsafe { RevertToSelf() } == 0 {
            // Continuing a test process with an unrestored context is unsafe.
            std::process::abort();
        }
    }
}

fn thread_token() -> Option<Token> {
    let mut raw = std::ptr::null_mut();
    // SAFETY: this queries the current thread's token using a writable output.
    if unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut raw) } != 0 {
        return Some(Token(raw));
    }
    let error = std::io::Error::last_os_error();
    assert_eq!(error.raw_os_error(), Some(ERROR_NO_TOKEN as i32), "{error}");
    None
}

fn token_info(
    token: &Token,
    class: TOKEN_INFORMATION_CLASS,
    structure_bytes: usize,
) -> Vec<std::mem::MaybeUninit<usize>> {
    let mut bytes = 0;
    // SAFETY: the null buffer and length zero request the required buffer size.
    unsafe { GetTokenInformation(token.0, class, std::ptr::null_mut(), 0, &mut bytes) };
    assert!(bytes as usize >= structure_bytes);
    let mut storage = vec![
        std::mem::MaybeUninit::<usize>::uninit();
        (bytes as usize).div_ceil(std::mem::size_of::<usize>())
    ];
    // SAFETY: the aligned storage has enough writable bytes for this query.
    assert_os(unsafe {
        GetTokenInformation(
            token.0,
            class,
            storage.as_mut_ptr().cast(),
            bytes,
            &mut bytes,
        )
    });
    storage
}

fn assert_os(status: i32) {
    assert_ne!(status, 0, "{}", std::io::Error::last_os_error());
}

struct Fixture {
    scope: TempDir,
    application: Application,
    // Keep the scoped owner through TempDir cleanup.
    _owner: FixtureOwner,
    _cloud: native_files::fixture_cloud::Scope,
}

impl Fixture {
    fn new(environment: Environment) -> Self {
        let owner_scope = FixtureOwner::install();
        let scope = Builder::new().prefix("vss-d3-new-").tempdir().unwrap();
        let cloud = native_files::fixture_cloud::Scope::bind(scope.path());
        let fixture = Self {
            scope,
            application: Application { environment },
            _owner: owner_scope,
            _cloud: cloud,
        };
        grant_fixture_acl(fixture.scope.path());
        fs::create_dir_all(fixture.root()).unwrap();
        fs::create_dir(fixture.scope.path().join("ledger")).unwrap();
        let marker = Identity {
            layout_version: 1,
            environment: environment.id().into(),
            application_id: fixture.application.app_id().into(),
        };
        fs::write(
            fixture.root().join("identity.json"),
            serialize(&marker).unwrap(),
        )
        .unwrap();
        fixture
    }
    fn root(&self) -> PathBuf {
        self.scope
            .path()
            .join("VisualStoryStudio")
            .join(self.application.app_id())
    }
    fn projects(&self) -> PathBuf {
        self.root().join("projects")
    }
    fn packages(&self) -> PathBuf {
        self.projects().join("packages")
    }
    fn host(&self) -> WindowsProjectHost {
        synthetic_host(self.scope.path(), self.application)
    }
    fn seed(&self, host: &WindowsProjectHost) {
        fs::write(
            self.scope.path().join("ledger/setup"),
            serialize(&host.setup_identity()).unwrap(),
        )
        .unwrap();
    }
    fn initialize(&self) -> WindowsProjectHost {
        let host = self.host();
        self.seed(&host);
        host.initialize_registry_from_setup().unwrap();
        host
    }
    fn child(&self, action: &str, operation_id: &str) -> ExitStatus {
        self.child_command(action, operation_id).status().unwrap()
    }

    fn child_command(&self, action: &str, operation_id: &str) -> Command {
        let mut command = Command::new(env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "windows_host::tests::native_child",
                "--nocapture",
            ])
            .env("VSS_D3_CHILD_ROOT", self.scope.path())
            .env("VSS_D3_CHILD_ENV", self.application.environment.id())
            .env("VSS_D3_CHILD_ID", operation_id)
            .env("VSS_D3_CHILD_ACTION", action)
            .env("VSS_D3_CRASH_BOUNDARY", action);
        command
    }
}

fn grant_fixture_acl(path: &Path) {
    let owner = setup::user_sid().unwrap();
    let grant = format!("*{owner}:(OI)(CI)(F)");
    let acl = Command::new("icacls")
        .arg(path)
        .args(["/grant:r", &grant, "/inheritance:r"])
        .output()
        .unwrap();
    assert!(acl.status.success(), "{acl:?}");
}

fn synthetic_host(local_parent: &Path, app: Application) -> WindowsProjectHost {
    let name = local_parent
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap();
    assert!(name.starts_with("vss-d3-new-"));
    assert_eq!(
        local_parent.parent().unwrap().canonicalize().unwrap(),
        env::temp_dir().canonicalize().unwrap(),
    );
    static PROCESS_IDENTITY: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let lock = PROCESS_IDENTITY.lock().unwrap();
    setup::identify_process(app).unwrap();
    drop(lock);
    WindowsProjectHost::from_local_parent(
        app,
        Release::embedded(),
        local_parent,
        setup::synthetic_ledger(&local_parent.join("ledger")),
    )
    .unwrap()
}

#[test]
fn native_child() {
    let Some(root) = env::var_os("VSS_D3_CHILD_ROOT") else {
        return;
    };
    let environment = match env::var("VSS_D3_CHILD_ENV").as_deref() {
        Ok("development") => Environment::Development,
        Ok("staging") => Environment::Staging,
        Ok("production") => Environment::Production,
        _ => panic!("invalid test environment"),
    };
    let _owner = FixtureOwner::install();
    let _cloud = native_files::fixture_cloud::Scope::bind(Path::new(&root));
    let host = synthetic_host(Path::new(&root), Application { environment });
    let id = env::var("VSS_D3_CHILD_ID").unwrap();
    #[cfg(feature = "command-preview")]
    if env::var("VSS_D3_CHILD_ACTION").as_deref() == Ok("command-committed") {
        command_service_tests::run_child(&host, &id);
        return;
    }
    #[cfg(feature = "command-preview")]
    if env::var("VSS_D3_CHILD_ACTION").as_deref() == Ok("command-busy") {
        command_service_tests::run_busy_child(&host, &id);
        return;
    }
    if env::var_os("VSS_D3_RESTORE_CAPTURE").is_some() {
        restore_tests::run_child(&host, Path::new(&root), &id);
        return;
    }
    if let Ok(registration) = env::var("VSS_D3_MOVE_REGISTRATION") {
        let packages = Path::new(&root)
            .join("VisualStoryStudio")
            .join(host.application.app_id())
            .join("projects")
            .join("packages");
        let receipt = host
            .move_project(&id, &registration, 1, &packages, "destination")
            .unwrap();
        panic!("process should have exited at a MOVE boundary: {receipt:?}");
    }
    if env::var("VSS_D3_CHILD_ACTION").as_deref() == Ok("expect-busy") {
        assert_eq!(
            host.new_project(&id, "busy", "Busy").unwrap_err().code,
            ErrorCode::ProjectBusy,
        );
        return;
    }
    if env::var("VSS_D3_CHILD_ACTION").as_deref() == Ok("expect-package-busy") {
        assert_eq!(
            host.read_project(&id, 1).unwrap_err().code,
            ErrorCode::ProjectBusy
        );
        return;
    }
    let receipt = host.new_project(&id, "selected", "Selected").unwrap();
    panic!("process should have exited at a boundary: {receipt:?}");
}

#[test]
fn all_windows_environments_new_and_scoped_write() {
    for environment in [
        Environment::Development,
        Environment::Staging,
        Environment::Production,
    ] {
        let fixture = Fixture::new(environment);
        let host = fixture.initialize();
        let id = new_operation_id().unwrap();
        let receipt = host.new_project(&id, "first-project", "Initial").unwrap();
        assert_eq!(receipt.generation, 1);
        let bundle = fixture.packages().join("first-project");
        assert!(bundle.join("assets").read_dir().unwrap().next().is_none());
        assert!(
            bundle
                .join("backups/pre-migration")
                .read_dir()
                .unwrap()
                .next()
                .is_some()
        );
        let initial = host.read_project(&receipt.registration_id, 1).unwrap();
        assert_eq!(initial.name, "Initial");
        let before = fs::read(bundle.join(DATABASE)).unwrap();
        assert!(
            host.test_write_display_name(&receipt.registration_id, 2, "invalid")
                .is_err()
        );
        host.validate_write_batch(&receipt.registration_id, 1)
            .unwrap();
        assert_eq!(fs::read(bundle.join(DATABASE)).unwrap(), before);
        host.test_write_display_name(&receipt.registration_id, 1, "Renamed")
            .unwrap();
        let changed = host.read_project(&receipt.registration_id, 1).unwrap();
        assert_eq!(changed.name, "Renamed");
        assert_eq!(
            host.recover_new(&id, false).unwrap(),
            NewRecovery::Committed(receipt)
        );
        // The project application IDs deliberately differ from FND-009.
        let db = crate::connect(&bundle.join(DATABASE), true).unwrap();
        assert_eq!(
            db.pragma_query_value::<i32, _>(None, "application_id", |row| row.get(0))
                .unwrap(),
            environment.product_application_id(),
        );
        assert_eq!(
            db.pragma_query_value::<i64, _>(None, "user_version", |row| row.get(0))
                .unwrap(),
            4,
        );
    }
}

#[test]
fn setup_gate_and_preflight_do_not_create_or_repair() {
    let fixture = Fixture::new(Environment::Production);
    let host = fixture.host();
    assert!(host.initialize_registry_from_setup().is_err());
    assert!(
        host.new_project(&new_operation_id().unwrap(), "none", "None")
            .is_err()
    );
    assert!(!fixture.projects().exists());
    fixture.seed(&host);
    let mut first = host.setup_identity();
    first.user_sid = "S-1-5-18".into();
    fs::write(
        fixture.scope.path().join("ledger/setup"),
        serialize(&first).unwrap(),
    )
    .unwrap();
    assert!(host.initialize_registry_from_setup().is_err());
    assert!(!fixture.projects().exists());
    let invalid = Release {
        version: Version::parse("0.2.0-alpha.1").unwrap(),
        maximum_schema: 4,
    };
    let ledger = setup::synthetic_ledger(&fixture.scope.path().join("ledger"));
    assert!(
        WindowsProjectHost::from_local_parent(
            fixture.application,
            invalid,
            fixture.scope.path(),
            ledger
        )
        .is_err()
    );
    assert!(!fixture.projects().exists());
    fixture.seed(&host);
    host.initialize_registry_from_setup().unwrap();
    let db_path = fixture.projects().join(REGISTRY);
    let original = fs::read(&db_path).unwrap();
    fs::rename(&db_path, fixture.projects().join("held.sqlite3")).unwrap();
    assert!(host.read_project(&new_operation_id().unwrap(), 1).is_err());
    assert!(host.initialize_registry_from_setup().is_err());
    assert!(!db_path.exists());
    assert_eq!(
        fs::read(fixture.projects().join("held.sqlite3")).unwrap(),
        original
    );
}

#[test]
fn incomplete_first_setup_claim_preserves_evidence_and_refuses_retry() {
    for proof_consumed in [false, true] {
        let fixture = Fixture::new(Environment::Development);
        let ledger_dir = fixture.scope.path().join("ledger");
        let proof_path = ledger_dir.join("setup");
        let claim_path = ledger_dir.join("anchor");
        let original_proof;
        {
            let host = fixture.host();
            fixture.seed(&host);
            assert_eq!(host.ledger.setup().unwrap(), Some(host.setup_identity()));
            assert!(host.ledger.anchor().unwrap().is_none());
            assert!(!fixture.projects().exists());
            original_proof = fs::read(&proof_path).unwrap();

            // Leave the persistent state at a first-setup boundary, before registry creation.
            host.ledger.claim().unwrap();
            if proof_consumed {
                host.ledger.consume_setup().unwrap();
            }
        }

        let original_claim = fs::read(&claim_path).unwrap();
        assert!(original_claim.is_empty());
        let reopened = fixture.host();
        assert_eq!(
            reopened.initialize_registry_from_setup().unwrap_err().code,
            IDENTITY,
        );
        assert_eq!(
            reopened
                .read_project(&new_operation_id().unwrap(), 1)
                .unwrap_err()
                .code,
            IDENTITY,
        );
        assert_eq!(fs::read(&claim_path).unwrap(), original_claim);
        if proof_consumed {
            assert!(native_files::absent(&proof_path).unwrap());
        } else {
            assert_eq!(fs::read(&proof_path).unwrap(), original_proof);
        }
        assert!(native_files::absent(&fixture.projects()).unwrap());
    }
}

#[test]
fn identity_and_sidecars_rejected_before_writes() {
    let fixture = Fixture::new(Environment::Production);
    let host = fixture.initialize();
    let receipt = host
        .new_project(&new_operation_id().unwrap(), "target", "Untouched")
        .unwrap();
    let db = fixture.packages().join("target").join(DATABASE);
    let registry = fixture.projects().join(REGISTRY);
    let before_db = fs::read(&db).unwrap();
    let before_registry = fs::read(&registry).unwrap();
    let marker = fixture.root().join("identity.json");
    let initial_marker = fs::read(&marker).unwrap();
    fs::write(
        &marker,
        br#"{"layout_version":1,"environment":"staging","application_id":"other"}"#,
    )
    .unwrap();
    assert!(
        host.test_write_display_name(&receipt.registration_id, 1, "Wrong environment")
            .is_err()
    );
    fs::write(&marker, &initial_marker).unwrap();
    let sidecar = db.with_file_name("project.sqlite3-journal");
    fs::write(&sidecar, b"preserve unresolved bytes").unwrap();
    assert_eq!(
        host.read_project(&receipt.registration_id, 1)
            .unwrap_err()
            .code,
        ErrorCode::DatabaseRecoveryRequired,
    );
    let unsupported = Release {
        version: Version::new(0, 0, 9),
        maximum_schema: 4,
    };
    let ledger = setup::synthetic_ledger(&fixture.scope.path().join("ledger"));
    assert!(
        WindowsProjectHost::from_local_parent(
            fixture.application,
            unsupported,
            fixture.scope.path(),
            ledger,
        )
        .is_err()
    );
    assert_eq!(fs::read(sidecar).unwrap(), b"preserve unresolved bytes");
    assert_eq!(fs::read(db).unwrap(), before_db);
    assert_eq!(fs::read(registry).unwrap(), before_registry);
}

#[test]
fn occupied_aliases_foreign_keys_copies_and_replacements_do_not_grant_access() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    fs::create_dir(fixture.packages().join("OCCUPIED")).unwrap();
    assert!(
        host.new_project(&new_operation_id().unwrap(), "occupied", "Occupied")
            .is_err()
    );
    for name in [
        "../outside",
        "sample:stream",
        "sample.",
        "NUL",
        "con",
        "C:\\windows",
        "sample~1",
    ] {
        assert!(
            host.new_project(&new_operation_id().unwrap(), name, "Invalid")
                .is_err()
        );
    }
    let receipt = host
        .new_project(&new_operation_id().unwrap(), "original", "Original")
        .unwrap();
    assert!(host.read_project(&new_operation_id().unwrap(), 1).is_err());
    let copy_root = fixture.packages().join("copy");
    fs::create_dir_all(copy_root.join("data")).unwrap();
    let root = fixture.packages().join("original");
    fs::copy(root.join(DESCRIPTOR), copy_root.join(DESCRIPTOR)).unwrap();
    fs::copy(root.join(DATABASE), copy_root.join(DATABASE)).unwrap();
    fs::rename(&root, fixture.packages().join("moved")).unwrap();
    fs::rename(copy_root, &root).unwrap();
    assert!(host.read_project(&receipt.registration_id, 1).is_err());
    assert!(!root.join(PROJECT_LOCK).exists());
    fs::rename(&root, fixture.packages().join("copy")).unwrap();
    fs::rename(fixture.packages().join("moved"), &root).unwrap();
    let database = root.join(DATABASE);
    let saved = database.with_file_name("saved.sqlite3");
    {
        let registry = Registry::open(&host).unwrap();
        let root = registry.package_parent.join("original");
        let _pinned = Pin::file(&root.join("data").join("project.sqlite3"), &host.owner).unwrap();
        assert!(fs::rename(&database, &saved).is_err());
    }
    fs::rename(&database, &saved).unwrap();
    fs::copy(&saved, &database).unwrap();
    assert!(host.read_project(&receipt.registration_id, 1).is_err());
}

#[test]
fn ads_hardlink_and_acl_are_detected() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let receipt = host
        .new_project(&new_operation_id().unwrap(), "checked", "Checked")
        .unwrap();
    let root = fixture.packages().join("checked");
    let db = root.join(DATABASE);
    let ads = db.with_file_name("project.sqlite3:other");
    fs::write(&ads, b"alternate stream").unwrap();
    assert!(host.read_project(&receipt.registration_id, 1).is_err());
    fs::remove_file(&ads).unwrap();
    let hard_link = db.with_file_name("hardlink.sqlite3");
    fs::hard_link(&db, &hard_link).unwrap();
    assert!(host.read_project(&receipt.registration_id, 1).is_err());
    fs::remove_file(&hard_link).unwrap();
    assert!(host.read_project(&receipt.registration_id, 1).is_ok());
    let status = Command::new("icacls")
        .arg(&db)
        .args(["/grant", "*S-1-1-0:(W)"])
        .output()
        .unwrap();
    assert!(status.status.success(), "{status:?}");
    assert!(host.read_project(&receipt.registration_id, 1).is_err());
}

#[test]
fn locks_contend_across_windows_processes() {
    let fixture = Fixture::new(Environment::Staging);
    let host = fixture.initialize();
    let receipt = host
        .new_project(&new_operation_id().unwrap(), "locked", "Locked")
        .unwrap();
    {
        let _registry = Registry::open(&host).unwrap();
        assert!(
            fixture
                .child("expect-busy", &new_operation_id().unwrap())
                .success()
        );
    }
    let _project_lock = Pin::lock(
        &fixture.packages().join("locked").join(PROJECT_LOCK),
        &host.owner,
    )
    .or_else(|_| {
        let registry = Registry::open(&host)?;
        Pin::lock(
            &registry.package_parent.join("locked").join(PROJECT_LOCK),
            &host.owner,
        )
    })
    .unwrap();
    assert!(
        fixture
            .child("expect-package-busy", &receipt.registration_id)
            .success()
    );
}

#[test]
fn child_exit_and_new_host_recover_each_boundary() {
    for boundary in ["intent", "prepared", "published", "pointer", "readback"] {
        let fixture = Fixture::new(Environment::Production);
        drop(fixture.initialize());
        let id = new_operation_id().unwrap();
        assert_eq!(fixture.child(boundary, &id).code(), Some(93), "{boundary}");
        let host = fixture.host();
        let initial = host.recover_new(&id, false).unwrap();
        if matches!(boundary, "intent" | "prepared") {
            assert_eq!(initial, NewRecovery::PausedBeforePublication);
            assert!(!fixture.packages().join("selected").exists());
            let stage_exists = fixture.packages().join(format!(".new-{id}")).exists();
            assert_eq!(stage_exists, boundary == "prepared");
            let resumed = host.recover_new(&id, true).unwrap();
            if boundary == "prepared" {
                assert_eq!(resumed, initial);
            } else {
                assert!(matches!(resumed, NewRecovery::Committed(_)));
            }
        } else {
            if boundary == "published" {
                assert_eq!(initial, NewRecovery::PublishedAwaitingActivation);
            } else {
                assert!(matches!(initial, NewRecovery::Committed(_)));
            }
            let confirmed = host.recover_new(&id, true).unwrap();
            assert_eq!(host.recover_new(&id, false).unwrap(), confirmed);
            let NewRecovery::Committed(receipt) = confirmed else {
                panic!("expected commit")
            };
            assert_eq!(
                host.read_project(&receipt.registration_id, 1).unwrap().name,
                "Selected"
            );
        }
        assert!(host.new_project(&id, "retry-elsewhere", "Retry").is_err());
        assert!(!fixture.packages().join("retry-elsewhere").exists());
        let distinct = host
            .new_project(&new_operation_id().unwrap(), "distinct", "Different")
            .unwrap();
        assert_ne!(distinct.operation_id, id);
    }
}

#[test]
fn published_conflicting_evidence_remains_unactivated() {
    let fixture = Fixture::new(Environment::Production);
    drop(fixture.initialize());
    let id = new_operation_id().unwrap();
    assert_eq!(fixture.child("published", &id).code(), Some(93));
    let host = fixture.host();
    let stage = fixture.packages().join(format!(".new-{id}"));
    fs::create_dir(&stage).unwrap();
    assert!(host.recover_new(&id, true).is_err());
    fs::remove_dir(stage).unwrap();
    let db = fixture.packages().join("selected").join(DATABASE);
    let initial = fs::read(&db).unwrap();
    fs::write(&db, b"damaged").unwrap();
    assert!(host.recover_new(&id, true).is_err());
    assert_eq!(fs::read(&db).unwrap(), b"damaged");
    fs::write(&db, initial).unwrap();
    assert!(matches!(
        host.recover_new(&id, true).unwrap(),
        NewRecovery::Committed(_)
    ));
}

#[test]
fn trusted_dos_folder_alias_resolves_to_pinned_canonical_name() {
    let fixture = Fixture::new(Environment::Development);
    let original = fixture.scope.path();
    let owner = setup::user_sid().unwrap();
    let original_name = original.file_name().unwrap().to_str().unwrap();
    let alias = original.with_file_name(original_name.to_ascii_uppercase());
    let (known, _pins) = native_files::pin_known_parent(&alias, &owner).unwrap();
    assert_eq!(
        known.as_os_str(),
        original.canonicalize().unwrap().as_os_str()
    );

    let original_wide = native_files::wide(original.as_os_str());
    let mut short = vec![0; 32_768];
    // SAFETY: the input path is terminated and the output buffer is writable.
    let written = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetShortPathNameW(
            original_wide.as_ptr(),
            short.as_mut_ptr(),
            short.len() as u32,
        )
    } as usize;
    if written != 0 {
        assert!(written < short.len());
        let short = PathBuf::from(String::from_utf16(&short[..written]).unwrap());
        if short.as_os_str() != original.as_os_str() {
            let (short_target, _pins) = native_files::pin_known_parent(&short, &owner).unwrap();
            assert_eq!(short_target.as_os_str(), known.as_os_str());
        }
    }

    let traversal = original.join(".").join("VisualStoryStudio");
    assert!(native_files::pin_known_parent(&traversal, &owner).is_err());
    let unmanaged_alias = known.join("VISUALSTORYSTUDIO");
    assert!(Pin::dir(&unmanaged_alias, &owner).is_err());
}

#[test]
fn fixture_owner_scope_restores_thread_context() {
    assert!(thread_token().is_none());
    let probe = Builder::new()
        .prefix("vss-d3-new-owner-probe-")
        .tempdir()
        .unwrap();
    grant_fixture_acl(probe.path());
    let user = setup::user_sid().unwrap();
    let owner = fixture_object_owner(probe.path());
    eprintln!(
        "D3 fixture object after DACL grant: owner={}, DACL present",
        if owner == user {
            "token user"
        } else if owner == "S-1-5-32-544" {
            "Administrators group"
        } else {
            "other"
        },
    );
    let observed = {
        let _cloud = native_files::fixture_cloud::Scope::bind(probe.path());
        native_files::pin_known_parent(probe.path(), &user)
    };
    if owner == user {
        observed.expect("the user's fixture with the explicit DACL must pass");
    } else {
        assert_eq!(
            observed.err().expect("different owner must fail").code,
            PATH,
        );
    }
    {
        let fixture = Fixture::new(Environment::Development);
        assert!(thread_token().is_some());
        // The host uses the production owner/DACL checks on these objects.
        // NEW also creates the SQLite journal, staging files and backup pair.
        let host = fixture.host();
        fixture.seed(&host);
        host.initialize_registry_from_setup().unwrap();
        host.new_project(&new_operation_id().unwrap(), "scope", "Owner scope")
            .unwrap();
    }
    assert!(thread_token().is_none());
}

fn fixture_object_owner(path: &Path) -> String {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT},
            DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
        },
    };
    let name = native_files::wide(path.as_os_str());
    let mut owner = std::ptr::null_mut();
    let mut acl = std::ptr::null_mut();
    let mut descriptor = std::ptr::null_mut();
    // SAFETY: the fixture path is NUL-terminated and all outputs are writable.
    let status = unsafe {
        GetNamedSecurityInfoW(
            name.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            &mut acl,
            std::ptr::null_mut(),
            &mut descriptor,
        )
    };
    assert_eq!(status, 0, "fixture security descriptor query failed");
    let observed = if owner.is_null() || acl.is_null() {
        None
    } else {
        Some(native_files::sid_string(owner))
    };
    // SAFETY: successful GetNamedSecurityInfoW transfers this allocation.
    unsafe { LocalFree(descriptor) };
    observed
        .expect("fixture must have both owner and DACL")
        .unwrap()
}

#[test]
fn cloud_root_status_is_fail_closed_outside_bound_fixture() {
    use native_files::{check_sync_root_status, fixture_cloud::Scope};
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_CLOUD_FILE_NOT_UNDER_SYNC_ROOT, ERROR_INVALID_FUNCTION,
        ERROR_NOT_A_CLOUD_FILE,
    };
    let fixture = Builder::new()
        .prefix("vss-d3-new-cloud-status-")
        .tempdir()
        .unwrap();
    let root = fixture.path().canonicalize().unwrap();
    let inside = root.join("nested");
    let outside = root.with_file_name("different-fixture");
    let win32 = |error| 0x8007_0000 | error;
    let unavailable = win32(ERROR_INVALID_FUNCTION);
    for code in [0, unavailable, win32(ERROR_ACCESS_DENIED), 0x8000_4005] {
        assert!(check_sync_root_status(code, &root).is_err());
    }
    for code in [ERROR_CLOUD_FILE_NOT_UNDER_SYNC_ROOT, ERROR_NOT_A_CLOUD_FILE] {
        assert!(check_sync_root_status(win32(code), &root).is_ok());
    }
    {
        let _scope = Scope::bind(fixture.path());
        assert!(check_sync_root_status(unavailable, &root).is_ok());
        assert!(check_sync_root_status(unavailable, &inside).is_ok());
        assert!(check_sync_root_status(unavailable, &outside).is_err());
        for code in [0, win32(ERROR_ACCESS_DENIED), 0x8000_4005] {
            assert!(check_sync_root_status(code, &inside).is_err());
        }
    }
    assert!(check_sync_root_status(unavailable, &root).is_err());
}

#[test]
fn move_same_volume_preserves_source_and_tracks_multiple_generations() {
    let fixture = Fixture::new(Environment::Production);
    let host = fixture.initialize();
    let creation = host
        .new_project(&new_operation_id().unwrap(), "old", "Original")
        .unwrap();
    host.test_write_display_name(&creation.registration_id, 1, "Saved in generation one")
        .unwrap();
    let old = fixture.packages().join("old");
    let pairs = old.join("backups").join("pre-migration");
    let first_pair = pairs.read_dir().unwrap().next().unwrap().unwrap().path();
    let extra_pair = pairs.join("backup-extra1");
    fs::create_dir(&extra_pair).unwrap();
    for filename in ["database.sqlite", "manifest.json"] {
        fs::copy(first_pair.join(filename), extra_pair.join(filename)).unwrap();
    }
    let source = snapshot_fixture(&old);
    let (_, pins) = native_files::pin_known_parent(&fixture.packages(), &host.owner).unwrap();
    let serial = pins.last().unwrap().id.volume_serial;
    {
        let registry = Registry::open(&host).unwrap();
        let format: i64 = registry
            .db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(format, 1);
    }
    let first = host
        .move_project(
            &new_operation_id().unwrap(),
            &creation.registration_id,
            1,
            &fixture.packages(),
            "moved",
        )
        .unwrap();
    assert_eq!(first.generation, 2);
    assert_eq!(first.project_id, creation.project_id);
    assert_eq!(first.registration_id, creation.registration_id);
    assert_eq!(snapshot_fixture(&old), source);
    assert!(host.read_project(&creation.registration_id, 1).is_err());
    assert!(
        host.validate_write_batch(&creation.registration_id, 1)
            .is_err()
    );
    assert_eq!(
        host.read_project(&first.registration_id, 2).unwrap().name,
        "Saved in generation one"
    );
    {
        let registry = Registry::open(&host).unwrap();
        let binding = registry.binding(&first.registration_id).unwrap();
        assert_eq!(binding.root.volume_serial, serial);
        assert_eq!(binding.database.volume_serial, serial);
        let count: i64 = registry
            .db
            .query_row("SELECT count(*) FROM active_binding", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 1);
        let format: i64 = registry
            .db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(format, 2);
    }
    let moved_pair = fixture
        .packages()
        .join("moved")
        .join("backups")
        .join("pre-migration")
        .join("backup-extra1");
    let held_pair = fixture.scope.path().join("held-extra");
    fs::rename(&moved_pair, &held_pair).unwrap();
    assert!(
        host.move_project(
            &new_operation_id().unwrap(),
            &first.registration_id,
            2,
            &fixture.packages(),
            "again",
        )
        .is_err()
    );
    fs::rename(held_pair, moved_pair).unwrap();
    let second = host
        .move_project(
            &new_operation_id().unwrap(),
            &first.registration_id,
            2,
            &fixture.packages(),
            "again",
        )
        .unwrap();
    assert_eq!(second.generation, 3);
    assert_eq!(
        host.recover_move(&first.operation_id, true).unwrap(),
        MoveRecovery::Committed(first.clone())
    );
    assert_eq!(
        host.recover_move(&second.operation_id, false).unwrap(),
        MoveRecovery::Committed(second)
    );
    assert_eq!(
        host.recover_new(&creation.operation_id, false).unwrap(),
        NewRecovery::Committed(creation)
    );
    assert_eq!(snapshot_fixture(&old), source);
}

#[test]
fn move_cross_volume_native_handle_serials_and_original_bytes() {
    let fixture = Fixture::new(Environment::Staging);
    let host = fixture.initialize();
    let target = Builder::new()
        .prefix("vss-d3-new-move-volume-")
        .tempdir_in(Path::new(env!("CARGO_MANIFEST_DIR")).join("target"))
        .unwrap();
    grant_fixture_acl(target.path());
    let _cloud = native_files::fixture_cloud::Scope::bind_target_volume(target.path());
    let (_, source_pins) =
        native_files::pin_known_parent(&fixture.packages(), &host.owner).unwrap();
    let (_, target_pins) = native_files::pin_known_parent(target.path(), &host.owner).unwrap();
    let source_volume = source_pins.last().unwrap().id.volume_serial;
    let target_volume = target_pins.last().unwrap().id.volume_serial;
    if source_volume == target_volume {
        eprintln!(
            "MOVE cross-volume skipped: Windows Temp and the Cargo build target are on the same NTFS volume"
        );
        return;
    }
    eprintln!(
        "MOVE used native NTFS volume identity {source_volume:#018x} -> {target_volume:#018x}"
    );
    let old = host
        .new_project(&new_operation_id().unwrap(), "source", "Cross volume")
        .unwrap();
    let source = snapshot_fixture(&fixture.packages().join("source"));
    let moved = host
        .move_project(
            &new_operation_id().unwrap(),
            &old.registration_id,
            1,
            target.path(),
            "cross",
        )
        .unwrap();
    let reopened = fixture.host();
    assert_eq!(
        reopened
            .read_project(&moved.registration_id, moved.generation)
            .unwrap()
            .name,
        "Cross volume"
    );
    let registry = Registry::open(&reopened).unwrap();
    let binding = registry.binding(&moved.registration_id).unwrap();
    assert_eq!(binding.root.volume_serial, target_volume);
    assert_eq!(binding.database.volume_serial, target_volume);
    assert_eq!(binding.lock.volume_serial, target_volume);
    assert_eq!(snapshot_fixture(&fixture.packages().join("source")), source);
}

#[test]
fn move_rejects_conflicts_and_unverified_persistent_inputs() {
    let fixture = Fixture::new(Environment::Development);
    let host = fixture.initialize();
    let old = host
        .new_project(&new_operation_id().unwrap(), "source", "Old")
        .unwrap();
    let old_path = fixture.packages().join("source");
    let operation = new_operation_id().unwrap();
    let packages = fixture.packages();
    fs::create_dir(packages.join("OCCUPIED")).unwrap();
    let stage = packages.join(format!(".move-{operation}"));
    fs::create_dir(&stage).unwrap();
    assert!(
        host.move_project(&operation, &old.registration_id, 1, &packages, "clear")
            .is_err()
    );
    fs::remove_dir(stage).unwrap();
    assert!(
        host.move_project(&operation, &old.registration_id, 1, &packages, "occupied")
            .is_err()
    );
    assert!(
        host.move_project(
            &operation,
            &old.registration_id,
            1,
            &old_path.join("data"),
            "nested"
        )
        .is_err()
    );
    fs::write(old_path.join("assets").join("unexplained.bin"), b"keep").unwrap();
    assert!(
        host.move_project(&operation, &old.registration_id, 1, &packages, "clear")
            .is_err()
    );
    assert_eq!(
        host.read_project(&old.registration_id, 1).unwrap().name,
        "Old"
    );
    assert!(host.recover_move(&operation, false).is_err());
    assert!(!packages.join("clear").exists());
    assert_eq!(
        fs::read(old_path.join("assets").join("unexplained.bin")).unwrap(),
        b"keep"
    );
}

#[test]
fn move_recovery_survives_native_process_exit_at_every_boundary() {
    for phase in [
        "move-intent",
        "move-prepared",
        "move-published",
        "move-pointer",
        "move-readback",
    ] {
        let fixture = Fixture::new(Environment::Production);
        let origin = fixture
            .initialize()
            .new_project(&new_operation_id().unwrap(), "source", "Original")
            .unwrap();
        let old_path = fixture.packages().join("source");
        let source = snapshot_fixture(&old_path);
        let operation = new_operation_id().unwrap();
        let result = fixture
            .child_command(phase, &operation)
            .env("VSS_D3_MOVE_REGISTRATION", &origin.registration_id)
            .status()
            .unwrap();
        assert_eq!(result.code(), Some(93), "{phase}");
        let reopened = fixture.host();
        let recovery = reopened.recover_move(&operation, false).unwrap();
        match phase {
            "move-intent" => {
                assert_eq!(recovery, MoveRecovery::PausedBeforePublication);
                assert!(reopened.read_project(&origin.registration_id, 1).is_err());
                let old_db = old_path.join(DATABASE);
                let source_pages = fs::read(&old_db).unwrap();
                let outside = crate::connect(&old_db, false).unwrap();
                outside
                    .execute("UPDATE projects SET name='out of band change'", [])
                    .unwrap();
                outside.close().unwrap();
                assert!(reopened.recover_move(&operation, false).is_err());
                assert!(reopened.recover_move(&operation, true).is_err());
                assert!(reopened.abandon_pending_move(&operation).is_err());
                assert!(!fixture.packages().join("destination").exists());
                fs::write(old_db, source_pages).unwrap();
                reopened.abandon_pending_move(&operation).unwrap();
                assert_eq!(
                    reopened.recover_move(&operation, true).unwrap(),
                    MoveRecovery::Abandoned
                );
                let retry = reopened
                    .move_project(
                        &new_operation_id().unwrap(),
                        &origin.registration_id,
                        1,
                        &fixture.packages(),
                        "destination",
                    )
                    .unwrap();
                assert_eq!(retry.generation, 3);
            }
            "move-prepared" => {
                assert_eq!(recovery, MoveRecovery::PausedBeforePublication);
                assert!(
                    reopened
                        .validate_write_batch(&origin.registration_id, 1)
                        .is_err()
                );
                reopened.abandon_pending_move(&operation).unwrap();
                assert_eq!(
                    reopened
                        .read_project(&origin.registration_id, 1)
                        .unwrap()
                        .name,
                    "Original"
                );
                assert!(
                    fixture
                        .packages()
                        .join(format!(".move-{operation}"))
                        .exists()
                );
            }
            "move-published" => {
                assert_eq!(recovery, MoveRecovery::PublishedAwaitingActivation);
                assert!(reopened.read_project(&origin.registration_id, 1).is_err());
                let destination = fixture.packages().join("destination");
                let db = destination.join(DATABASE);
                let original = fs::read(&db).unwrap();
                fs::write(&db, b"corrupt candidate").unwrap();
                assert!(reopened.recover_move(&operation, true).is_err());
                assert!(reopened.abandon_pending_move(&operation).is_err());
                assert_eq!(fs::read(&db).unwrap(), b"corrupt candidate");
                fs::write(db, original).unwrap();
                let resumed = reopened.recover_move(&operation, true).unwrap();
                assert!(matches!(resumed, MoveRecovery::Committed(_)));
            }
            _ => {
                assert!(matches!(recovery, MoveRecovery::Committed(_)));
                assert_eq!(reopened.recover_move(&operation, true).unwrap(), recovery);
                assert!(reopened.read_project(&origin.registration_id, 1).is_err());
                assert_eq!(
                    reopened
                        .read_project(&origin.registration_id, 2)
                        .unwrap()
                        .name,
                    "Original"
                );
            }
        }
        assert_eq!(snapshot_fixture(&old_path), source);
    }
}

fn snapshot_fixture(path: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn visit(root: &Path, parent: &Path, found: &mut Vec<(PathBuf, Vec<u8>)>) {
        for item in fs::read_dir(parent).unwrap() {
            let item = item.unwrap();
            if item.file_type().unwrap().is_dir() {
                visit(root, &item.path(), found);
            } else {
                let path = item.path();
                found.push((
                    path.strip_prefix(root).unwrap().into(),
                    fs::read(&path).unwrap(),
                ));
            }
        }
    }
    let mut found = Vec::new();
    visit(path, path, &mut found);
    found.sort();
    found
}

#[path = "restore_tests.rs"]
mod restore_tests;

#[path = "d09_tests.rs"]
mod d09_tests;

#[cfg(feature = "command-preview")]
#[path = "command_service_tests.rs"]
mod command_service_tests;
