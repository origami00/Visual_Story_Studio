use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";

use crate::{ErrorCode, MigrationContext, MigrationError, Result, WithCode};

pub(crate) struct LockedProject {
    pub root: PathBuf,
    pub database: PathBuf,
    _lock: File,
}

impl LockedProject {
    pub fn open(ctx: &MigrationContext, create_lock: bool) -> Result<Self> {
        ctx.validate()?;
        let root = canonical_plain(&ctx.project_root, true)?;
        let database = canonical_plain(&ctx.database_path, false)?;
        if !database.starts_with(&root) {
            return Err(MigrationError::new(
                ErrorCode::DatabasePathInvalid,
                "database escapes project root",
            ));
        }
        let lock = lock_root(&root, create_lock)?;
        for suffix in ["-wal", "-shm", "-journal"] {
            let mut sidecar = database.as_os_str().to_os_string();
            sidecar.push(suffix);
            optional_plain_file(Path::new(&sidecar))?;
        }
        Ok(Self {
            root,
            database,
            _lock: lock,
        })
    }
}

pub(crate) fn lock_root(root: &Path, create: bool) -> Result<File> {
    let lock_path = root.join(".vss-migration.lock");
    optional_plain_file(&lock_path)?;
    let lock = OpenOptions::new()
        .create(create)
        .truncate(false)
        .read(true)
        .write(true)
        .open(lock_path)
        .code(ErrorCode::DatabasePathInvalid)?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(TryLockError::WouldBlock) => Err(MigrationError::new(
            ErrorCode::ProjectBusy,
            "another process holds the project lock",
        )),
        Err(TryLockError::Error(error)) => {
            Err(MigrationError::new(ErrorCode::DatabasePathInvalid, error))
        }
    }
}

pub(crate) fn canonical_plain(path: &Path, directory: bool) -> Result<PathBuf> {
    if !path.is_absolute()
        || path.components().any(|part| match part {
            Component::ParentDir | Component::CurDir => true,
            Component::Normal(name) => name.to_string_lossy().contains(':'),
            _ => false,
        })
    {
        return Err(MigrationError::new(
            ErrorCode::DatabasePathInvalid,
            format!("invalid absolute path {}", path.display()),
        ));
    }
    for ancestor in path.ancestors().filter(|ancestor| ancestor.has_root()) {
        let metadata = fs::symlink_metadata(ancestor).map_err(|error| {
            let code =
                if !directory && ancestor == path && error.kind() == std::io::ErrorKind::NotFound {
                    ErrorCode::DatabaseNotFound
                } else {
                    ErrorCode::DatabasePathInvalid
                };
            MigrationError::new(code, format!("{}: {error}", ancestor.display()))
        })?;
        let require_directory = ancestor != path || directory;
        if is_alias(&metadata)
            || (require_directory && !metadata.is_dir())
            || (!require_directory && !metadata.is_file())
        {
            return Err(MigrationError::new(
                ErrorCode::DatabasePathInvalid,
                format!(
                    "unexpected file type or reparse point {}",
                    ancestor.display()
                ),
            ));
        }
    }
    if !directory {
        single_link(path)?;
    }
    fs::canonicalize(path).code(ErrorCode::DatabasePathInvalid)
}

fn optional_plain_file(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() && !is_alias(&metadata) => single_link(path),
        Ok(_) => Err(MigrationError::new(
            ErrorCode::DatabasePathInvalid,
            format!("unexpected file type or reparse point {}", path.display()),
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(MigrationError::new(ErrorCode::DatabasePathInvalid, error)),
    }
}

#[cfg(windows)]
fn is_alias(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
}

#[cfg(unix)]
fn is_alias(metadata: &fs::Metadata) -> bool {
    metadata.is_symlink()
}

#[cfg(windows)]
fn single_link(path: &Path) -> Result<()> {
    use std::mem::MaybeUninit;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };

    let file = File::open(path).code(ErrorCode::DatabasePathInvalid)?;
    let mut metadata = MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // SAFETY: file retains ownership of the valid handle; on success the
    // Windows call initializes the entire writable metadata structure.
    let links = unsafe {
        if GetFileInformationByHandle(file.as_raw_handle(), metadata.as_mut_ptr()) == 0 {
            return Err(MigrationError::new(
                ErrorCode::DatabasePathInvalid,
                std::io::Error::last_os_error(),
            ));
        }
        metadata.assume_init().nNumberOfLinks
    };
    check_link_count(path, u64::from(links))
}

#[cfg(unix)]
fn single_link(path: &Path) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    check_link_count(
        path,
        fs::metadata(path)
            .code(ErrorCode::DatabasePathInvalid)?
            .nlink(),
    )
}

fn check_link_count(path: &Path, links: u64) -> Result<()> {
    if links != 1 {
        return Err(MigrationError::new(
            ErrorCode::DatabasePathInvalid,
            format!("multiple hard links to {}", path.display()),
        ));
    }
    Ok(())
}

pub(crate) fn check_recovery_header(path: &Path, expected_application_id: i32) -> Result<()> {
    let mut header = [0; 100];
    File::open(path)
        .and_then(|mut file| file.read_exact(&mut header))
        .code(ErrorCode::DatabaseIdentityMismatch)?;
    let application_id = i32::from_be_bytes([header[68], header[69], header[70], header[71]]);
    if &header[..16] != SQLITE_MAGIC
        || expected_application_id == 0
        || application_id != expected_application_id
    {
        return Err(MigrationError::new(
            ErrorCode::DatabaseIdentityMismatch,
            "the on-disk SQLite header does not match the trusted application ID for recovery",
        ));
    }
    Ok(())
}

// The Windows VFS can open a writable SHM mapping from a read-only
// database connection. A legacy-engine Production read cannot permit it.
pub(crate) fn check_legacy_read_journal(path: &Path) -> Result<()> {
    let mut header = [0; 20];
    let mut file = File::open(path).code(ErrorCode::DatabasePathInvalid)?;
    if let Err(error) = file.read_exact(&mut header) {
        if error.kind() == std::io::ErrorKind::UnexpectedEof {
            return Ok(()); // SQLite and lineage validation reject invalid files.
        }
        return Err(MigrationError::new(ErrorCode::DatabasePathInvalid, error));
    }
    if &header[..16] == SQLITE_MAGIC && (header[18] == 2 || header[19] == 2) {
        return Err(MigrationError::new(
            ErrorCode::SqliteVersionUnsupported,
            "Production WAL inspection requires SQLite 3.53.0 or authorized offline diagnosis",
        ));
    }
    Ok(())
}
