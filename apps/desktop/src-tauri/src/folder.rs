use std::path::{Path, PathBuf};

/// Keep this guard alive for the whole project session, including the last write.
#[derive(Debug)]
pub struct FolderGuard {
    path: PathBuf,
    #[cfg(windows)]
    pin: native::Pin,
}

impl FolderGuard {
    pub fn open(selected: &Path) -> Result<Self, String> {
        #[cfg(windows)]
        {
            Ok(Self {
                path: selected.to_owned(),
                pin: native::pin(selected, native::Target::Directory)?,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = selected;
            Err(UNSUPPORTED.into())
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn verify(&self) -> Result<(), String> {
        #[cfg(windows)]
        {
            self.verify_target(native::Target::Directory)
        }
        #[cfg(not(windows))]
        Err(UNSUPPORTED.into())
    }

    /// Ask Windows for both rights before reserving a project marker. Do not
    /// probe by writing files or request create rights on parent directories.
    pub fn require_creation_access(&self) -> Result<(), String> {
        #[cfg(windows)]
        {
            self.verify_target(native::Target::NewProject)
        }
        #[cfg(not(windows))]
        Err(UNSUPPORTED.into())
    }

    #[cfg(windows)]
    fn verify_target(&self, target: native::Target) -> Result<(), String> {
        let current = native::pin(&self.path, target)?;
        if current.identity != self.pin.identity {
            return Err("项目文件夹已变更，请重新选择。".into());
        }
        Ok(())
    }
}

/// Check an existing file at this instant. Keep the folder guard around the I/O.
pub fn verify_regular(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        native::pin(path, native::Target::File).map(drop)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err(UNSUPPORTED.into())
    }
}

#[cfg(windows)]
/// Publish an already pinned object without replacing any existing name.
/// The caller holds the directory guards and a DELETE-capable source handle.
pub(crate) fn rename_new(file: &std::fs::File, destination: &Path) -> std::io::Result<()> {
    use std::io;
    use std::{
        mem::offset_of,
        os::windows::{ffi::OsStrExt, io::AsRawHandle},
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_RENAME_INFO, FileRenameInfo, SetFileInformationByHandle,
    };

    let name: Vec<_> = destination.as_os_str().encode_wide().collect();
    if name.is_empty() || name.len() > 32_767 || name.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let bytes = name.len() * size_of::<u16>();
    let offset = offset_of!(FILE_RENAME_INFO, FileName);
    // FileNameLength excludes the terminator. Without separately reserving
    // it, names ending exactly at a word boundary have no trailing zero.
    let capacity = offset + bytes + size_of::<u16>();
    // Aligned, variable-length FILE_RENAME_INFO. Zero flags disable replacement.
    let mut buffer = vec![0usize; capacity.div_ceil(size_of::<usize>())];
    let base = buffer.as_mut_ptr().cast::<u8>();
    // SAFETY: the allocation is pointer-aligned and includes the header, all
    // UTF-16 units and a trailing zero. The exclusive handle remains open.
    let renamed = unsafe {
        (*base.cast::<FILE_RENAME_INFO>()).FileNameLength = bytes as u32;
        std::ptr::copy_nonoverlapping(name.as_ptr(), base.add(offset).cast::<u16>(), name.len());
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileRenameInfo,
            base.cast(),
            capacity as u32,
        )
    };
    if renamed == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
const UNSUPPORTED: &str = "当前版本仅支持 Windows 本地项目文件夹。";

#[cfg(windows)]
mod native {
    use std::{
        ffi::OsString,
        fs::{File, OpenOptions},
        os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle},
        path::{Component, Path, PathBuf, Prefix},
        ptr,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_ATTRIBUTE_DEVICE,
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY,
        FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_DISK, GetDriveTypeW,
        GetFileInformationByHandle, GetFileType, GetFinalPathNameByHandleW,
        GetVolumeInformationByHandleW, VOLUME_NAME_GUID,
    };

    const DRIVE_FIXED: u32 = 3;
    const LOCAL: &str = "请选择本机固定磁盘上的 NTFS 文件夹。";
    const INVALID: &str = "项目路径无效，请重新选择文件夹。";
    const UNAVAILABLE: &str = "无法访问项目路径，请检查文件是否存在、被占用或缺少读取权限。";

    #[derive(Clone, Copy, PartialEq)]
    pub(super) enum Target {
        File,
        Directory,
        NewProject,
    }

    #[derive(Debug)]
    pub(super) struct Pin {
        // No FILE_SHARE_DELETE on any component while the project is open.
        _handles: Vec<File>,
        pub(super) identity: (u32, u32, u32),
    }

    fn local_drive(path: &Path) -> Result<u8, String> {
        let mut parts = path.components();
        let drive = match (parts.next(), parts.next()) {
            (Some(Component::Prefix(prefix)), Some(Component::RootDir)) => match prefix.kind() {
                Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => drive,
                _ => return Err(LOCAL.into()),
            },
            _ => return Err(LOCAL.into()),
        };
        // components() silently removes some dot segments in ordinary DOS paths.
        if path
            .as_os_str()
            .as_encoded_bytes()
            .split(|c| br"\/".contains(c))
            .any(|part| part == b"." || part == b"..")
        {
            return Err(INVALID.into());
        }
        for part in parts {
            let Component::Normal(name) = part else {
                return Err(INVALID.into());
            };
            let bytes = name.as_encoded_bytes();
            if bytes.ends_with(b".")
                || bytes.ends_with(b" ")
                || bytes.iter().any(|c| *c < 32 || b"\"*/:<>?\\|".contains(c))
            {
                return Err(INVALID.into());
            }
        }
        Ok(drive)
    }

    pub(super) fn pin(path: &Path, target: Target) -> Result<Pin, String> {
        let drive = local_drive(path)?;
        let root = [u16::from(drive), b':' as u16, b'\\' as u16, 0];
        // SAFETY: root is a live, NUL-terminated drive root.
        if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
            return Err(LOCAL.into());
        }

        let mut chain: Vec<_> = path.ancestors().collect();
        let root_path = chain.pop().ok_or(INVALID)?;
        let (root_handle, mut info) = inspect(root_path, Target::Directory)?;
        require_ntfs(&root_handle)?;
        let mut parent = resolved(&root_handle)?;
        // A drive substituted for a subdirectory could hide a reparse point.
        if parent.parent().is_some() || (target != Target::Directory && chain.is_empty()) {
            return Err(INVALID.into());
        }
        let mut handles = vec![root_handle];
        while let Some(component) = chain.pop() {
            let kind = if chain.is_empty() {
                target
            } else {
                Target::Directory
            };
            let (handle, next) = inspect(component, kind)?;
            let actual = resolved(&handle)?;
            if actual.parent() != Some(parent.as_path()) {
                return Err(INVALID.into());
            }
            parent = actual;
            handles.push(handle);
            info = next;
        }
        Ok(Pin {
            _handles: handles,
            identity: (
                info.dwVolumeSerialNumber,
                info.nFileIndexHigh,
                info.nFileIndexLow,
            ),
        })
    }

    fn inspect(path: &Path, target: Target) -> Result<(File, BY_HANDLE_FILE_INFORMATION), String> {
        // FILE_LIST_DIRECTORY participates in Windows sharing checks. Attribute
        // access alone would not prevent the directory from being renamed.
        let access = match target {
            Target::File => FILE_READ_ATTRIBUTES,
            Target::Directory => FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES,
            Target::NewProject => {
                FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY
            }
        };
        let file = OpenOptions::new()
            .access_mode(access)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|_| match target {
                Target::NewProject => "无法在此处创建文件和子文件夹，请选择其他可写的空文件夹。",
                _ => UNAVAILABLE,
            })?;
        let handle = file.as_raw_handle();
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: file owns the handle and info is writable for the entire call.
        if unsafe {
            GetFileType(handle) != FILE_TYPE_DISK
                || GetFileInformationByHandle(handle, &mut info) == 0
        } {
            return Err(UNAVAILABLE.into());
        }
        let attributes = info.dwFileAttributes;
        if attributes
            & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_DEVICE)
            != 0
        {
            return Err("项目路径不能包含链接、重定向目录或离线文件。".into());
        }
        if (attributes & FILE_ATTRIBUTE_DIRECTORY != 0) != (target != Target::File) {
            return Err("项目路径中的文件或文件夹类型不正确。".into());
        }
        if target == Target::File && info.nNumberOfLinks != 1 {
            return Err("项目文件不能使用硬链接。".into());
        }
        Ok((file, info))
    }

    fn require_ntfs(root: &File) -> Result<(), String> {
        let mut fs = [0u16; 32];
        // SAFETY: the handle and filesystem buffer are live. Unused outputs are null.
        let ok = unsafe {
            GetVolumeInformationByHandleW(
                root.as_raw_handle(),
                ptr::null_mut(),
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                fs.as_mut_ptr(),
                fs.len() as u32,
            )
        };
        if ok == 0 || !fs.starts_with(&[78, 84, 70, 83, 0]) {
            return Err(LOCAL.into());
        }
        Ok(())
    }

    fn resolved(file: &File) -> Result<PathBuf, String> {
        let mut name = vec![0u16; 32_768];
        // SAFETY: the file owns the handle and the buffer has the supplied capacity.
        let len = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                name.as_mut_ptr(),
                name.len() as u32,
                VOLUME_NAME_GUID,
            )
        } as usize;
        if len == 0 || len >= name.len() {
            return Err(UNAVAILABLE.into());
        }
        Ok(OsString::from_wide(&name[..len]).into())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn project_preflight_checks_write_access_without_changing_the_folder() {
            let empty = tempfile::tempdir().unwrap();
            let folder = super::super::FolderGuard::open(empty.path()).unwrap();
            // Deny write sharing only on this temporary directory. An ordinary
            // read must still work, while the creation preflight must fail.
            let reader = OpenOptions::new()
                .access_mode(FILE_LIST_DIRECTORY)
                .share_mode(FILE_SHARE_READ)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(empty.path())
                .unwrap();
            folder.verify().unwrap();
            assert!(folder.require_creation_access().is_err());
            drop(reader);
            folder.require_creation_access().unwrap();
            assert!(empty.path().read_dir().unwrap().next().is_none());
        }

        #[test]
        fn accepts_unicode_drive_paths_and_rejects_ambiguous_names() {
            for path in [r"F:\创作 甲\剧本", r"\\?\F:\创作 甲\剧本"] {
                assert_eq!(local_drive(Path::new(path)).unwrap(), b'F');
            }
            for path in [
                r"F:剧本",
                r"\\server\share\剧本",
                r"\\.\PhysicalDrive0",
                r"F:\创作\.\剧本",
                r"F:\创作\..\剧本",
                r"F:\剧本\文件:数据",
                r"F:\剧本.\文件",
            ] {
                assert!(local_drive(Path::new(path)).is_err(), "{path}");
            }
        }
    }
}
