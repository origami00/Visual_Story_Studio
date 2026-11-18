use std::ffi::{OsStr, OsString, c_void};
use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Component, Path, PathBuf, Prefix};
use std::{mem, ptr, slice};

use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, LocalFree},
    Security::{
        ACCESS_ALLOWED_ACE, ACE_HEADER, ACL,
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT,
        },
        CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION, GetAce, GetSecurityDescriptorControl,
        GetTokenInformation, INHERIT_ONLY_ACE, OBJECT_INHERIT_ACE, OWNER_SECURITY_INFORMATION,
        PSID, SE_DACL_PROTECTED, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
    },
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, CreateDirectoryW, DELETE, FILE_ATTRIBUTE_DIRECTORY,
        FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DELETE_CHILD,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_EXECUTE,
        FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
        FILE_SHARE_WRITE, FILE_TYPE_DISK, GetDriveTypeW, GetFileInformationByHandle, GetFileType,
        GetFinalPathNameByHandleW, READ_CONTROL,
    },
    System::{
        Com::CoTaskMemFree,
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
    UI::Shell::{FOLDERID_LocalAppData, SHGetKnownFolderPath},
};

use crate::Environment;

use super::PathError;

// The ACL has one trustee. These rights cover ordinary file CRUD, directory
// traversal, and deletion of SQLite sidecars within the managed directories.
const PRIVATE_ACCESS: u32 =
    FILE_GENERIC_READ | FILE_GENERIC_WRITE | FILE_GENERIC_EXECUTE | DELETE | FILE_DELETE_CHILD;
const INHERIT_BOTH: u32 = OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE;
const DRIVE_FIXED: u32 = 3;
const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;

pub(crate) struct SecureRoot {
    pub config: PathBuf,
    pub data: PathBuf,
    pub runtime: PathBuf,
    owner: String,
    // Keep the entire directory chain open without sharing deletion while
    // the service uses the canonical paths with SQLite and std APIs.
    _directories: Vec<File>,
}

pub(crate) fn local_app_data() -> Result<PathBuf, PathError> {
    let mut name = ptr::null_mut();
    // SAFETY: name is writable and a null token selects the current user.
    let status =
        unsafe { SHGetKnownFolderPath(&FOLDERID_LocalAppData, 0, ptr::null_mut(), &mut name) };
    let result = if status >= 0 && !name.is_null() {
        // SAFETY: a successful query returns a NUL-terminated path.
        unsafe { windows_string(name) }.map(PathBuf::from)
    } else {
        Err(io::Error::other(format!("Windows Known Folder query failed ({status:#x})")).into())
    };
    // SAFETY: Shell allocates the output with the COM allocator, which accepts null.
    unsafe { CoTaskMemFree(name.cast()) };
    result
}

pub(crate) fn prepare_root(base: &Path, environment: Environment) -> Result<SecureRoot, PathError> {
    environment_root(base, environment, true)
}

pub(crate) fn existing_root(
    base: &Path,
    environment: Environment,
) -> Result<SecureRoot, PathError> {
    environment_root(base, environment, false)
}

fn environment_root(
    base: &Path,
    environment: Environment,
    initialize: bool,
) -> Result<SecureRoot, PathError> {
    let (base, mut directories) = pin_base(base)?;
    let owner = user_sid()?;
    let descriptor = security_descriptor(&format!(
        "O:{owner}D:P(A;OICI;0x{PRIVATE_ACCESS:x};;;{owner})"
    ))?;

    // This ancestor is shared with the main application. Preserve its existing ACL.
    let shared = base.join("VisualStoryStudio");
    directories.push(prepare_directory(&shared, None, initialize)?);

    let dashboard = shared.join("Dashboard");
    let private = Some((owner.as_str(), &descriptor));
    directories.push(prepare_directory(&dashboard, private, initialize)?);
    let environment = dashboard.join(match environment {
        Environment::Development => "Development",
        Environment::Staging => "Staging",
        Environment::Production => "Production",
    });
    directories.push(prepare_directory(&environment, private, initialize)?);

    let [config, data, runtime] = ["config", "data", "runtime"].map(|name| environment.join(name));
    let children = [&config, &data, &runtime];
    // Inspect existing children before creating any missing siblings.
    let existing = [
        open_directory(children[0], Some(&owner))?,
        open_directory(children[1], Some(&owner))?,
        open_directory(children[2], Some(&owner))?,
    ];
    for (path, file) in children.into_iter().zip(existing) {
        let file = match file {
            Some(file) => file,
            None if initialize => create_directory(path, private)?,
            None => return Err(io::Error::from(io::ErrorKind::NotFound).into()),
        };
        directories.push(file);
    }

    Ok(SecureRoot {
        config,
        data,
        runtime,
        owner,
        _directories: directories,
    })
}

impl SecureRoot {
    pub(crate) fn hold_instance(&self) -> Result<File, PathError> {
        let path = self.runtime.join("instance.lock");
        let file = no_follow()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)?;
        verify_regular(&file, &path, &self.owner)?;
        match file.try_lock() {
            Ok(()) => Ok(file),
            Err(TryLockError::WouldBlock) => Err(PathError::AlreadyRunning),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }

    pub(crate) fn verify_file(&self, path: &Path) -> Result<bool, PathError> {
        let parent = path
            .parent()
            .filter(|parent| {
                [&self.config, &self.data, &self.runtime]
                    .iter()
                    .any(|directory| parent.as_os_str() == directory.as_os_str())
            })
            .ok_or(PathError::UnsafePath(
                "file is outside the managed directories",
            ))?;
        let name =
            path.file_name()
                .filter(|name| ordinary_name(name))
                .ok_or(PathError::UnsafePath(
                    "file has an unsupported Windows name",
                ))?;
        if parent.join(name).as_os_str() != path.as_os_str() {
            return Err(PathError::UnsafePath(
                "file path does not use its exact name",
            ));
        }

        let file = match no_follow()
            .access_mode(FILE_READ_ATTRIBUTES | READ_CONTROL)
            .open(path)
        {
            Ok(file) => file,
            Err(error) if is_missing(&error) => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        verify_regular(&file, path, &self.owner)?;
        Ok(true)
    }
}

pub(crate) fn pin_base(base: &Path) -> Result<(PathBuf, Vec<File>), PathError> {
    let mut components = base.components();
    let drive = match (components.next(), components.next()) {
        (Some(Component::Prefix(prefix)), Some(Component::RootDir)) => match prefix.kind() {
            Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => {
                char::from(drive.to_ascii_uppercase())
            }
            _ => return Err(PathError::UnsafePath("expected a local Windows drive")),
        },
        _ => {
            return Err(PathError::UnsafePath(
                "expected an absolute Windows directory",
            ));
        }
    };
    if base
        .as_os_str()
        .as_encoded_bytes()
        .split(|unit| b"\\/".contains(unit))
        .any(|part| part == b"." || part == b"..")
    {
        return Err(PathError::UnsafePath("path contains a relative component"));
    }

    let drive_root = format!("{drive}:\\");
    let drive_name = wide(drive_root.as_ref());
    // SAFETY: drive_name holds a NUL-terminated drive root.
    if unsafe { GetDriveTypeW(drive_name.as_ptr()) } != DRIVE_FIXED {
        return Err(PathError::UnsafePath(
            "expected a fixed local Windows drive",
        ));
    }
    let mut path = PathBuf::from(format!(r"\\?\{drive}:\"));
    let root = no_follow().access_mode(FILE_READ_ATTRIBUTES).open(&path)?;
    verify_object(&root, true)?;
    require_final_name(&root, &path)?;
    let mut directories = vec![root];

    for part in components {
        let Component::Normal(name) = part else {
            return Err(PathError::UnsafePath("invalid Windows directory component"));
        };
        if !ordinary_name(name) {
            return Err(PathError::UnsafePath("invalid Windows directory name"));
        }
        let file = no_follow()
            .access_mode(FILE_READ_ATTRIBUTES)
            .open(path.join(name))?;
        verify_object(&file, true)?;
        let actual = final_name(&file)?;
        // A trusted OS path can contain a short DOS name. Resolve it only
        // within the already pinned parent and keep its canonical spelling.
        if actual.parent().map(Path::as_os_str) != Some(path.as_os_str()) {
            return Err(PathError::UnsafePath("directory leaves its pinned parent"));
        }
        path = actual;
        directories.push(file);
    }
    Ok((path, directories))
}

/// Keep the selected native executable in place and read-only while Git runs.
pub(crate) fn pin_executable(path: &Path) -> Result<File, PathError> {
    let file = no_follow()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ)
        .open(path)?;
    // The installed Git for Windows cmd/git.exe can have multiple NTFS names.
    // This open denies write and delete sharing on the underlying file.
    let info = disk_file_info(&file)?;
    if info.dwFileAttributes
        & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_DIRECTORY)
        != 0
    {
        return Err(PathError::UnsafePath(
            "expected an installed Git executable",
        ));
    }
    require_final_name(&file, path)?;
    Ok(file)
}

pub(crate) fn check_collection_file(path: &Path) -> Result<(), PathError> {
    let file = no_follow().access_mode(FILE_READ_ATTRIBUTES).open(path)?;
    verify_object(&file, false)
}

fn prepare_directory(
    path: &Path,
    private: Option<(&str, &LocalAllocation)>,
    initialize: bool,
) -> Result<File, PathError> {
    match open_directory(path, private.map(|(owner, _)| owner))? {
        Some(file) => Ok(file),
        None if initialize => create_directory(path, private),
        None => Err(io::Error::from(io::ErrorKind::NotFound).into()),
    }
}

fn create_directory(
    path: &Path,
    private: Option<(&str, &LocalAllocation)>,
) -> Result<File, PathError> {
    let attributes = private.map(|(_, descriptor)| SECURITY_ATTRIBUTES {
        nLength: mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: 0,
    });
    let name = wide(path.as_os_str());
    // SAFETY: the path, optional attributes and its descriptor live through the call.
    if unsafe {
        CreateDirectoryW(
            name.as_ptr(),
            attributes.as_ref().map_or(ptr::null(), ptr::from_ref),
        )
    } == 0
    {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_ALREADY_EXISTS as i32) {
            return Err(error.into());
        }
    }
    open_directory(path, private.map(|(owner, _)| owner))?.ok_or(PathError::UnsafePath(
        "managed directory disappeared during startup",
    ))
}

fn open_directory(path: &Path, owner: Option<&str>) -> Result<Option<File>, PathError> {
    let access = FILE_READ_ATTRIBUTES | if owner.is_some() { READ_CONTROL } else { 0 };
    let file = match no_follow().access_mode(access).open(path) {
        Ok(file) => file,
        Err(error) if is_missing(&error) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    verify_object(&file, true)?;
    require_final_name(&file, path)?;
    if let Some(owner) = owner {
        verify_acl(&file, owner, true)?;
    }
    Ok(Some(file))
}

fn no_follow() -> OpenOptions {
    let mut options = OpenOptions::new();
    options
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
    options
}

fn is_missing(error: &io::Error) -> bool {
    // ERROR_PATH_NOT_FOUND is a missing parent, which must never be absent
    // for a direct child of a pinned directory.
    error.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32)
}

fn verify_regular(file: &File, path: &Path, owner: &str) -> Result<(), PathError> {
    verify_object(file, false)?;
    require_final_name(file, path)?;
    verify_acl(file, owner, false)
}

fn verify_object(file: &File, directory: bool) -> Result<(), PathError> {
    let info = disk_file_info(file)?;
    let attributes = info.dwFileAttributes;
    if attributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE) != 0
        || (attributes & FILE_ATTRIBUTE_DIRECTORY != 0) != directory
        || (!directory && info.nNumberOfLinks != 1)
    {
        return Err(PathError::UnsafePath(
            "unexpected Windows object attributes or link count",
        ));
    }
    Ok(())
}

pub(crate) fn file_identity(file: &File) -> Result<(u32, u64), PathError> {
    let info = disk_file_info(file)?;
    Ok((
        info.dwVolumeSerialNumber,
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    ))
}

fn disk_file_info(file: &File) -> Result<BY_HANDLE_FILE_INFORMATION, PathError> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let handle = file.as_raw_handle();
    // SAFETY: file owns a live handle and info is a writable output buffer.
    if unsafe { GetFileType(handle) } != FILE_TYPE_DISK {
        return Err(PathError::UnsafePath(
            "object is outside the disk filesystem",
        ));
    }
    // SAFETY: handle and info are valid for this metadata query.
    if unsafe { GetFileInformationByHandle(handle, &mut info) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(info)
}

fn final_name(file: &File) -> Result<PathBuf, PathError> {
    let mut buffer = vec![0; 32_768];
    // SAFETY: the file handle is live and buffer has capacity for the supplied length.
    let written = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            0,
        )
    } as usize;
    if written == 0 {
        return Err(io::Error::last_os_error().into());
    }
    if written >= buffer.len() {
        return Err(PathError::UnsafePath(
            "resolved Windows path exceeds supported length",
        ));
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..written])))
}

fn require_final_name(file: &File, expected: &Path) -> Result<(), PathError> {
    if final_name(file)?.as_os_str() != expected.as_os_str() {
        return Err(PathError::UnsafePath(
            "resolved Windows path does not match its expected name",
        ));
    }
    Ok(())
}

fn ordinary_name(name: &OsStr) -> bool {
    let bytes = name.as_encoded_bytes();
    bytes.last().is_some_and(|last| !b". ".contains(last))
        && bytes
            .iter()
            .all(|unit| *unit >= b' ' && !b"\"*/:<>?\\|".contains(unit))
}

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain([0]).collect()
}

unsafe fn windows_string(raw: *const u16) -> Result<OsString, PathError> {
    let len = (0..32_768)
        // SAFETY: caller supplies a live NUL-terminated Windows string.
        .find(|&index| unsafe { raw.add(index).read() } == 0)
        .ok_or(PathError::UnsafePath("unterminated Windows string"))?;
    // SAFETY: the scan established this range within the allocation.
    Ok(OsString::from_wide(unsafe {
        slice::from_raw_parts(raw, len)
    }))
}

struct LocalAllocation(*mut c_void);

impl Drop for LocalAllocation {
    fn drop(&mut self) {
        // SAFETY: this allocation was transferred from a Win32 LocalAlloc producer.
        unsafe { LocalFree(self.0) };
    }
}

fn user_sid() -> Result<String, PathError> {
    let mut token = ptr::null_mut();
    // SAFETY: the process pseudo-handle is valid and token is writable.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: OpenProcessToken transferred ownership of this handle.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut bytes = 0;
    // SAFETY: a null buffer with length zero queries the required length.
    unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            ptr::null_mut(),
            0,
            &mut bytes,
        )
    };
    if (bytes as usize) < mem::size_of::<TOKEN_USER>() {
        return Err(io::Error::last_os_error().into());
    }
    let mut storage = vec![0_usize; (bytes as usize).div_ceil(mem::size_of::<usize>())];
    // SAFETY: the buffer is aligned and has the requested length.
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            storage.as_mut_ptr().cast(),
            bytes,
            &mut bytes,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: the successful call populated TOKEN_USER and its SID in storage.
    sid_string(unsafe { (*storage.as_ptr().cast::<TOKEN_USER>()).User.Sid })
}

fn sid_string(sid: PSID) -> Result<String, PathError> {
    let mut name = ptr::null_mut();
    // SAFETY: sid comes from Windows token or file security metadata.
    if unsafe { ConvertSidToStringSidW(sid, &mut name) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    let _allocation = LocalAllocation(name.cast());
    // SAFETY: the successful conversion returns a NUL-terminated SID string.
    unsafe { windows_string(name) }?
        .into_string()
        .map_err(|_| PathError::UnsafePath("Windows returned an invalid SID string"))
}

fn security_descriptor(sddl: &str) -> Result<LocalAllocation, PathError> {
    let name = wide(sddl.as_ref());
    let mut descriptor = ptr::null_mut();
    // SAFETY: the SDDL string is terminated and descriptor is writable.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            name.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    Ok(LocalAllocation(descriptor))
}

fn verify_acl(file: &File, expected_owner: &str, directory: bool) -> Result<(), PathError> {
    let mut owner = ptr::null_mut();
    let mut acl: *mut ACL = ptr::null_mut();
    let mut descriptor = ptr::null_mut();
    // SAFETY: the file handle is live and the requested descriptor outputs are writable.
    let status = unsafe {
        GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            ptr::null_mut(),
            &mut acl,
            ptr::null_mut(),
            &mut descriptor,
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32).into());
    }
    let _allocation = LocalAllocation(descriptor);
    if owner.is_null() || acl.is_null() || sid_string(owner)? != expected_owner {
        return Err(PathError::UnsafePath(
            "managed object requires the current Windows owner and a DACL",
        ));
    }
    if directory {
        let mut flags = 0;
        let mut revision = 0;
        // SAFETY: the descriptor is retained, flags and revision are writable.
        if unsafe { GetSecurityDescriptorControl(descriptor, &mut flags, &mut revision) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        if flags & SE_DACL_PROTECTED == 0 {
            return Err(PathError::UnsafePath(
                "managed directory DACL must block inherited grants",
            ));
        }
    }

    // SAFETY: acl points into the retained security descriptor.
    if unsafe { (*acl).AceCount } != 1 {
        return Err(PathError::UnsafePath(
            "managed object must have a single private access grant",
        ));
    }
    let mut raw = ptr::null_mut();
    // SAFETY: the retained ACL has one ACE and raw is writable.
    if unsafe { GetAce(acl, 0, &mut raw) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: GetAce supplies a live ACE containing the common header.
    let header = unsafe { &*raw.cast::<ACE_HEADER>() };
    let flags = u32::from(header.AceFlags);
    if header.AceType != ACCESS_ALLOWED_ACE_TYPE
        || flags & INHERIT_ONLY_ACE != 0
        || (directory && flags != INHERIT_BOTH)
    {
        return Err(PathError::UnsafePath(
            "managed object has unexpected Windows ACL inheritance",
        ));
    }
    // SAFETY: the header declares an ordinary ACCESS_ALLOWED_ACE.
    let ace = unsafe { &*raw.cast::<ACCESS_ALLOWED_ACE>() };
    let trustee = ptr::addr_of!(ace.SidStart).cast_mut().cast();
    if ace.Mask & PRIVATE_ACCESS != PRIVATE_ACCESS || sid_string(trustee)? != expected_owner {
        return Err(PathError::UnsafePath(
            "managed object does not grant the current Windows user private access",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn three_private_roots_and_competing_instance_locks() {
        let temporary = TempDir::new().unwrap();
        let mut locks = Vec::new();
        let mut roots = Vec::new();
        for environment in [
            Environment::Development,
            Environment::Staging,
            Environment::Production,
        ] {
            let root = prepare_root(temporary.path(), environment).unwrap();
            assert!(
                !root
                    .verify_file(&root.config.join("identity.json"))
                    .unwrap()
            );
            let lock = root.hold_instance().unwrap();
            assert!(matches!(
                root.hold_instance(),
                Err(PathError::AlreadyRunning)
            ));
            assert!(
                root.verify_file(&root.runtime.join("instance.lock"))
                    .unwrap()
            );
            let competing = prepare_root(temporary.path(), environment).unwrap();
            assert!(matches!(
                competing.hold_instance(),
                Err(PathError::AlreadyRunning)
            ));
            locks.push(lock);
            roots.push(root);
        }
        for (root, lock) in roots.into_iter().zip(locks) {
            drop(lock);
            assert!(root.hold_instance().is_ok());
        }
    }

    #[test]
    fn refuses_an_existing_broad_acl_without_writing_siblings() {
        let temporary = TempDir::new().unwrap();
        let root = prepare_root(temporary.path(), Environment::Development).unwrap();
        let (config, data, runtime) =
            (root.config.clone(), root.data.clone(), root.runtime.clone());
        drop(root);
        for path in [&config, &data, &runtime] {
            fs::remove_dir(path).unwrap();
        }
        let owner = user_sid().unwrap();
        let broad = security_descriptor(&format!(
            "O:{owner}D:P(A;OICI;0x{PRIVATE_ACCESS:x};;;{owner})(A;;GR;;;WD)"
        ))
        .unwrap();
        assert!(matches!(
            create_directory(&data, Some((&owner, &broad))),
            Err(PathError::UnsafePath(_))
        ));
        let marker = data.join("existing.bin");
        fs::write(&marker, b"original").unwrap();

        assert!(matches!(
            prepare_root(temporary.path(), Environment::Development),
            Err(PathError::UnsafePath(_))
        ));
        assert!(!config.exists());
        assert!(!runtime.exists());
        assert_eq!(fs::read(&marker).unwrap(), b"original");
    }

    #[test]
    fn refuses_file_with_a_broad_acl_without_writing_it() {
        use std::io::Write;
        use windows_sys::Win32::{
            Foundation::INVALID_HANDLE_VALUE,
            Storage::FileSystem::{CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL},
        };

        let temporary = TempDir::new().unwrap();
        let root = prepare_root(temporary.path(), Environment::Development).unwrap();
        let path = root.config.join("identity.json");
        let owner = &root.owner;
        let broad = security_descriptor(&format!(
            "O:{owner}D:P(A;;0x{PRIVATE_ACCESS:x};;;{owner})(A;;GR;;;WD)"
        ))
        .unwrap();
        let attributes = SECURITY_ATTRIBUTES {
            nLength: mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: broad.0,
            bInheritHandle: 0,
        };
        let name = wide(path.as_os_str());
        // SAFETY: name is NUL-terminated and attributes retains its descriptor.
        let raw = unsafe {
            CreateFileW(
                name.as_ptr(),
                FILE_GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                &attributes,
                CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL,
                ptr::null_mut(),
            )
        };
        assert_ne!(raw, INVALID_HANDLE_VALUE);
        // SAFETY: a successful CreateFileW transfers ownership of the handle.
        let mut file = unsafe { File::from_raw_handle(raw) };
        file.write_all(b"existing identity").unwrap();
        drop(file);

        assert!(matches!(
            root.verify_file(&path),
            Err(PathError::UnsafePath(_))
        ));
        assert_eq!(fs::read(path).unwrap(), b"existing identity");
        assert!(!root.runtime.join("instance.lock").exists());
    }

    #[test]
    fn refuses_paths_outside_the_managed_directories_and_aliased_files() {
        let temporary = TempDir::new().unwrap();
        let root = prepare_root(temporary.path(), Environment::Development).unwrap();
        let original = root.data.join("dashboard.sqlite");
        fs::write(&original, b"existing dashboard data").unwrap();
        assert!(root.verify_file(&original).unwrap());

        let outside = temporary.path().join("outside.sqlite");
        assert!(matches!(
            root.verify_file(&outside),
            Err(PathError::UnsafePath(_))
        ));
        assert!(!outside.exists());

        let alias = root.data.join("alias.sqlite");
        fs::hard_link(&original, &alias).unwrap();
        for path in [&original, &alias] {
            assert!(matches!(
                root.verify_file(path),
                Err(PathError::UnsafePath(_))
            ));
            assert_eq!(fs::read(path).unwrap(), b"existing dashboard data");
        }
    }
}
