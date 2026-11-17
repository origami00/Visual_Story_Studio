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
        Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "windows_host::tests::native_child",
                "--nocapture",
            ])
            .env("VSS_D3_CHILD_ROOT", self.scope.path())
            .env("VSS_D3_CHILD_ENV", self.application.environment.id())
            .env("VSS_D3_CHILD_ID", operation_id)
            .env("VSS_D3_CHILD_ACTION", action)
            .env("VSS_D3_CRASH_BOUNDARY", action)
            .status()
            .unwrap()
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
