//! Native Development profile only. A project manifest cannot enroll a project
//! or supply its actor. The caller owns the isolated profile and session guard.
use crate::{folder, ids};
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const FORMAT: &str = "vss.development.binding.v1";
const SUFFIX: &str = ".dev-project.json";
const MAX_BYTES: u64 = 512 * 1024;
const RECENT: usize = 20;
const INVALID: &str = "本机开发环境中没有有效的项目登记记录。";
const CHANGED: &str = "项目路径、文件夹或数据库已变更，已停止打开项目。";
const WRITE_FAILED: &str = "无法新建本机项目登记记录，未覆盖已有登记。";

// NTFS volume serial number and the high/low halves of its file index.
type Identity = (u32, u32, u32);

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    format: String,
    pub id: String,
    pub path: PathBuf,
    pub title: String,
    pub actor: String,
    database: PathBuf,
    root_id: Identity,
    database_id: Identity,
    #[serde(skip)]
    registration_generation: Option<(Identity, SystemTime)>,
}

#[cfg(windows)]
pub(crate) struct PinnedRegistration {
    _profile: folder::FolderGuard,
    _file: File,
}

fn record(profile: &Path, id: &str) -> Result<PathBuf, String> {
    if !ids::valid_id(id) {
        return Err(INVALID.into());
    }
    Ok(profile.join(format!("{id}{SUFFIX}")))
}

fn same_name(left: &Path, right: &Path) -> bool {
    // Only a spelling filter. A Unicode case conversion alone is not evidence
    // of identity, especially on NTFS directories with case sensitivity enabled.
    left == right
        || left.to_str().zip(right.to_str()).is_some_and(|(a, b)| {
            a.replace('/', "\\").to_uppercase() == b.replace('/', "\\").to_uppercase()
        })
}

impl Binding {
    /// Only after successfully creating and checking a new Development database.
    pub fn register(
        profile: &Path,
        path: &Path,
        database: &Path,
        id: &str,
        title: &str,
    ) -> Result<Self, String> {
        let file_path = record(profile, id)?;
        let _profile = folder::FolderGuard::open(profile)?;
        let (root_id, database_id) = inspect(path, database)?;
        let mut binding = Self {
            format: FORMAT.into(),
            id: id.into(),
            path: path.into(),
            title: ids::title(title)?,
            actor: ids::new_id()?,
            database: database.into(),
            root_id,
            database_id,
            registration_generation: None,
        };
        let bytes = serde_json::to_vec(&binding).map_err(|_| WRITE_FAILED)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(WRITE_FAILED.into());
        }
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0);
        }
        let mut file = options.open(&file_path).map_err(|_| WRITE_FAILED)?;
        file.write_all(&bytes)
            .and_then(|()| file.sync_all())
            .map_err(|_| WRITE_FAILED)?;
        drop(file);
        let stored = Self::read_record(&file_path, id)?;
        binding.registration_generation = stored.registration_generation;
        if stored != binding {
            return Err(CHANGED.into());
        }
        Ok(stored)
    }

    /// Load only the trusted native record. Verify before using the project.
    pub fn read(profile: &Path, id: &str) -> Result<Self, String> {
        let file_path = record(profile, id)?;
        let _profile = folder::FolderGuard::open(profile)?;
        Self::read_record(&file_path, id)
    }

    fn read_record(file_path: &Path, id: &str) -> Result<Self, String> {
        Self::open_record(file_path, id).map(|(binding, _file)| binding)
    }

    fn open_record(file_path: &Path, id: &str) -> Result<(Self, File), String> {
        folder::verify_regular(file_path).map_err(|_| INVALID)?;
        let (mut file, identity) = open_checked(file_path, false, false).map_err(|_| INVALID)?;
        let mut bytes = Vec::new();
        (&mut file)
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| INVALID)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(INVALID.into());
        }
        let mut binding: Self = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
        if binding.format != FORMAT
            || binding.id != id
            || !ids::valid_id(&binding.actor)
            || !binding.path.is_absolute()
            || !binding.database.is_absolute()
            || ids::title(&binding.title)? != binding.title
        {
            return Err(INVALID.into());
        }
        let written = file
            .metadata()
            .and_then(|metadata| metadata.modified())
            .map_err(|_| INVALID)?;
        binding.registration_generation = Some((identity, written));
        Ok((binding, file))
    }

    /// With only FILE_SHARE_READ, a competing process cannot change or rename
    /// the authorized registration during the CLI operation.
    #[cfg(windows)]
    pub(crate) fn pin_current(&self, profile: &Path) -> Result<PinnedRegistration, String> {
        let directory = folder::FolderGuard::open(profile)?;
        let (current, file) = Self::open_record(&record(directory.path(), &self.id)?, &self.id)?;
        if &current != self || self.registration_generation.is_none() {
            return Err(CHANGED.into());
        }
        directory.verify()?;
        Ok(PinnedRegistration {
            _profile: directory,
            _file: file,
        })
    }

    /// A read-only inspection context can expire when the registration file
    /// is replaced, even if the serialized registration bytes are identical.
    #[cfg(windows)]
    pub(crate) fn preservation_generation(&self) -> Result<String, String> {
        use sha2::{Digest, Sha256};
        let generation = self.registration_generation.ok_or(INVALID)?;
        let bytes = serde_json::to_vec(&generation).map_err(|_| INVALID)?;
        Ok(format!("{:x}", Sha256::digest(bytes)))
    }

    pub fn verify(&self, path: &Path, database: &Path) -> Result<(), String> {
        let expected = (self.root_id, self.database_id);
        if !same_name(&self.path, path)
            || !same_name(&self.database, database)
            || inspect(path, database)? != expected
        {
            return Err(CHANGED.into());
        }
        // Let Windows resolve alternate casing (including non-ASCII names).
        // A rename preserves file indices, so the registered names must still
        // resolve to those same objects as well.
        if (self.path != path || self.database != database)
            && inspect(&self.path, &self.database)? != expected
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }

    /// Do not access potentially missing project drives while showing recents.
    pub fn list(profile: &Path) -> Result<Vec<Self>, String> {
        let _profile = folder::FolderGuard::open(profile)?;
        let mut recent = BTreeSet::new();
        for entry in fs::read_dir(profile).map_err(|_| INVALID)? {
            let entry = entry.map_err(|_| INVALID)?;
            let name = entry.file_name();
            let Some(id) = name.to_str().and_then(|name| name.strip_suffix(SUFFIX)) else {
                continue;
            };
            if !ids::valid_id(id) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_file()
                && let Ok(created) = meta.created()
            {
                recent.insert((created, id.to_owned()));
                if recent.len() > RECENT {
                    recent.pop_first();
                }
            }
        }
        // One incomplete or corrupt registration must not hide other projects.
        Ok(recent
            .into_iter()
            .rev()
            .filter_map(|(_, id)| Self::read_record(&record(profile, &id).ok()?, &id).ok())
            .collect())
    }
}

fn inspect(path: &Path, database: &Path) -> Result<(Identity, Identity), String> {
    let _root = folder::FolderGuard::open(path)?;
    let _parent = folder::FolderGuard::open(database.parent().ok_or(CHANGED)?)?;
    folder::verify_regular(database)?;
    let (_dir, root_id) = open_checked(path, true, true)?;
    let (_db, database_id) = open_checked(database, false, true)?;
    let root = path.canonicalize().map_err(|_| CHANGED)?;
    let db = database.canonicalize().map_err(|_| CHANGED)?;
    if !db.starts_with(root) || root_id.0 != database_id.0 {
        return Err(CHANGED.into());
    }
    Ok((root_id, database_id))
}

#[cfg(windows)]
fn open_checked(
    path: &Path,
    directory: bool,
    share_write: bool,
) -> Result<(File, Identity), String> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_DIRECTORY,
        FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_DISK,
        GetFileInformationByHandle, GetFileType,
    };
    let share = FILE_SHARE_READ | if share_write { FILE_SHARE_WRITE } else { 0 };
    let file = OpenOptions::new()
        .read(true)
        .share_mode(share)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| CHANGED)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let handle = file.as_raw_handle();
    // SAFETY: the file owns the handle, and info is writable during the call.
    if unsafe {
        GetFileType(handle) != FILE_TYPE_DISK || GetFileInformationByHandle(handle, &mut info) == 0
    } || info.dwFileAttributes
        & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DEVICE | FILE_ATTRIBUTE_OFFLINE)
        != 0
        || (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) != directory
        || (!directory && info.nNumberOfLinks != 1)
    {
        return Err(CHANGED.into());
    }
    Ok((
        file,
        (
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
        ),
    ))
}

#[cfg(not(windows))]
fn open_checked(_: &Path, _: bool, _: bool) -> Result<(File, Identity), String> {
    Err(CHANGED.into())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn profile_is_exclusive_and_never_adopts_a_project_manifest() {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("profile");
        let root = temp.path().join("创作 École");
        let db = root.join("项目.sqlite3");
        fs::create_dir(&profile).unwrap();
        fs::create_dir(&root).unwrap();
        fs::write(&db, "synthetic manuscript").unwrap();
        let id = ids::new_id().unwrap();
        let binding = Binding::register(&profile, &root, &db, &id, "剧本").unwrap();
        let file = record(&profile, &id).unwrap();
        let original = fs::read_to_string(&file).unwrap();
        assert!(!original.contains("synthetic manuscript"));
        assert!(Binding::register(&profile, &root, &db, &id, "重名").is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), original);
        assert!(Binding::read(&profile, "../invalid").is_err());
        let loaded = Binding::read(&profile, &id).unwrap();
        assert_eq!(loaded.actor, binding.actor);
        let alternate = temp.path().join("创作 école");
        loaded
            .verify(&alternate, &alternate.join("项目.sqlite3"))
            .unwrap();
        assert_eq!(Binding::list(&profile).unwrap().len(), 1);
        let manifest = root.join("manifest.json");
        fs::hard_link(&file, &manifest).unwrap();
        assert!(Binding::read(&profile, &id).is_err());
        fs::remove_file(file).unwrap();
        assert!(Binding::read(&profile, &id).is_err());
        assert!(Binding::list(&profile).unwrap().is_empty());
        assert_eq!(fs::read_to_string(manifest).unwrap(), original);
    }

    #[test]
    fn moved_or_replaced_directory_and_database_require_a_new_decision() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let profile = temp.path().join("profile");
        let db = root.join("db");
        fs::create_dir(&profile).unwrap();
        fs::create_dir(&root).unwrap();
        fs::write(&db, b"fixture").unwrap();
        let id = ids::new_id().unwrap();
        let binding = Binding::register(&profile, &root, &db, &id, "项目").unwrap();
        let other = root.join("other");
        fs::hard_link(&db, &other).unwrap();
        assert!(binding.verify(&root, &db).is_err());
        fs::remove_file(&other).unwrap();
        fs::rename(&db, &other).unwrap();
        assert!(binding.verify(&root, &other).is_err());
        fs::copy(&other, &db).unwrap();
        assert!(binding.verify(&root, &db).is_err());
        fs::remove_file(&db).unwrap();
        fs::rename(&other, &db).unwrap();
        binding.verify(&root, &db).unwrap();
        let moved = temp.path().join("moved");
        fs::rename(&root, &moved).unwrap();
        assert!(binding.verify(&moved, &moved.join("db")).is_err());
        fs::create_dir(&root).unwrap();
        fs::rename(moved.join("db"), &db).unwrap();
        assert!(binding.verify(&root, &db).is_err());
    }

    #[test]
    fn cli_pins_registration_contents_and_rejects_replacement_with_identical_bytes() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let profile = temp.path().join("profile");
        let database = root.join("database");
        fs::create_dir(&profile).unwrap();
        fs::create_dir(&root).unwrap();
        fs::write(&database, b"fixture").unwrap();
        let id = ids::new_id().unwrap();
        let enrollment = Binding::register(&profile, &root, &database, &id, "合成项目").unwrap();
        let path = record(&profile, &id).unwrap();
        let original = fs::read(&path).unwrap();
        assert!(!String::from_utf8_lossy(&original).contains("registration_generation"));
        let pinned = enrollment.pin_current(&profile).unwrap();
        assert!(fs::write(&path, &original).is_err());
        let retired = profile.join("old-binding");
        assert!(fs::rename(&path, &retired).is_err());
        drop(pinned);
        fs::rename(&path, &retired).unwrap();
        fs::write(&path, &original).unwrap();
        assert!(enrollment.pin_current(&profile).is_err());
        let current = Binding::read(&profile, &id).unwrap();
        assert_eq!(current.actor, enrollment.actor);
        assert!(current.pin_current(&profile).is_ok());
    }
}
