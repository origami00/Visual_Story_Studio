//! Windows Rust entry point for first registration and NEW.
mod assets;
pub use assets::parse_relative as asset_path_components;
#[cfg(all(test, feature = "command-preview"))]
mod command;
mod intake;
mod native_files;
mod project;
mod registry;
mod relocate;
mod restore;
pub use relocate::MoveRecovery;
pub use restore::{CaptureReceipt, OfflineRecovery, OfflineRestoreReceipt};
mod setup;

#[cfg(test)]
mod tests;

use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use semver::Version;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{Environment, ErrorCode, MigrationError, Result, WithCode, product_preflight};

pub use intake::Fixed001Source;
use native_files::{FileId, Pin, absent, create_file, read_regular};
pub(super) use project::ManagedProject;
use registry::Registry;
use setup::Ledger;

const PATH: ErrorCode = ErrorCode::DatabasePathInvalid;
const IDENTITY: ErrorCode = ErrorCode::DatabaseIdentityMismatch;
const SQL: ErrorCode = ErrorCode::MigrationSqlFailed;
const DATABASE: &str = "data/project.sqlite3";
const DESCRIPTOR: &str = "project.vss.json";
const PROJECT_LOCK: &str = ".vss-migration.lock";
const REGISTRY: &str = "registry.sqlite3";
const REGISTRY_LOCK: &str = ".vss-registry.lock";
const SCHEMA: i64 = 4;

#[cfg(all(feature = "production-host", feature = "d09-preview"))]
compile_error!("D09 candidate is unavailable for Production");

#[cfg(all(feature = "production-host", feature = "command-preview"))]
compile_error!("CommandService preview is unavailable for Production");

fn stable_schema() -> i64 {
    SCHEMA
}

fn is_stable_schema(schema: &i64) -> bool {
    *schema == SCHEMA
}

#[cfg(all(feature = "staging-host", feature = "production-host"))]
compile_error!("select at most one Windows product host environment");

#[cfg(feature = "production-host")]
const ACTIVE: Environment = Environment::Production;
#[cfg(all(not(feature = "production-host"), feature = "staging-host"))]
const ACTIVE: Environment = Environment::Staging;
#[cfg(not(any(feature = "production-host", feature = "staging-host")))]
const ACTIVE: Environment = Environment::Development;

struct Release {
    version: Version,
    maximum_schema: i64,
}

impl Release {
    // P0-08 verifies the installed product against this embedded record.
    fn embedded() -> Self {
        #[cfg(all(feature = "d09-preview", not(test)))]
        {
            Self::d09_candidate()
        }
        #[cfg(any(not(feature = "d09-preview"), test))]
        Self {
            version: Version::new(0, 1, 0),
            maximum_schema: SCHEMA,
        }
    }
    #[cfg(any(feature = "d09-preview", test))]
    fn d09_candidate() -> Self {
        Self {
            version: Version::new(0, 1, 0),
            maximum_schema: crate::lineage::D09_SCHEMA,
        }
    }

    fn allows(&self, schema: i64) -> bool {
        (SCHEMA..=self.maximum_schema).contains(&schema)
    }
}

#[derive(Clone, Copy)]
struct Application {
    environment: Environment,
}

impl Application {
    fn app_id(self) -> &'static str {
        match self.environment {
            Environment::Development => "com.visualstorystudio.desktop.development",
            Environment::Staging => "com.visualstorystudio.desktop.staging",
            Environment::Production => "com.visualstorystudio.desktop.production",
        }
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Identity {
    layout_version: u32,
    environment: String,
    application_id: String,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct FirstSetup {
    format: u32,
    user_sid: String,
    identity: Identity,
    root: FileId,
    root_marker: FileId,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Anchor {
    setup: FirstSetup,
    projects: FileId,
    registry: FileId,
    registry_lock: FileId,
    target_parent: FileId,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Descriptor {
    package_format_version: u32,
    project_id: String,
    environment_id: String,
    application_id: i32,
    database: String,
    registration_id: String,
    generation: i64,
    operation_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    descriptor: Descriptor,
    root_path: PathBuf,
    root: FileId,
    database: FileId,
    lock: FileId,
    verified_schema_version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    binding: Binding,
    database_sha256: String,
    descriptor_sha256: String,
    // D3 NEW has an empty business inventory. D4 has separate reconciliation.
    initial_empty_inventory: bool,
    initial_pair_directory: String,
    initial_pair_db_sha256: String,
    initial_pair_manifest_sha256: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    #[serde(default = "stable_schema", skip_serializing_if = "is_stable_schema")]
    schema: i64,
    descriptor: Descriptor,
    display_name: String,
    stage: PathBuf,
    final_root: PathBuf,
    parent: FileId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    intake: Option<intake::Intake>,
}

impl Intent {
    fn validate(&self, registry: &Registry<'_>, operation: &str) -> Result<()> {
        registry.host.validate_descriptor(&self.descriptor)?;
        let name = self
            .final_root
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| invalid("missing target name"))?;
        validate_name(name)?;
        let stage_prefix = match &self.intake {
            Some(intake) => {
                intake.validate()?;
                ".import-"
            }
            None => {
                validate_display_name(&self.display_name)?;
                ".new-"
            }
        };
        if self.descriptor.operation_id != operation
            || self.descriptor.generation != 1
            || !registry.host.release.allows(self.schema)
            || (self.intake.is_some() && self.schema != SCHEMA)
            || self.final_root != registry.package_parent.join(name)
            || self.stage
                != registry
                    .package_parent
                    .join(format!("{stage_prefix}{operation}"))
            || self.parent != registry.target_parent.id
        {
            return Err(invalid("invalid recorded package locations or generation"));
        }
        Ok(())
    }
}

/// Generates a UUID v4. Save it before requesting NEW to query a lost receipt.
pub fn new_operation_id() -> Result<String> {
    use std::fmt::Write;
    let mut random = [0_u8; 16];
    getrandom::fill(&mut random).code(ErrorCode::MigrationContextInvalid)?;
    random[6] = random[6] & 0x0f | 0x40;
    random[8] = random[8] & 0x3f | 0x80;
    let mut id = String::with_capacity(36);
    for (index, byte) in random.into_iter().enumerate() {
        if [4, 6, 8, 10].contains(&index) {
            id.push('-');
        }
        write!(id, "{byte:02x}").expect("formatting to String cannot fail");
    }
    Ok(id)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActivationReceipt {
    pub operation_id: String,
    pub project_id: String,
    pub registration_id: String,
    pub generation: i64,
}

impl From<&Descriptor> for ActivationReceipt {
    fn from(value: &Descriptor) -> Self {
        Self {
            operation_id: value.operation_id.clone(),
            project_id: value.project_id.clone(),
            registration_id: value.registration_id.clone(),
            generation: value.generation,
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum NewRecovery {
    PausedBeforePublication,
    PublishedAwaitingActivation,
    Committed(ActivationReceipt),
}

#[derive(Debug, Eq, PartialEq)]
pub struct ProjectBatch {
    pub name: String,
    pub updated_at: i64,
}

/// Trusted Windows Rust host for a compiled environment.
pub struct WindowsProjectHost {
    application: Application,
    release: Release,
    capture_commands: relocate::CommandHistory,
    root: PathBuf,
    owner: String,
    root_pin: Pin,
    marker_pin: Pin,
    ledger: Ledger,
    _ancestors: Vec<Pin>,
    family: Pin,
    install_root: Option<PathBuf>,
}

impl WindowsProjectHost {
    /// Resolves the compiled environment via Windows Known Folder.
    /// Creates no folders, Windows registry values, SQLite files or locks.
    pub fn open() -> Result<Self> {
        let app = Application {
            environment: ACTIVE,
        };
        let release = Release::embedded();
        preflight(app, &release)?;
        setup::identify_process(app)?;
        let mut host = Self::from_local_parent(
            app,
            release,
            &setup::local_app_data()?,
            Ledger::Windows(app),
        )?;
        let executable = std::env::current_exe()
            .and_then(|path| path.canonicalize())
            .code(PATH)?;
        let install = executable
            .parent()
            .ok_or_else(|| invalid("cannot establish installed process directory"))?;
        if host.root.starts_with(install) || executable.starts_with(&host.root) {
            return Err(invalid(
                "project host storage and installed process directory overlap",
            ));
        }
        host.install_root = Some(install.to_path_buf());
        Ok(host)
    }

    fn from_local_parent(
        application: Application,
        release: Release,
        parent: &Path,
        ledger: Ledger,
    ) -> Result<Self> {
        preflight(application, &release)?;
        let owner = setup::user_sid()?;
        let (parent, ancestors) = native_files::pin_known_parent(parent, &owner)?;
        let family_path = parent.join("VisualStoryStudio");
        let family = Pin::dir(&family_path, &owner)?;
        let root = family_path.join(application.app_id());
        let root_pin = Pin::dir(&root, &owner)?;
        let marker_pin = Pin::file(&root.join("identity.json"), &owner)?;
        let host = Self {
            application,
            release,
            capture_commands: relocate::CommandHistory::Empty,
            root,
            owner,
            root_pin,
            marker_pin,
            ledger,
            _ancestors: ancestors,
            family,
            install_root: None,
        };
        host.revalidate_root()?;
        Ok(host)
    }

    fn setup_identity(&self) -> FirstSetup {
        FirstSetup {
            format: 1,
            user_sid: self.owner.clone(),
            identity: Identity {
                layout_version: 1,
                environment: self.application.environment.id().into(),
                application_id: self.application.app_id().into(),
            },
            root: self.root_pin.id,
            root_marker: self.marker_pin.id,
        }
    }

    fn revalidate_root(&self) -> Result<()> {
        self.family.revalidate(true, &self.owner)?;
        self.root_pin.revalidate(true, &self.owner)?;
        self.marker_pin.revalidate(false, &self.owner)?;
        let actual = parse::<Identity>(&read_regular(
            &self.root.join("identity.json"),
            &self.owner,
            4096,
        )?)?;
        if actual != self.setup_identity().identity {
            return Err(invalid("FND-009 identity does not match the compiled host"));
        }
        Ok(())
    }

    /// Consumes a matching independent first-install proof from Windows setup.
    pub fn initialize_registry_from_setup(&self) -> Result<()> {
        preflight(self.application, &self.release)?;
        self.revalidate_root()?;
        let setup = self.setup_identity();
        if self.ledger.anchor()?.is_some() {
            return Err(invalid("registry was already initialized"));
        }
        if self.ledger.setup()?.as_ref() != Some(&setup) || !absent(&self.root.join("projects"))? {
            return Err(invalid("first-registration state is unconfirmed"));
        }
        self.ledger.claim()?;
        self.ledger.consume_setup()?;
        let dir = self.root.join("projects");
        fs::create_dir(&dir).code(PATH)?;
        let projects = Pin::dir(&dir, &self.owner)?;
        let target = dir.join("packages");
        fs::create_dir(&target).code(PATH)?;
        let target_parent = Pin::dir(&target, &self.owner)?;
        let lock = dir.join(REGISTRY_LOCK);
        create_file(&lock, b"")?;
        let registry_lock = Pin::lock(&lock, &self.owner)?;
        let db = dir.join(REGISTRY);
        create_file(&db, b"")?;
        let registry = Pin::file(&db, &self.owner)?;
        let anchor = Anchor {
            setup,
            projects: projects.id,
            registry: registry.id,
            registry_lock: registry_lock.id,
            target_parent: target_parent.id,
        };
        Registry::initialize(&db, &anchor)?;
        flush_database(&db)?;
        registry.revalidate(false, &self.owner)?;
        self.ledger.complete(&anchor)?;
        if self.ledger.anchor()?.as_ref() != Some(&anchor) {
            return Err(unknown("first registry anchor could not be read back"));
        }
        drop(registry_lock);
        let _confirmed = Registry::open(self)?;
        Ok(())
    }

    fn validate_descriptor(&self, descriptor: &Descriptor) -> Result<()> {
        validate_uuid(&descriptor.operation_id)?;
        validate_uuid(&descriptor.registration_id)?;
        validate_uuid(&descriptor.project_id)?;
        if descriptor.package_format_version != 1
            || descriptor.generation < 1
            || descriptor.database != DATABASE
            || descriptor.environment_id != self.application.environment.id()
            || descriptor.application_id != self.application.environment.product_application_id()
        {
            return Err(invalid("invalid package descriptor"));
        }
        Ok(())
    }
}

fn preflight(application: Application, release: &Release) -> Result<()> {
    let capability = product_preflight(application.environment, &release.version)?;
    let stable =
        capability.maximum_schema == release.maximum_schema && release.maximum_schema == SCHEMA;
    let candidate = cfg!(any(feature = "d09-preview", test))
        && application.environment != Environment::Production
        && release.version == Version::new(0, 1, 0)
        && capability.maximum_schema == SCHEMA
        && release.maximum_schema == crate::lineage::D09_SCHEMA;
    if capability.application_id != application.environment.product_application_id()
        || (!stable && !candidate)
    {
        return Err(invalid(
            "embedded release capability is unavailable for this environment",
        ));
    }
    crate::lineage::validate_through(release.maximum_schema)?;
    Ok(())
}

fn validate_uuid(value: &str) -> Result<()> {
    if value.len() != 36
        || value.as_bytes()[14] != b'4'
        || !matches!(value.as_bytes()[19], b'8' | b'9' | b'a' | b'b')
        || !value.bytes().enumerate().all(|(index, byte)| {
            if [8, 13, 18, 23].contains(&index) {
                byte == b'-'
            } else {
                byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
            }
        })
    {
        return Err(invalid("expected a canonical UUID v4"));
    }
    Ok(())
}

fn validate_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.len() > 64
        || !name.as_bytes()[0].is_ascii_alphanumeric()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        || matches!(name, "con" | "prn" | "aux" | "nul")
        || (name.len() == 4
            && (name.starts_with("com") || name.starts_with("lpt"))
            && name.as_bytes()[3].is_ascii_digit())
    {
        return Err(invalid("NEW requires a safe lowercase package name"));
    }
    Ok(())
}

fn validate_display_name(name: &str) -> Result<()> {
    if name.trim().is_empty() || name.len() > 4096 || name.contains('\0') {
        return Err(invalid("invalid Project display name"));
    }
    Ok(())
}

fn ensure_absent(path: &Path) -> Result<()> {
    if !absent(path)? {
        return Err(MigrationError::new(
            PATH,
            format!("target is occupied: {}", path.display()),
        ));
    }
    Ok(())
}

fn flush_database(path: &Path) -> Result<()> {
    OpenOptions::new()
        .write(true)
        .open(path)
        .and_then(|file| file.sync_all())
        .code(PATH)
}

fn timestamp() -> Result<i64> {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .code(SQL)?
            .as_millis(),
    )
    .code(SQL)
}

fn invalid(message: impl std::fmt::Display) -> MigrationError {
    MigrationError::new(IDENTITY, message)
}

fn unknown(message: impl std::fmt::Display) -> MigrationError {
    MigrationError::new(ErrorCode::MigrationCommitUnknown, message)
}

fn io_error() -> MigrationError {
    MigrationError::new(PATH, std::io::Error::last_os_error())
}

fn serialize(value: &impl Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(value).code(IDENTITY)
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).code(IDENTITY)
}

fn boundary(_name: &str) {
    #[cfg(test)]
    if std::env::var("VSS_D3_CRASH_BOUNDARY").as_deref() == Ok(_name) {
        std::process::exit(93);
    }
}
