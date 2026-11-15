//! Application-side storage binding for the Windows Foundation fixture.

#[cfg(not(windows))]
compile_error!("VSS Foundation environment isolation requires native Windows.");

mod files;
pub mod probe;
mod sqlite;

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

const LAYOUT_VERSION: u32 = 1;
const IDENTITY_FILE: &str = "identity.json";
const DIRECTORIES: [&str; 6] = ["config", "data", "logs", "assets", "cache", "backups"];

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Environment {
    Development,
    Staging,
    Production,
}

#[derive(Clone, Copy, Debug)]
pub struct Profile {
    pub application_id: &'static str,
    pub sqlite_application_id: i32,
}

impl Environment {
    pub const ALL: [Self; 3] = [Self::Development, Self::Staging, Self::Production];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::Staging => "staging",
            Self::Production => "production",
        }
    }

    pub const fn profile(self) -> Profile {
        match self {
            Self::Development => Profile {
                application_id: "com.visualstorystudio.desktop.development",
                sqlite_application_id: 0x5653_5301,
            },
            Self::Staging => Profile {
                application_id: "com.visualstorystudio.desktop.staging",
                sqlite_application_id: 0x5653_5302,
            },
            Self::Production => Profile {
                application_id: "com.visualstorystudio.desktop.production",
                sqlite_application_id: 0x5653_5303,
            },
        }
    }

    fn require(self, requested: Self) -> Result<(), IsolationError> {
        if self == requested {
            Ok(())
        } else {
            Err(IsolationError::CrossEnvironment {
                active: self,
                requested,
            })
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Resource<'a> {
    Settings,
    Database,
    Log,
    Asset(&'a str),
}

#[derive(Debug, Error)]
pub enum IsolationError {
    #[error("{active:?} cannot access {requested:?}")]
    CrossEnvironment {
        active: Environment,
        requested: Environment,
    },
    #[error("unsafe storage path: {0}")]
    UnsafePath(PathBuf),
    #[error("invalid asset storage key")]
    InvalidAssetKey,
    #[error("storage ownership or version does not match: {0}")]
    BindingMismatch(PathBuf),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    layout_version: u32,
    environment: Environment,
    application_id: String,
}

impl Binding {
    fn new(environment: Environment) -> Self {
        Self {
            layout_version: LAYOUT_VERSION,
            environment,
            application_id: environment.profile().application_id.into(),
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    binding: Binding,
    value: Value,
}

/// An environment is selected by the host at startup. Resource requests carry the
/// environment they refer to and never supply their own directories or database paths.
pub struct Store {
    environment: Environment,
    root: PathBuf,
    // Keep the bound root and its ancestors open without sharing deletion.
    _directories: Vec<File>,
}

impl Store {
    /// Bind to one environment under an existing, trusted local parent directory.
    /// A pre-existing environment directory must already carry its own binding.
    pub fn open(parent: &Path, environment: Environment) -> Result<Self, IsolationError> {
        let mut directories = files::pin_local_directory_chain(parent)?;
        let root = parent
            .canonicalize()?
            .join(environment.profile().application_id);
        let created = files::create_dir_if_absent(&root)?;
        directories.push(files::pin_directory(&root)?);
        let store = Self {
            environment,
            root,
            _directories: directories,
        };
        if created {
            let identity = store.root.join(IDENTITY_FILE);
            let contents = serde_json::to_vec(&Binding::new(environment))?;
            files::publish_bytes(&identity, &contents, false)?;
        }
        store.check_root_binding()?;
        for name in DIRECTORIES {
            let path = store.root.join(name);
            files::create_dir_if_absent(&path)?;
            files::pin_directory(&path)?;
        }
        Ok(store)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn read(
        &self,
        environment: Environment,
        resource: Resource<'_>,
    ) -> Result<Option<Vec<u8>>, IsolationError> {
        let (path, _directory) = self.resolve(environment, resource)?;
        match resource {
            Resource::Settings => self
                .settings(&path)?
                .map(|settings| serde_json::to_vec(&settings.value))
                .transpose()
                .map_err(IsolationError::from),
            Resource::Database => sqlite::read(&path, self.environment),
            Resource::Log | Resource::Asset(_) => files::read_regular(&path),
        }
    }

    /// Settings and assets replace the previous value. Log writes append bytes.
    /// The Foundation SQLite fixture persists one synthetic record per environment.
    pub fn write(
        &self,
        environment: Environment,
        resource: Resource<'_>,
        bytes: &[u8],
    ) -> Result<(), IsolationError> {
        let (path, _directory) = self.resolve(environment, resource)?;
        match resource {
            Resource::Settings => {
                let value = serde_json::from_slice(bytes)?;
                drop(self.settings(&path)?);
                let document = Settings {
                    binding: Binding::new(self.environment),
                    value,
                };
                files::publish_bytes(&path, &serde_json::to_vec(&document)?, true)
            }
            Resource::Database => sqlite::write(&path, self.environment, bytes),
            Resource::Log => files::append(&path, bytes),
            Resource::Asset(_) => {
                drop(files::open_regular(&path, false)?);
                files::publish_bytes(&path, bytes, true)
            }
        }
    }

    fn resolve(
        &self,
        environment: Environment,
        resource: Resource<'_>,
    ) -> Result<(PathBuf, File), IsolationError> {
        self.environment.require(environment)?;
        let (directory, name) = match resource {
            Resource::Settings => ("config", "settings.json".into()),
            Resource::Database => ("data", "environment-fixture.sqlite3".into()),
            Resource::Log => ("logs", "application.log".into()),
            Resource::Asset(key) => {
                if key.is_empty()
                    || key.len() > 64
                    || !key.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                    })
                {
                    return Err(IsolationError::InvalidAssetKey);
                }
                ("assets", format!("asset-{key}.bin"))
            }
        };
        self.check_root_binding()?;
        let dir = self.root.join(directory);
        let guard = files::pin_directory(&dir)?;
        Ok((dir.join(name), guard))
    }

    fn check_root_binding(&self) -> Result<(), IsolationError> {
        let path = self.root.join(IDENTITY_FILE);
        let binding = files::read_regular(&path)?
            .and_then(|bytes| serde_json::from_slice::<Binding>(&bytes).ok());
        if binding.as_ref() != Some(&Binding::new(self.environment)) {
            return Err(IsolationError::BindingMismatch(path));
        }
        Ok(())
    }

    fn settings(&self, path: &Path) -> Result<Option<Settings>, IsolationError> {
        let Some(bytes) = files::read_regular(path)? else {
            return Ok(None);
        };
        let settings: Settings = serde_json::from_slice(&bytes)
            .map_err(|_| IsolationError::BindingMismatch(path.to_path_buf()))?;
        if settings.binding != Binding::new(self.environment) {
            return Err(IsolationError::BindingMismatch(path.to_path_buf()));
        }
        Ok(Some(settings))
    }
}

// These constants and checked primitives are shared with the native probe.
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

fn is_reparse(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}
