use super::contract::{Capability, INVALID, Manifest, hash, valid_extension_id};
use super::execute::RunRequest;
use super::regular_handle;
#[cfg(windows)]
use crate::folder::{FolderGuard, verify_regular};
use crate::ids;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

const FORMAT: &str = "vss.development.extensions.v1";
const MAX_FILE: u64 = 4 * 1024 * 1024;
const MAX_RECEIPTS: usize = 256;
const MAX_EXTENSIONS: usize = 32;
const MAX_REVISION: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Installed {
    manifest: Manifest,
    manifest_sha256: String,
    enabled: bool,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Operation {
    command_id: String,
    fingerprint: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Registry {
    format: String,
    revision: i64,
    extensions: BTreeMap<String, Installed>,
    operations: Vec<Operation>,
}

impl Default for Registry {
    fn default() -> Self {
        Self {
            format: FORMAT.into(),
            revision: 0,
            extensions: BTreeMap::new(),
            operations: Vec::new(),
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    manifest: Manifest,
    manifest_sha256: String,
    enabled: bool,
    compatible: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Summary {
    revision: i64,
    entries: Vec<Entry>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Edit {
    SetEnabled {
        extension_id: String,
        manifest_sha256: String,
        enabled: bool,
        approved_capabilities: Vec<Capability>,
    },
    Remove {
        extension_id: String,
        manifest_sha256: String,
    },
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ChangeRequest {
    expected_revision: i64,
    command_id: String,
    edit: Edit,
}

pub(crate) struct Settings {
    root: PathBuf,
    #[cfg(windows)]
    pinned: FolderGuard,
}

fn io_error(_: std::io::Error) -> String {
    "EXTENSION_STORAGE_UNAVAILABLE".into()
}

fn valid_hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl Registry {
    fn verify(&self) -> Result<(), String> {
        let invalid = || "EXTENSION_STORAGE_INVALID".to_string();
        if self.format != FORMAT
            || !(0..=MAX_REVISION).contains(&self.revision)
            || self.extensions.len() > MAX_EXTENSIONS
            || self.operations.len() > MAX_RECEIPTS
        {
            return Err(invalid());
        }
        for (id, row) in &self.extensions {
            row.manifest.validate().map_err(|_| invalid())?;
            if *id != row.manifest.extension_id || row.manifest.digest()? != row.manifest_sha256 {
                return Err(invalid());
            }
        }
        let mut commands = BTreeSet::new();
        if self.operations.iter().any(|row| {
            !ids::valid_id(&row.command_id)
                || !valid_hash(&row.fingerprint)
                || !commands.insert(&row.command_id)
        }) {
            return Err(invalid());
        }
        Ok(())
    }

    fn summary(self) -> Summary {
        Summary {
            revision: self.revision,
            entries: self
                .extensions
                .into_values()
                .map(|entry| Entry {
                    compatible: entry.manifest.compatible(),
                    enabled: entry.enabled && entry.manifest.compatible(),
                    manifest: entry.manifest,
                    manifest_sha256: entry.manifest_sha256,
                })
                .collect(),
        }
    }

    fn target(&mut self, id: &str, digest: &str) -> Result<&mut Installed, String> {
        if !valid_extension_id(id) || !valid_hash(digest) {
            return Err(INVALID.into());
        }
        let row = self.extensions.get_mut(id).ok_or("EXTENSION_NOT_FOUND")?;
        if row.manifest_sha256 != digest {
            return Err("EXTENSION_CONFLICT".into());
        }
        Ok(row)
    }
}

impl Settings {
    #[cfg(windows)]
    pub(crate) fn open(profile: &FolderGuard) -> Result<Self, String> {
        profile.verify()?;
        let parent = profile.path().parent().ok_or("EXTENSION_STORAGE_INVALID")?;
        let enclosing = FolderGuard::open(parent)?;
        let root = enclosing.path().join("extensions-v1");
        create_directory(&root)?;
        let pinned = FolderGuard::open(&root)?;
        profile.verify()?;
        enclosing.verify()?;
        Ok(Self { root, pinned })
    }

    #[cfg(test)]
    pub(crate) fn fixture(path: &Path) -> Result<Self, String> {
        create_directory(path)?;
        #[cfg(windows)]
        {
            Ok(Self {
                root: path.into(),
                pinned: FolderGuard::open(path)?,
            })
        }
        #[cfg(not(windows))]
        {
            Ok(Self { root: path.into() })
        }
    }

    fn verify_root(&self) -> Result<(), String> {
        #[cfg(windows)]
        self.pinned.verify()?;
        let meta = fs::symlink_metadata(&self.root).map_err(io_error)?;
        if !meta.is_dir() || meta.file_type().is_symlink() {
            return Err("EXTENSION_STORAGE_INVALID".into());
        }
        Ok(())
    }

    fn locked<T>(&self, action: impl FnOnce(Registry) -> Result<T, String>) -> Result<T, String> {
        self.verify_root()?;
        let path = self.root.join("registry.lock");
        let mut create = OpenOptions::new();
        create.read(true).write(true).create_new(true);
        secure_options(&mut create);
        let file = match create.open(&path) {
            Ok(file) => file,
            Err(err) if err.kind() == ErrorKind::AlreadyExists => checked_file(&path, true)?,
            Err(err) => return Err(io_error(err)),
        };
        file.try_lock().map_err(|_| "EXTENSION_BUSY")?;
        self.verify_root()?;
        let result = action(self.read()?)?;
        drop(file);
        Ok(result)
    }

    fn read(&self) -> Result<Registry, String> {
        let path = self.root.join("registry.json");
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Registry::default()),
            Err(error) => return Err(io_error(error)),
            Ok(_) => {}
        }
        let file = checked_file(&path, false)?;
        let mut bytes = Vec::new();
        file.take(MAX_FILE + 1)
            .read_to_end(&mut bytes)
            .map_err(io_error)?;
        if bytes.len() as u64 > MAX_FILE
            || bytes.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{')
        {
            return Err("EXTENSION_STORAGE_INVALID".into());
        }
        let state: Registry =
            serde_json::from_slice(&bytes).map_err(|_| "EXTENSION_STORAGE_INVALID")?;
        state.verify()?;
        Ok(state)
    }

    fn persist(&self, state: &Registry) -> Result<(), String> {
        let bytes = serde_json::to_vec(state).map_err(|_| "EXTENSION_STORAGE_INVALID")?;
        if bytes.len() as u64 > MAX_FILE {
            return Err("EXTENSION_STORAGE_LIMIT".into());
        }
        let temporary = self
            .root
            .join(format!(".registry-{}.pending", ids::new_id()?));
        let final_path = self.root.join("registry.json");
        let mut create = OpenOptions::new();
        create.write(true).create_new(true);
        secure_options(&mut create);
        let mut file = create.open(&temporary).map_err(io_error)?;
        let wrote = file
            .write_all(&bytes)
            .and_then(|()| file.sync_all())
            .map_err(io_error);
        drop(file);
        let result = wrote.and_then(|()| self.verify_root()).and_then(|()| {
            match fs::symlink_metadata(&final_path) {
                Ok(_) => {
                    checked_file(&final_path, false)?;
                }
                Err(err) if err.kind() == ErrorKind::NotFound => {}
                Err(err) => return Err(io_error(err)),
            }
            atomic_replace(&temporary, &final_path).map_err(io_error)?;
            #[cfg(not(windows))]
            File::open(&self.root)
                .and_then(|dir| dir.sync_all())
                .map_err(io_error)?;
            Ok(())
        });
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }

    fn alter(
        &self,
        expected: i64,
        command: &str,
        fingerprint: String,
        action: impl FnOnce(&mut Registry) -> Result<(), String>,
    ) -> Result<Summary, String> {
        if !ids::valid_id(command) || !(0..MAX_REVISION).contains(&expected) {
            return Err(INVALID.into());
        }
        self.locked(|mut state| {
            if let Some(previous) = state
                .operations
                .iter()
                .find(|row| row.command_id == command)
            {
                if previous.fingerprint != fingerprint {
                    return Err("EXTENSION_COMMAND_REUSED".into());
                }
                return Ok(state.summary());
            }
            if state.revision != expected {
                return Err("EXTENSION_CONFLICT".into());
            }
            action(&mut state)?;
            state.revision += 1;
            if state.operations.len() == MAX_RECEIPTS {
                state.operations.remove(0);
            }
            state.operations.push(Operation {
                command_id: command.into(),
                fingerprint,
            });
            self.persist(&state)?;
            Ok(state.summary())
        })
    }

    pub(crate) fn list(&self) -> Result<Summary, String> {
        self.locked(|state| Ok(state.summary()))
    }

    pub(crate) fn install(
        &self,
        expected: i64,
        command: &str,
        manifest: Manifest,
    ) -> Result<Summary, String> {
        manifest.validate()?;
        if !manifest.compatible() {
            return Err("EXTENSION_INCOMPATIBLE".into());
        }
        let digest = manifest.digest()?;
        let fingerprint = hash(&("install", expected, &digest))?;
        self.alter(expected, command, fingerprint, |state| {
            if let Some(prior) = state.extensions.get(&manifest.extension_id) {
                let current = Version::parse(&prior.manifest.version).map_err(|_| INVALID)?;
                let candidate = Version::parse(&manifest.version).map_err(|_| INVALID)?;
                if candidate <= current {
                    return Err("EXTENSION_VERSION_EXISTS".into());
                }
            } else if state.extensions.len() >= MAX_EXTENSIONS {
                return Err("EXTENSION_STORAGE_LIMIT".into());
            }
            state.extensions.insert(
                manifest.extension_id.clone(),
                Installed {
                    manifest,
                    manifest_sha256: digest,
                    enabled: false,
                },
            );
            Ok(())
        })
    }

    pub(crate) fn change(&self, request: ChangeRequest) -> Result<Summary, String> {
        let fingerprint = hash(&("change", &request))?;
        self.alter(
            request.expected_revision,
            &request.command_id,
            fingerprint,
            |state| {
                match request.edit {
                    Edit::SetEnabled {
                        extension_id,
                        manifest_sha256,
                        enabled,
                        approved_capabilities,
                    } => {
                        let row = state.target(&extension_id, &manifest_sha256)?;
                        let permitted = if enabled {
                            row.manifest.compatible()
                                && approved_capabilities == row.manifest.capabilities
                        } else {
                            approved_capabilities.is_empty()
                        };
                        if !permitted {
                            return Err("EXTENSION_PERMISSION_DENIED".into());
                        }
                        row.enabled = enabled;
                    }
                    Edit::Remove {
                        extension_id,
                        manifest_sha256,
                    } => {
                        state.target(&extension_id, &manifest_sha256)?;
                        state.extensions.remove(&extension_id);
                    }
                }
                Ok(())
            },
        )
    }

    pub(crate) fn run<T>(
        &self,
        request: &RunRequest,
        action: impl FnOnce(&Manifest) -> Result<T, String>,
    ) -> Result<T, String> {
        self.locked(|mut state| {
            if state.revision != request.registry_revision {
                return Err("EXTENSION_CONFLICT".into());
            }
            let row = state.target(&request.extension_id, &request.manifest_sha256)?;
            if !row.enabled || !row.manifest.compatible() {
                return Err("EXTENSION_PERMISSION_DENIED".into());
            }
            action(&row.manifest)
        })
    }
}

fn create_directory(path: &Path) -> Result<(), String> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(io_error(error)),
    }
}

fn secure_options(options: &mut OpenOptions) {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        options
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
    }
    #[cfg(not(windows))]
    let _ = options;
}

fn checked_file(path: &Path, writable: bool) -> Result<File, String> {
    #[cfg(windows)]
    verify_regular(path)?;
    let meta = fs::symlink_metadata(path).map_err(io_error)?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err("EXTENSION_STORAGE_INVALID".into());
    }
    let mut options = OpenOptions::new();
    options.read(true).write(writable);
    secure_options(&mut options);
    let file = options.open(path).map_err(io_error)?;
    if !regular_handle(&file.metadata().map_err(io_error)?) {
        return Err("EXTENSION_STORAGE_INVALID".into());
    }
    Ok(file)
}

#[cfg(windows)]
fn atomic_replace(source: &Path, target: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    let from = source
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let to = target
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    // SAFETY: both path buffers are NUL terminated; the paths share a pinned directory.
    if unsafe {
        MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
fn atomic_replace(source: &Path, target: &Path) -> std::io::Result<()> {
    fs::rename(source, target)
}
