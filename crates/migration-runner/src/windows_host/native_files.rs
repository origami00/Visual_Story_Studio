use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read, Seek, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf, Prefix};
use std::{mem, ptr};

use serde::{Deserialize, Serialize};
use windows_sys::Win32::{
    Foundation::{
        ERROR_CLOUD_FILE_NOT_UNDER_SYNC_ROOT, ERROR_HANDLE_EOF, ERROR_NOT_A_CLOUD_FILE,
        INVALID_HANDLE_VALUE, LocalFree,
    },
    Security::{
        ACCESS_ALLOWED_ACE, ACL,
        Authorization::{ConvertSidToStringSidW, GetSecurityInfo, SE_FILE_OBJECT},
        DACL_SECURITY_INFORMATION, GetAce, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
    },
    Storage::{
        CloudFilters::{
            CF_SYNC_ROOT_BASIC_INFO, CF_SYNC_ROOT_INFO_BASIC, CfGetSyncRootInfoByHandle,
        },
        FileSystem::*,
    },
};

use crate::{ErrorCode, MigrationError, Result, WithCode};

const PATH_ERROR: ErrorCode = ErrorCode::DatabasePathInvalid;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FileId {
    pub volume_serial: u64,
    pub file_id: [u8; 16],
}

pub(super) struct Pin {
    path: PathBuf,
    file: File,
    pub id: FileId,
}

enum PinnedName<'a> {
    Exact,
    ChildOf(&'a Pin),
}

impl Pin {
    pub fn dir(path: &Path, owner: &str) -> Result<Self> {
        Self::open(path, true, Some(owner), false)
    }

    pub fn file(path: &Path, owner: &str) -> Result<Self> {
        Self::open(path, false, Some(owner), false)
    }

    pub fn offline_file(path: &Path, owner: &str) -> Result<Self> {
        Self::open_with_name(
            path,
            false,
            Some(owner),
            false,
            PinnedName::Exact,
            FILE_SHARE_READ,
        )
    }

    pub fn offline_reader(&self) -> Result<File> {
        let mut file = self.file.try_clone().code(PATH_ERROR)?;
        file.rewind().code(PATH_ERROR)?;
        Ok(file)
    }

    pub fn lock(path: &Path, owner: &str) -> Result<Self> {
        let pin = Self::open(path, false, Some(owner), true)?;
        match pin.file.try_lock() {
            Ok(()) => Ok(pin),
            Err(TryLockError::WouldBlock) => {
                Err(MigrationError::new(ErrorCode::ProjectBusy, path.display()))
            }
            Err(TryLockError::Error(error)) => Err(MigrationError::new(PATH_ERROR, error)),
        }
    }

    fn open(path: &Path, directory: bool, owner: Option<&str>, lock: bool) -> Result<Self> {
        Self::open_with_name(
            path,
            directory,
            owner,
            lock,
            PinnedName::Exact,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
        )
    }

    fn open_with_name(
        path: &Path,
        directory: bool,
        owner: Option<&str>,
        lock: bool,
        name: PinnedName<'_>,
        share: FILE_SHARE_MODE,
    ) -> Result<Self> {
        let mut options = OpenOptions::new();
        // SQLite shares reading, so a read pin is compatible with its data handles.
        // Sharing deletion would permit replacement while SQLite opens by name.
        options
            .access_mode(if lock {
                FILE_GENERIC_READ | FILE_GENERIC_WRITE
            } else {
                FILE_GENERIC_READ
            })
            .share_mode(share)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
        let file = options.open(path).code(PATH_ERROR)?;
        let metadata = file.metadata().code(PATH_ERROR)?;
        let attributes = metadata.file_attributes();
        if attributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE) != 0
            || (directory && !metadata.is_dir())
            || (!directory && !metadata.is_file())
        {
            return Err(bad(path, "unexpected object type or attributes"));
        }
        let handle = file.as_raw_handle();
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        let mut id = FILE_ID_INFO::default();
        // SAFETY: the file owns the handle and both output buffers are writable.
        if unsafe {
            GetFileInformationByHandle(handle, &mut info) == 0
                || GetFileInformationByHandleEx(
                    handle,
                    FileIdInfo,
                    (&mut id as *mut FILE_ID_INFO).cast(),
                    mem::size_of::<FILE_ID_INFO>() as u32,
                ) == 0
        } {
            return Err(MigrationError::new(PATH_ERROR, io::Error::last_os_error()));
        }
        if !directory && info.nNumberOfLinks != 1 {
            return Err(bad(path, "managed files must have exactly one link"));
        }
        let final_path = final_name(&file)?;
        match name {
            PinnedName::Exact if final_path.as_os_str() != path.as_os_str() => {
                return Err(bad(path, "final name differs from the pinned name"));
            }
            PinnedName::ChildOf(parent) => {
                let final_parent = final_path.parent().map(Path::as_os_str);
                if final_parent != Some(parent.path.as_os_str())
                    || id.VolumeSerialNumber != parent.id.volume_serial
                {
                    return Err(bad(
                        path,
                        "resolved folder leaves its pinned parent or volume",
                    ));
                }
            }
            PinnedName::Exact => (),
        }
        if let Some(owner) = owner {
            controlled_acl(&file, owner)?;
            no_alternate_stream(&final_path)?;
            if directory {
                require_outside_sync_root(&file, &final_path)?;
            }
        }
        Ok(Self {
            path: final_path,
            file,
            id: FileId {
                volume_serial: id.VolumeSerialNumber,
                file_id: id.FileId.Identifier,
            },
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn revalidate(&self, directory: bool, owner: &str) -> Result<()> {
        let observed = Self::open(&self.path, directory, Some(owner), false)?;
        if self.id != observed.id {
            return Err(bad(&self.path, "pinned identity changed"));
        }
        Ok(())
    }
}

pub(super) fn pin_known_parent(path: &Path, owner: &str) -> Result<(PathBuf, Vec<Pin>)> {
    pin_known_parent_excluding(path, owner, None)
}

pub(super) fn pin_known_parent_excluding(
    path: &Path,
    owner: &str,
    blocked: Option<&Path>,
) -> Result<(PathBuf, Vec<Pin>)> {
    let mut parts = path.components();
    let drive = match (parts.next(), parts.next()) {
        (Some(Component::Prefix(prefix)), Some(Component::RootDir)) => match prefix.kind() {
            Prefix::Disk(drive) => char::from(drive.to_ascii_uppercase()),
            _ => return Err(bad(path, "expected a local Windows drive path")),
        },
        _ => return Err(bad(path, "expected a local Windows drive path")),
    };
    const DOT: u16 = b'.' as u16;
    let encoded: Vec<u16> = path.as_os_str().encode_wide().collect();
    if encoded.contains(&0)
        || encoded
            .split(|&unit| unit == u16::from(b'\\') || unit == u16::from(b'/'))
            .any(|part| part == [DOT] || part == [DOT, DOT])
    {
        return Err(bad(
            path,
            "trusted Windows folder path contains an invalid segment",
        ));
    }
    let root = PathBuf::from(format!("{drive}:\\"));
    let drive_name = wide(root.as_os_str());
    // SAFETY: drive_name is a live, NUL-terminated root path.
    if unsafe { GetDriveTypeW(drive_name.as_ptr()) } != 3 {
        return Err(bad(path, "expected a fixed local drive"));
    }
    let mut parts = parts.peekable();
    let root = PathBuf::from(format!(r"\\?\{drive}:\"));
    let root_owner = parts.peek().is_none().then_some(owner);
    let mut pins = vec![Pin::open(&root, true, root_owner, false)?];
    while let Some(part) = parts.next() {
        let Component::Normal(name) = part else {
            return Err(bad(path, "expected an ordinary Windows folder component"));
        };
        if name.encode_wide().any(|unit| unit == u16::from(b':')) {
            return Err(bad(
                path,
                "trusted Windows folder path contains a stream or drive",
            ));
        }
        let parent = pins
            .last()
            .expect("trusted Windows path starts with a pinned drive");
        let candidate = parent.path.join(name);
        if blocked.is_some_and(|blocked| candidate.starts_with(blocked)) {
            return Err(bad(path, "target path enters the protected old package"));
        }
        let component_owner = parts.peek().is_none().then_some(owner);
        // Known Folder may use a short DOS name. Resolve each component without
        // following a reparse point and continue from the pinned canonical name.
        let next = Pin::open_with_name(
            &candidate,
            true,
            component_owner,
            false,
            PinnedName::ChildOf(parent),
            FILE_SHARE_READ | FILE_SHARE_WRITE,
        )?;
        if blocked.is_some_and(|blocked| next.path.starts_with(blocked)) {
            return Err(bad(path, "target alias enters the protected old package"));
        }
        pins.push(next);
    }
    let last = pins.last().expect("absolute path has a root");
    let mut filesystem = [0_u16; 32];
    // SAFETY: the directory handle is live and the output array is writable.
    if unsafe {
        GetVolumeInformationByHandleW(
            last.file.as_raw_handle(),
            ptr::null_mut(),
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            filesystem.as_mut_ptr(),
            filesystem.len() as u32,
        )
    } == 0
    {
        return Err(MigrationError::new(PATH_ERROR, io::Error::last_os_error()));
    }
    if !filesystem.starts_with(&[78, 84, 70, 83, 0]) {
        return Err(bad(path, "expected NTFS"));
    }
    Ok((last.path.clone(), pins))
}

fn final_name(file: &File) -> Result<PathBuf> {
    let mut buffer = vec![0; 32_768];
    // SAFETY: the file owns the handle and the buffer is writable.
    let written = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            0,
        )
    } as usize;
    if written == 0 || written >= buffer.len() {
        return Err(MigrationError::new(PATH_ERROR, io::Error::last_os_error()));
    }
    Ok(PathBuf::from(
        String::from_utf16(&buffer[..written]).code(PATH_ERROR)?,
    ))
}

pub(super) fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain([0]).collect()
}

pub(super) fn absent(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(MigrationError::new(PATH_ERROR, error)),
    }
}

fn require_outside_sync_root(file: &File, path: &Path) -> Result<()> {
    let mut info = CF_SYNC_ROOT_BASIC_INFO::default();
    let mut written = 0;
    // SAFETY: the controlled directory handle and output buffers are live.
    let status = unsafe {
        CfGetSyncRootInfoByHandle(
            file.as_raw_handle(),
            CF_SYNC_ROOT_INFO_BASIC,
            (&mut info as *mut CF_SYNC_ROOT_BASIC_INFO).cast(),
            mem::size_of::<CF_SYNC_ROOT_BASIC_INFO>() as u32,
            &mut written,
        )
    } as u32;
    check_sync_root_status(status, path)
}

pub(super) fn check_sync_root_status(status: u32, path: &Path) -> Result<()> {
    if [ERROR_CLOUD_FILE_NOT_UNDER_SYNC_ROOT, ERROR_NOT_A_CLOUD_FILE]
        .into_iter()
        .any(|error| status == 0x8007_0000 | error)
    {
        return Ok(());
    }
    #[cfg(test)]
    if status == 0x8007_0000 | windows_sys::Win32::Foundation::ERROR_INVALID_FUNCTION
        && fixture_cloud::contains(path)
    {
        return Ok(());
    }
    Err(bad(
        path,
        &format!("outside registered Windows cloud roots could not be established: {status:#010x}"),
    ))
}

fn no_alternate_stream(path: &Path) -> Result<()> {
    let mut data = WIN32_FIND_STREAM_DATA::default();
    let name = wide(path.as_os_str());
    // SAFETY: the name is NUL-terminated and data is writable.
    let stream = unsafe {
        FindFirstStreamW(
            name.as_ptr(),
            FindStreamInfoStandard,
            (&mut data as *mut WIN32_FIND_STREAM_DATA).cast(),
            0,
        )
    };
    if stream == INVALID_HANDLE_VALUE {
        let error = io::Error::last_os_error();
        return if error.raw_os_error() == Some(ERROR_HANDLE_EOF as i32) {
            Ok(())
        } else {
            Err(MigrationError::new(PATH_ERROR, error))
        };
    }
    let default_stream = wide(OsStr::new("::$DATA"));
    let first_is_default = data.cStreamName.starts_with(&default_stream);
    // SAFETY: stream is an open enumeration, and data is writable.
    let next =
        unsafe { FindNextStreamW(stream, (&mut data as *mut WIN32_FIND_STREAM_DATA).cast()) };
    let final_error = io::Error::last_os_error();
    // SAFETY: this is the only owner of the enumeration.
    unsafe { FindClose(stream) };
    if next != 0 || final_error.raw_os_error() != Some(ERROR_HANDLE_EOF as i32) || !first_is_default
    {
        return Err(bad(path, "unexpected or unconfirmed NTFS stream"));
    }
    Ok(())
}

struct LocalAllocation(*mut core::ffi::c_void);

impl Drop for LocalAllocation {
    fn drop(&mut self) {
        // SAFETY: the APIs producing this allocation transfer LocalFree ownership.
        unsafe { LocalFree(self.0) };
    }
}

pub(super) fn sid_string(sid: PSID) -> Result<String> {
    let mut raw = ptr::null_mut();
    // SAFETY: sid is an OS-provided SID and raw is a writable output pointer.
    if unsafe { ConvertSidToStringSidW(sid, &mut raw) } == 0 {
        return Err(MigrationError::new(PATH_ERROR, io::Error::last_os_error()));
    }
    let _allocation = LocalAllocation(raw.cast());
    // SAFETY: the API returns a readable NUL-terminated string.
    unsafe { from_windows_string(raw) }
}

pub(super) unsafe fn from_windows_string(raw: *const u16) -> Result<String> {
    // SAFETY: the caller supplies a live NUL-terminated Windows string.
    let length = (0..32_768)
        .find(|index| unsafe { raw.add(*index).read() } == 0)
        .ok_or_else(|| MigrationError::new(PATH_ERROR, "unterminated Windows string"))?;
    // SAFETY: the preceding scan established the readable range.
    String::from_utf16(unsafe { std::slice::from_raw_parts(raw, length) }).code(PATH_ERROR)
}

fn controlled_acl(file: &File, expected_owner: &str) -> Result<()> {
    let mut owner: PSID = ptr::null_mut();
    let mut acl: *mut ACL = ptr::null_mut();
    let mut raw: PSECURITY_DESCRIPTOR = ptr::null_mut();
    // SAFETY: the live file handle and writable output pointers are valid.
    let code = unsafe {
        GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            ptr::null_mut(),
            &mut acl,
            ptr::null_mut(),
            &mut raw,
        )
    };
    if code != 0 {
        return Err(MigrationError::new(
            PATH_ERROR,
            io::Error::from_raw_os_error(code as i32),
        ));
    }
    let _allocation = LocalAllocation(raw);
    if owner.is_null() || acl.is_null() || sid_string(owner)? != expected_owner {
        return Err(MigrationError::new(
            PATH_ERROR,
            "managed object lacks expected Windows owner or DACL",
        ));
    }
    const WRITE_MASK: u32 = FILE_WRITE_DATA
        | FILE_APPEND_DATA
        | FILE_WRITE_EA
        | FILE_WRITE_ATTRIBUTES
        | FILE_DELETE_CHILD
        | DELETE
        | WRITE_DAC
        | WRITE_OWNER
        | 0x5000_0000; // GENERIC_ALL and GENERIC_WRITE
    // SAFETY: acl lives in the security descriptor retained above.
    for index in 0..u32::from(unsafe { (*acl).AceCount }) {
        let mut raw_ace = ptr::null_mut();
        // SAFETY: the descriptor and output pointer are live.
        if unsafe { GetAce(acl, index, &mut raw_ace) } == 0 {
            return Err(MigrationError::new(PATH_ERROR, io::Error::last_os_error()));
        }
        // SAFETY: GetAce returns a pointer to an ACE with a common header.
        let header = unsafe { &*raw_ace.cast::<windows_sys::Win32::Security::ACE_HEADER>() };
        match header.AceType {
            1 => continue, // ACCESS_DENIED_ACE_TYPE cannot grant write access.
            0 => (),
            _ => {
                return Err(MigrationError::new(
                    PATH_ERROR,
                    "unsupported Windows access ACE",
                ));
            }
        }
        // SAFETY: an ordinary ACCESS_ALLOWED_ACE contains the mask and SID.
        let ace = unsafe { &*raw_ace.cast::<ACCESS_ALLOWED_ACE>() };
        if ace.Mask & WRITE_MASK != 0 {
            let trustee = sid_string(ptr::addr_of!(ace.SidStart).cast_mut().cast())?;
            if trustee != expected_owner && trustee != "S-1-5-18" && trustee != "S-1-5-32-544" {
                return Err(MigrationError::new(
                    PATH_ERROR,
                    format!("unexpected write grant to {trustee}"),
                ));
            }
        }
    }
    Ok(())
}

pub(super) fn require_no_sidecars(db: &Path) -> Result<()> {
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut path = db.as_os_str().to_os_string();
        path.push(suffix);
        if !absent(Path::new(&path))? {
            return Err(MigrationError::new(
                ErrorCode::DatabaseRecoveryRequired,
                "managed rollback-mode database has an unresolved sidecar",
            ));
        }
    }
    Ok(())
}

pub(super) fn read_regular(path: &Path, owner: &str, limit: u64) -> Result<Vec<u8>> {
    let _pin = Pin::file(path, owner)?;
    let file = File::open(path).code(PATH_ERROR)?;
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .code(PATH_ERROR)?;
    if bytes.len() as u64 > limit {
        return Err(bad(path, "managed evidence exceeds its size limit"));
    }
    Ok(bytes)
}

pub(super) fn create_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .code(PATH_ERROR)?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .code(PATH_ERROR)
}

pub(super) fn publish(source: &Path, destination: &Path) -> Result<()> {
    let source = wide(source.as_os_str());
    let destination = wide(destination.as_os_str());
    // SAFETY: both paths are NUL-terminated and their already pinned parent is stable.
    if unsafe {
        MoveFileExW(
            source.as_ptr(),
            destination.as_ptr(),
            MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err(MigrationError::new(PATH_ERROR, io::Error::last_os_error()));
    }
    Ok(())
}

fn bad(path: &Path, detail: &str) -> MigrationError {
    MigrationError::new(PATH_ERROR, format!("{}: {detail}", path.display()))
}

pub(super) fn verify_transaction_sidecars(db: &Path, owner: &str) -> Result<()> {
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut sidecar = db.as_os_str().to_os_string();
        sidecar.push(suffix);
        let path = Path::new(&sidecar);
        if !absent(path)? {
            if suffix != "-journal" {
                return Err(bad(
                    path,
                    "unexpected WAL sidecar in managed rollback transaction",
                ));
            }
            // Drop this pin before returning so SQLite can delete its own journal.
            let _journal = Pin::file(path, owner)?;
        }
    }
    Ok(())
}

#[cfg(test)]
pub(in crate::windows_host) mod fixture_cloud {
    use super::*;
    use std::cell::RefCell;
    use std::marker::PhantomData;
    use std::rc::Rc;

    thread_local! {
        static TEMP_ROOT: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    }

    pub(crate) struct Scope(PathBuf, PhantomData<Rc<()>>);

    impl Scope {
        pub fn bind(root: &Path) -> Self {
            Self::bind_under(root, &std::env::temp_dir())
        }

        pub fn bind_target_volume(root: &Path) -> Self {
            Self::bind_under(root, &Path::new(env!("CARGO_MANIFEST_DIR")).join("target"))
        }

        fn bind_under(root: &Path, expected_parent: &Path) -> Self {
            let metadata = fs::symlink_metadata(root).expect("fixture root must exist");
            assert!(metadata.is_dir());
            assert_eq!(metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT, 0);
            let root = root.canonicalize().expect("canonical fixture root");
            assert_eq!(
                root.parent(),
                Some(expected_parent.canonicalize().unwrap().as_path())
            );
            assert!(
                root.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("vss-d3-new-"))
            );
            TEMP_ROOT.with_borrow_mut(|roots| {
                assert!(!roots.contains(&root), "fixture root is already bound");
                roots.push(root.clone());
            });
            Self(root, PhantomData)
        }
    }

    impl Drop for Scope {
        fn drop(&mut self) {
            TEMP_ROOT.with_borrow_mut(|roots| roots.retain(|root| root != &self.0));
        }
    }

    pub(super) fn contains(path: &Path) -> bool {
        // The caller supplies the final name of a no-follow NTFS handle,
        // after validating the object's owner and DACL.
        TEMP_ROOT.with_borrow(|root| root.iter().any(|root| path.starts_with(root)))
    }
}
