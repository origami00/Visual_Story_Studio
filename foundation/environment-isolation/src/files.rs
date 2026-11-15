use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicU64, Ordering};

use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_SHARE_READ, FILE_SHARE_WRITE, GetFileInformationByHandle, MOVEFILE_REPLACE_EXISTING,
    MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

use crate::{IsolationError, is_reparse};

static NEXT_STAGE: AtomicU64 = AtomicU64::new(0);

fn unsafe_path(path: &Path) -> IsolationError {
    IsolationError::UnsafePath(path.to_path_buf())
}

pub(crate) fn pin_local_directory_chain(path: &Path) -> Result<Vec<File>, IsolationError> {
    let local_prefix = matches!(
        path.components().next(),
        Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    );
    if !local_prefix
        || !path.is_absolute()
        || path.components().any(|part| part == Component::ParentDir)
    {
        return Err(unsafe_path(path));
    }
    let ancestors: Vec<_> = path
        .ancestors()
        .filter(|parent| parent.is_absolute())
        .collect();
    ancestors.into_iter().rev().map(pin_directory).collect()
}

pub(crate) fn pin_directory(path: &Path) -> Result<File, IsolationError> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || is_reparse(&metadata) {
        return Err(unsafe_path(path));
    }
    let directory = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = directory.metadata()?;
    if !metadata.is_dir() || is_reparse(&metadata) {
        return Err(unsafe_path(path));
    }
    Ok(directory)
}

pub(crate) fn create_dir_if_absent(path: &Path) -> io::Result<bool> {
    match fs::create_dir(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

pub(crate) fn open_regular(path: &Path, append: bool) -> Result<Option<File>, IsolationError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_file() || is_reparse(&metadata) {
        return Err(unsafe_path(path));
    }
    let file = OpenOptions::new()
        .read(true)
        .append(append)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || is_reparse(&metadata) || link_count(&file)? != 1 {
        return Err(unsafe_path(path));
    }
    Ok(Some(file))
}

fn link_count(file: &File) -> io::Result<u32> {
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the live File owns the handle, and information is writable for this call.
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut information) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(information.nNumberOfLinks)
}

pub(crate) fn read_regular(path: &Path) -> Result<Option<Vec<u8>>, IsolationError> {
    let Some(mut file) = open_regular(path, false)? else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

pub(crate) fn publish_bytes(
    destination: &Path,
    bytes: &[u8],
    replace: bool,
) -> Result<(), IsolationError> {
    let (stage, mut file) = Stage::new(destination)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    stage.publish(destination, replace)?;
    Ok(())
}

pub(crate) fn append(path: &Path, bytes: &[u8]) -> Result<(), IsolationError> {
    let mut file = match open_regular(path, true)? {
        Some(file) => file,
        None => match OpenOptions::new()
            .append(true)
            .create_new(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(path)
        {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                open_regular(path, true)?.ok_or(error)?
            }
            Err(error) => return Err(error.into()),
        },
    };
    file.write_all(bytes)?;
    file.sync_data()?;
    Ok(())
}

pub(crate) struct Stage(PathBuf);

impl Stage {
    pub(crate) fn new(destination: &Path) -> io::Result<(Self, File)> {
        let parent = destination.parent().ok_or(io::ErrorKind::InvalidInput)?;
        loop {
            let nonce = NEXT_STAGE.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(".vss-stage-{}-{nonce}", std::process::id()));
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => return Ok((Self(path), file)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    pub(crate) fn publish(mut self, destination: &Path, replace: bool) -> io::Result<()> {
        let source_wide = wide(self.0.as_os_str());
        let destination_wide = wide(destination.as_os_str());
        let flags = if replace {
            MOVEFILE_WRITE_THROUGH | MOVEFILE_REPLACE_EXISTING
        } else {
            MOVEFILE_WRITE_THROUGH
        };
        // SAFETY: both names are NUL-terminated paths valid for the call. The source
        // was created exclusively in the selected directory and all writers are closed.
        if unsafe { MoveFileExW(source_wide.as_ptr(), destination_wide.as_ptr(), flags) } == 0 {
            return Err(io::Error::last_os_error());
        }
        self.0.clear();
        Ok(())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.0);
        }
    }
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain([0]).collect()
}
