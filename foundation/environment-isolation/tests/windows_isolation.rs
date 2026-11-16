use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::{env, fs, io};

use rusqlite::Connection;
use serde_json::{Value, json};
use vss_environment_isolation::{Environment, IsolationError, Resource, Store};

const CATEGORIES: [&str; 4] = ["config", "database", "log", "asset"];
const STATE_DIRS: [&str; 6] = ["config", "data", "logs", "assets", "cache", "backups"];
const DB_PATH: &str = "data/environment-fixture.sqlite3";
const LOG_PATH: &str = "logs/application.log";
const ASSET_PATH: &str = "assets/asset-sample.bin";

struct Fixture {
    root: PathBuf,
    parent: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = env::temp_dir();
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let root = parent.join(format!("vss-fnd009-{}-{id}", std::process::id()));
            match fs::create_dir(&root) {
                Ok(()) => return Self { root, parent },
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("creating synthetic root {root:?}: {error}"),
            }
        }
    }

    fn open(&self, environment: Environment) -> Store {
        Store::open(&self.root, environment).unwrap()
    }

    fn profile_root(&self, environment: Environment) -> PathBuf {
        self.root.join(environment.profile().application_id)
    }

    fn stage_executable(&self, environment: Environment) -> PathBuf {
        let from = match environment {
            Environment::Development => env!("CARGO_BIN_EXE_vss-development"),
            Environment::Staging => env!("CARGO_BIN_EXE_vss-staging"),
            Environment::Production => env!("CARGO_BIN_EXE_vss-production"),
        };
        let directory = self
            .root
            .join("install")
            .join(environment.profile().application_id);
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("vss-isolation-probe.exe");
        fs::copy(from, &path).unwrap();
        path
    }

    fn probe(
        &self,
        executable: &Path,
        requested: Environment,
        verb: &str,
        category: &str,
        value: Option<&str>,
    ) -> Output {
        let mut command = Command::new(executable);
        command
            .arg(&self.root)
            .args([requested.name(), verb, category]);
        if let Some(value) = value {
            command.arg(value);
        }
        command.output().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // The owned test directory must still resolve directly under Windows Temp.
        let Ok(parent) = self.parent.canonicalize() else {
            return;
        };
        let Ok(resolved) = self.root.canonicalize() else {
            return;
        };
        if self.root.file_name().is_some_and(|name| {
            name.to_string_lossy().starts_with("vss-fnd009-")
                && resolved.file_name() == Some(name)
                && resolved.parent() == Some(parent.as_path())
        }) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}

fn receipt(output: Output) -> Value {
    assert!(
        output.status.success(),
        "probe exited {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn payload(environment: Environment, category: &str, version: &str) -> String {
    let marker = format!("synthetic-{}-{category}-{version}", environment.name());
    if category == "config" {
        json!({ "fixture": marker }).to_string()
    } else if category == "log" {
        format!("{marker}\n")
    } else {
        marker
    }
}

#[test]
fn native_process_matrix_reads_and_writes_only_its_environment() {
    let fixture = Fixture::new();
    let executables =
        Environment::ALL.map(|environment| (environment, fixture.stage_executable(environment)));
    let mut identities = BTreeSet::new();
    let mut roots = BTreeSet::new();
    let mut directories = BTreeSet::new();
    let mut database_ids = BTreeSet::new();

    for (environment, executable) in &executables {
        let expected = environment.profile();
        let root = fixture.profile_root(*environment);
        let read_before = receipt(fixture.probe(executable, *environment, "read", "config", None));
        assert!(read_before["value"].is_null());
        let root = root.canonicalize().unwrap();
        assert_eq!(
            executable.parent().unwrap().file_name().unwrap(),
            expected.application_id
        );
        assert!(roots.insert(root.clone()));
        assert!(identities.insert(expected.application_id));
        for name in STATE_DIRS {
            assert!(directories.insert(root.join(name).canonicalize().unwrap()));
        }
        for category in CATEGORIES {
            for version in ["first", "second"] {
                let bytes = payload(*environment, category, version);
                let wrote = receipt(fixture.probe(
                    executable,
                    *environment,
                    "write",
                    category,
                    Some(&bytes),
                ));
                assert_eq!(wrote["environment"], environment.name());
                assert_eq!(wrote["application_id"], expected.application_id);
                assert_eq!(wrote["operation"], "write");
                assert_eq!(wrote["resource"], category);
                assert!(wrote["pid"].as_u64().is_some_and(|pid| pid != 0));
                assert_eq!(PathBuf::from(wrote["root"].as_str().unwrap()), root);
            }
        }
        let db = Connection::open_with_flags(
            root.join(DB_PATH),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let id: i32 = db
            .pragma_query_value(None, "application_id", |row| row.get(0))
            .unwrap();
        assert_eq!(id, expected.sqlite_application_id);
        assert!(database_ids.insert(id));
        let integrity: String = db
            .pragma_query_value(None, "integrity_check", |row| row.get(0))
            .unwrap();
        assert_eq!(integrity, "ok");
        println!(
            "FND009_IDENTITY {} {} {id:#010x}",
            environment.name(),
            expected.application_id
        );
    }

    for (active, executable) in &executables {
        for requested in Environment::ALL
            .into_iter()
            .filter(|requested| requested != active)
        {
            for category in CATEGORIES {
                for (verb, value) in [("read", None), ("write", Some("cross-environment"))] {
                    let denied = fixture.probe(executable, requested, verb, category, value);
                    assert_eq!(denied.status.code(), Some(2));
                    assert!(denied.stdout.is_empty());
                    assert!(
                        String::from_utf8_lossy(&denied.stderr).starts_with("CROSS_ENVIRONMENT:")
                    );
                }
            }
        }
    }

    for (active, executable) in &executables {
        for category in CATEGORIES {
            let got = receipt(fixture.probe(executable, *active, "read", category, None));
            assert_eq!(got["operation"], "read");
            assert_eq!(got["application_id"], active.profile().application_id);
            let bytes: Vec<u8> = serde_json::from_value(got["value"].clone()).unwrap();
            let mut expected = String::new();
            if category == "log" {
                expected.push_str(&payload(*active, "log", "first"));
            }
            expected.push_str(&payload(*active, category, "second"));
            assert_eq!(bytes, expected.as_bytes(), "{active:?} {category}");
        }
    }

    assert_eq!(roots.len(), 3);
    assert_eq!(identities.len(), 3);
    assert_eq!(database_ids.len(), 3);
    assert_eq!(directories.len(), 18);
    println!(
        "FND009_MATRIX 3 environments, 24 writes, 12 persistent reads, 48 cross-environment denials"
    );
}

#[test]
fn rejects_foreign_settings_and_database_without_changing_them() {
    let fixture = Fixture::new();
    let source = fixture.open(Environment::Staging);
    let target = fixture.open(Environment::Production);
    for (kind, name, first, next) in [
        (
            Resource::Settings,
            "config/settings.json",
            b"{\"first\":true}".as_slice(),
            b"{\"next\":true}".as_slice(),
        ),
        (
            Resource::Database,
            DB_PATH,
            b"staging-only".as_slice(),
            b"overwrite-attempt".as_slice(),
        ),
    ] {
        source.write(Environment::Staging, kind, first).unwrap();
        let foreign = target.root().join(name);
        fs::copy(source.root().join(name), &foreign).unwrap();
        let before = fs::read(&foreign).unwrap();
        assert!(matches!(
            target.read(Environment::Production, kind),
            Err(IsolationError::BindingMismatch(_))
        ));
        assert!(matches!(
            target.write(Environment::Production, kind, next),
            Err(IsolationError::BindingMismatch(_))
        ));
        assert_eq!(fs::read(&foreign).unwrap(), before);
    }
}

#[test]
fn refuses_unowned_or_wrong_version_data_without_automatic_adoption() {
    let fixture = Fixture::new();
    let active = Environment::Development;
    let root = fixture.profile_root(active);
    fs::create_dir(&root).unwrap();
    fs::write(root.join("unbound-data"), b"keep").unwrap();
    assert!(matches!(
        Store::open(&fixture.root, active),
        Err(IsolationError::BindingMismatch(_))
    ));
    assert!(!root.join("identity.json").exists());
    assert_eq!(fs::read(root.join("unbound-data")).unwrap(), b"keep");

    let staging = fixture.open(Environment::Staging);
    fs::copy(
        staging.root().join("identity.json"),
        root.join("identity.json"),
    )
    .unwrap();
    assert!(matches!(
        Store::open(&fixture.root, active),
        Err(IsolationError::BindingMismatch(_))
    ));
    assert!(!root.join("data").exists());

    staging
        .write(Environment::Staging, Resource::Database, b"present")
        .unwrap();
    let path = staging.root().join(DB_PATH);
    let db = Connection::open(&path).unwrap();
    db.pragma_update(None, "user_version", 2).unwrap();
    drop(db);
    let before = fs::read(&path).unwrap();
    assert!(matches!(
        staging.read(Environment::Staging, Resource::Database),
        Err(IsolationError::BindingMismatch(_))
    ));
    assert!(matches!(
        staging.write(Environment::Staging, Resource::Database, b"no"),
        Err(IsolationError::BindingMismatch(_))
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn rejects_an_asset_directory_junction_to_another_environment() {
    let fixture = Fixture::new();
    let other = fixture.open(Environment::Staging);
    let active = fixture.open(Environment::Development);
    other
        .write(
            Environment::Staging,
            Resource::Asset("sample"),
            b"staging asset",
        )
        .unwrap();
    let link = fixture
        .profile_root(Environment::Development)
        .join("assets");
    let target = fixture.profile_root(Environment::Staging).join("assets");
    fs::remove_dir(&link).unwrap();

    let made = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "$ErrorActionPreference='Stop'; New-Item -ItemType Junction -Path $env:VSS_FND009_LINK -Target $env:VSS_FND009_TARGET | Out-Null",
        ])
        .env("VSS_FND009_LINK", &link)
        .env("VSS_FND009_TARGET", &target)
        .output()
        .unwrap();
    assert!(
        made.status.success(),
        "junction setup: {}",
        String::from_utf8_lossy(&made.stderr)
    );

    let read = active.read(Environment::Development, Resource::Asset("sample"));
    let write = active.write(
        Environment::Development,
        Resource::Asset("sample"),
        b"changed",
    );
    fs::remove_dir(&link).unwrap();
    assert!(matches!(read, Err(IsolationError::UnsafePath(_))));
    assert!(matches!(write, Err(IsolationError::UnsafePath(_))));
    assert_eq!(
        fs::read(other.root().join(ASSET_PATH)).unwrap(),
        b"staging asset"
    );
}

#[test]
fn rejects_hardlinked_logs_and_sqlite_sidecars() {
    let fixture = Fixture::new();
    let other = fixture.open(Environment::Production);
    let active = fixture.open(Environment::Development);
    other
        .write(Environment::Production, Resource::Log, b"retained")
        .unwrap();
    active
        .write(Environment::Development, Resource::Database, b"original")
        .unwrap();
    let victim = other.root().join(LOG_PATH);
    let redirected_log = active.root().join(LOG_PATH);
    let redirected_journal = active.root().join(format!("{DB_PATH}-journal"));

    fs::hard_link(&victim, &redirected_log).unwrap();
    fs::hard_link(&victim, &redirected_journal).unwrap();
    for resource in [Resource::Log, Resource::Database] {
        assert!(matches!(
            active.read(Environment::Development, resource),
            Err(IsolationError::UnsafePath(_))
        ));
        assert!(matches!(
            active.write(Environment::Development, resource, b"changed"),
            Err(IsolationError::UnsafePath(_))
        ));
    }
    assert_eq!(fs::read(&victim).unwrap(), b"retained");
}

#[test]
fn asset_keys_cannot_select_paths() {
    let fixture = Fixture::new();
    let store = fixture.open(Environment::Development);
    for key in [
        "",
        "..",
        "../sample",
        r"folder\sample",
        r"C:\asset",
        "sample:stream",
        "A",
        "name.",
    ] {
        let resource = Resource::Asset(key);
        assert!(matches!(
            store.read(Environment::Development, resource),
            Err(IsolationError::InvalidAssetKey)
        ));
        assert!(matches!(
            store.write(Environment::Development, resource, b"payload"),
            Err(IsolationError::InvalidAssetKey)
        ));
    }
    assert_eq!(
        fs::read_dir(store.root().join("assets")).unwrap().count(),
        0
    );
}
