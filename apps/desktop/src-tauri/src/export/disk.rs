//! Publication never uses a path-based overwrite or recursive cleanup.
//! A confirmed replacement moves the locked original to a recovery name first.
//! There is a short absent-target window; a racing creator wins, never loses data.
use super::{Work, difference};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Debug)]
pub(crate) struct Published {
    pub path: PathBuf,
    pub recovery_path: Option<PathBuf>,
}

const IO: &str = "无法安全写入导出文件，请检查权限或文件占用。";
const CONFLICT: &str = "导出目标已存在或发生变化，请重新预览。";

fn name(value: &str) -> Result<(), String> {
    let stem = value.split('.').next().unwrap_or("").to_uppercase();
    if value.is_empty()
        || value.encode_utf16().count() > 240
        || value.ends_with(['.', ' '])
        || value.chars().any(|c| c < ' ' || "\"*/:<>?\\|".contains(c))
        || matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        || (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(
                &stem[3..],
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
    {
        return Err("导出文件名无效。".into());
    }
    Ok(())
}

fn check_cancel(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::Acquire) {
        Err("导出已取消。".into())
    } else {
        Ok(())
    }
}

pub(crate) fn existing_digest(
    folder: &crate::folder::FolderGuard,
    filename: &str,
) -> Result<Option<String>, String> {
    Ok(existing_content(folder, filename, None)?.map(|existing| existing.sha256))
}

pub(super) fn existing_content(
    folder: &crate::folder::FolderGuard,
    filename: &str,
    selected: Option<&Work>,
) -> Result<Option<difference::Existing>, String> {
    name(filename)?;
    folder.verify()?;
    #[cfg(windows)]
    {
        native::existing(folder, filename, selected)
    }
    #[cfg(not(windows))]
    {
        let _ = selected;
        Err(IO.into())
    }
}

// Hash every byte even after a difference. A later read failure invalidates
// both the location and the digest used for replacement confirmation.
pub(super) fn stream_digest(
    mut reader: impl Read,
    mut inspect_chunk: impl FnMut(&[u8]),
) -> Result<String, String> {
    let mut hasher = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                hasher.update(&buffer[..n]);
                inspect_chunk(&buffer[..n]);
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(IO.into()),
        }
    }
    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(test)]
fn publish(
    folder: &crate::folder::FolderGuard,
    files: &[(String, Vec<u8>)],
    group: Option<&str>,
    replace_digest: Option<&str>,
    cancelled: &AtomicBool,
) -> Result<Published, String> {
    let names: Vec<_> = files.iter().map(|(name, _)| name.clone()).collect();
    publish_rendered(folder, &names, group, replace_digest, cancelled, |i| {
        Ok(files[i].1.clone())
    })
}

pub(crate) fn publish_rendered(
    folder: &crate::folder::FolderGuard,
    files: &[String],
    group: Option<&str>,
    replace_digest: Option<&str>,
    cancelled: &AtomicBool,
    render: impl FnMut(usize) -> Result<Vec<u8>, String>,
) -> Result<Published, String> {
    if files.is_empty()
        || group.is_none() && files.len() != 1
        || group.is_some() && replace_digest.is_some()
    {
        return Err("导出文件组合无效。".into());
    }
    let mut names = std::collections::HashSet::new();
    for filename in files {
        name(filename)?;
        if !names.insert(filename.to_uppercase()) {
            return Err("导出文件名重复。".into());
        }
    }
    if let Some(group) = group {
        name(group)?;
    }
    if let Some(digest) = replace_digest
        && (digest.len() != 64 || !digest.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return Err(CONFLICT.into());
    }
    check_cancel(cancelled)?;
    folder.verify()?;
    folder.require_creation_access()?;
    #[cfg(windows)]
    {
        native::generate(
            folder,
            files,
            group,
            replace_digest,
            cancelled,
            render,
            || {},
        )
    }
    #[cfg(not(windows))]
    {
        let _ = render;
        Err(IO.into())
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::{
        ffi::c_void,
        fs::{File, OpenOptions},
        io::{Seek, SeekFrom, Write},
        mem,
        os::windows::{
            fs::OpenOptionsExt,
            io::{AsRawHandle, FromRawHandle},
        },
        path::Path,
        ptr,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_DIRECTORY,
        FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_DISK,
        GetFileInformationByHandle, GetFileType, SetFileInformationByHandle,
    };

    const DELETE: u32 = 0x10000;
    const SYNCHRONIZE: u32 = 0x100000;
    const READ: u32 = 0x80000000;
    const WRITE: u32 = 0x40000000;

    // Own the *handle*, never infer ownership from the temporary filename.
    struct Owned {
        file: File,
        remove: bool,
    }
    impl Drop for Owned {
        fn drop(&mut self) {
            if self.remove {
                let delete: u8 = 1;
                // SAFETY: live owned handle; FILE_DISPOSITION_INFO contains one BOOLEAN.
                unsafe {
                    SetFileInformationByHandle(
                        self.file.as_raw_handle(),
                        4,
                        (&delete as *const u8).cast(),
                        1,
                    );
                }
            }
        }
    }
    fn nonce() -> Result<String, String> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|_| IO)?;
        Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
    }
    #[derive(PartialEq, Eq)]
    struct FileIdentity {
        volume: u32,
        index: (u32, u32),
        created: (u32, u32),
    }

    fn inspect(file: &File, directory: bool) -> Result<FileIdentity, String> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: output storage and file handle remain alive throughout the call.
        if unsafe {
            GetFileType(file.as_raw_handle()) != FILE_TYPE_DISK
                || GetFileInformationByHandle(file.as_raw_handle(), &mut info) == 0
        } || info.dwFileAttributes
            & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DEVICE | FILE_ATTRIBUTE_OFFLINE)
            != 0
            || (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) != directory
            || !directory && info.nNumberOfLinks != 1
        {
            return Err(CONFLICT.into());
        }
        Ok(FileIdentity {
            volume: info.dwVolumeSerialNumber,
            index: (info.nFileIndexHigh, info.nFileIndexLow),
            created: (
                info.ftCreationTime.dwHighDateTime,
                info.ftCreationTime.dwLowDateTime,
            ),
        })
    }
    fn digest(file: &mut File) -> Result<String, String> {
        file.seek(SeekFrom::Start(0)).map_err(|_| IO)?;
        stream_digest(file, |_| {})
    }
    fn open_existing(path: &Path) -> Result<Option<File>, String> {
        match OpenOptions::new()
            .access_mode(READ | DELETE)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
        {
            Ok(file) => {
                inspect(&file, false)?;
                Ok(Some(file))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) if matches!(e.raw_os_error(), Some(32 | 33 | 5 | 206)) => Err(io_message(e)),
            Err(_) => Err(CONFLICT.into()),
        }
    }
    pub(super) fn existing(
        folder: &crate::folder::FolderGuard,
        filename: &str,
        selected: Option<&Work>,
    ) -> Result<Option<difference::Existing>, String> {
        open_existing(&folder.path().join(filename))?
            .map(|file| difference::read(file, selected))
            .transpose()
    }
    fn io_message(error: std::io::Error) -> String {
        match error.raw_os_error() {
            Some(39 | 112) => "导出空间不足。请清理目标磁盘或改选其他目录。",
            Some(5 | 19) => "目标目录不可写，请选择有写入权限的目录。",
            Some(32 | 33) => "导出文件正被占用，请关闭占用它的程序或更改文件名。",
            Some(206) => "目标路径过长，请缩短文件名或选择层级更少的目录。",
            _ => IO,
        }
        .to_owned()
    }

    fn stage_file(path: &Path, data: &[u8], cancelled: &AtomicBool) -> Result<Owned, String> {
        stage_with(path, data, cancelled, |file, chunk| file.write_all(chunk))
    }
    fn stage_with(
        path: &Path,
        data: &[u8],
        cancelled: &AtomicBool,
        mut write: impl FnMut(&mut File, &[u8]) -> std::io::Result<()>,
    ) -> Result<Owned, String> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .access_mode(READ | WRITE | DELETE)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .create_new(true)
            .open(path)
            .map_err(io_message)?;
        let mut owned = Owned { file, remove: true };
        inspect(&owned.file, false)?;
        for chunk in data.chunks(64 * 1024) {
            check_cancel(cancelled)?;
            write(&mut owned.file, chunk).map_err(io_message)?;
        }
        owned.file.sync_all().map_err(io_message)?;
        if digest(&mut owned.file)? != format!("{:x}", Sha256::digest(data)) {
            return Err("导出文件完整性校验失败。".into());
        }
        Ok(owned)
    }
    use crate::folder::rename_new as try_rename;
    #[cfg(test)]
    use std::os::windows::ffi::OsStrExt;

    fn rename(file: &File, destination: &Path) -> Result<(), String> {
        try_rename(file, destination).map_err(rename_error)
    }

    fn rename_error(error: std::io::Error) -> String {
        match error.raw_os_error() {
            Some(80 | 183) => CONFLICT.into(),
            _ => io_message(error),
        }
    }

    #[repr(C)]
    struct UnicodeString {
        length: u16,
        maximum: u16,
        buffer: *mut u16,
    }
    #[repr(C)]
    struct ObjectAttributes {
        length: u32,
        root: *mut c_void,
        name: *mut UnicodeString,
        attributes: u32,
        security: *mut c_void,
        quality: *mut c_void,
    }
    #[repr(C)]
    struct IoStatus {
        status: usize,
        information: usize,
    }
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtCreateFile(
            handle: *mut *mut c_void,
            access: u32,
            attributes: *mut ObjectAttributes,
            status: *mut IoStatus,
            allocation: *const i64,
            file_attributes: u32,
            sharing: u32,
            disposition: u32,
            options: u32,
            ea: *const c_void,
            ea_length: u32,
        ) -> i32;
    }
    fn stage_directory(
        folder: &crate::folder::FolderGuard,
        filename: &str,
    ) -> Result<Owned, String> {
        let parent = OpenOptions::new()
            .access_mode(0x81)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(folder.path())
            .map_err(|_| IO)?;
        let mut wide: Vec<u16> = filename.encode_utf16().collect();
        let mut name = UnicodeString {
            length: (wide.len() * 2) as u16,
            maximum: (wide.len() * 2) as u16,
            buffer: wide.as_mut_ptr(),
        };
        let mut attributes = ObjectAttributes {
            length: mem::size_of::<ObjectAttributes>() as u32,
            root: parent.as_raw_handle(),
            name: &mut name,
            attributes: 0x40,
            security: ptr::null_mut(),
            quality: ptr::null_mut(),
        };
        let mut status = IoStatus {
            status: 0,
            information: 0,
        };
        let mut handle = ptr::null_mut();
        // FILE_CREATE + FILE_DIRECTORY_FILE create and acquire ownership atomically.
        // FILE_OPEN_REPARSE_POINT, synchronous I/O; no delete sharing pins the name.
        let result = unsafe {
            NtCreateFile(
                &mut handle,
                DELETE | SYNCHRONIZE | 0x009f,
                &mut attributes,
                &mut status,
                ptr::null(),
                0x10,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                2,
                0x200021,
                ptr::null(),
                0,
            )
        };
        if result < 0 {
            return Err(IO.into());
        }
        // SAFETY: successful NtCreateFile returns a new owned kernel file handle.
        let owned = Owned {
            file: unsafe { File::from_raw_handle(handle) },
            remove: true,
        };
        inspect(&owned.file, true)?;
        Ok(owned)
    }

    // On NTFS the parent directory cannot be renamed while a child is open.
    // Once closed, a path alone no longer proves we own a staged file.
    struct Member {
        name: String,
        identity: FileIdentity,
        sha256: String,
    }

    impl Member {
        fn reopen(&self, root: &Path) -> Result<File, String> {
            let mut file = open_existing(&root.join(&self.name))?.ok_or(CONFLICT)?;
            if inspect(&file, false)? != self.identity || digest(&mut file)? != self.sha256 {
                return Err(CONFLICT.into());
            }
            Ok(file)
        }
    }

    fn verify_group(
        root: &Path,
        members: &[Member],
        cancelled: Option<&AtomicBool>,
    ) -> Result<(), String> {
        let mut locked = Vec::with_capacity(members.len());
        let mut count = 0;
        for entry in std::fs::read_dir(root).map_err(|_| IO)? {
            entry.map_err(|_| IO)?;
            count += 1;
        }
        if count != members.len() {
            return Err(CONFLICT.into());
        }
        for member in members {
            if let Some(flag) = cancelled {
                check_cancel(flag)?;
            }
            locked.push(member.reopen(root)?);
        }
        // Keep all verified handles until the final directory membership check.
        let count = std::fs::read_dir(root)
            .map_err(|_| IO)?
            .try_fold(0usize, |n, entry| entry.map(|_| n + 1))
            .map_err(|_| IO)?;
        if count != locked.len() {
            return Err(CONFLICT.into());
        }
        drop(locked);
        Ok(())
    }

    // NTFS refuses directory renames while a child still has a live handle,
    // even just after a close. Never retry a collision. Keep the directory
    // pinned and re-verify every member before every no-replace attempt.
    fn commit_group(
        folder: &crate::folder::FolderGuard,
        staging: &Path,
        members: &[Member],
        cancelled: &AtomicBool,
        mut publish: impl FnMut() -> std::io::Result<()>,
    ) -> Result<(), String> {
        let mut delays = [10, 25, 50, 100, 200].into_iter();
        loop {
            check_cancel(cancelled)?;
            folder.verify()?;
            verify_group(staging, members, Some(cancelled))?;
            check_cancel(cancelled)?;
            match publish() {
                Ok(()) => return Ok(()),
                Err(error) => {
                    #[cfg(test)]
                    eprintln!("NTFS group publish failed: {error:?}");
                    if matches!(error.raw_os_error(), Some(5 | 32 | 33))
                        && let Some(delay) = delays.next()
                    {
                        std::thread::sleep(std::time::Duration::from_millis(delay));
                        continue;
                    }
                    return Err(rename_error(error));
                }
            }
        }
    }

    #[cfg(test)]
    fn publish_with_hook(
        folder: &crate::folder::FolderGuard,
        files: &[(String, Vec<u8>)],
        group: Option<&str>,
        confirmed: Option<&str>,
        cancelled: &AtomicBool,
        before_commit: impl FnOnce(),
    ) -> Result<Published, String> {
        let names: Vec<_> = files.iter().map(|(name, _)| name.clone()).collect();
        generate(
            folder,
            &names,
            group,
            confirmed,
            cancelled,
            |i| Ok(files[i].1.clone()),
            before_commit,
        )
    }

    pub(super) fn generate(
        folder: &crate::folder::FolderGuard,
        files: &[String],
        group: Option<&str>,
        confirmed: Option<&str>,
        cancelled: &AtomicBool,
        mut render: impl FnMut(usize) -> Result<Vec<u8>, String>,
        before_commit: impl FnOnce(),
    ) -> Result<Published, String> {
        let target = folder.path().join(group.unwrap_or(&files[0]));
        let temporary = format!(".vss-export-{}.tmp", nonce()?);
        if group.is_some() {
            let mut directory = stage_directory(folder, &temporary)?;
            let staging = folder.path().join(&temporary);
            let mut members = Vec::with_capacity(files.len());
            let publication = (|| {
                for (index, filename) in files.iter().enumerate() {
                    check_cancel(cancelled)?;
                    let data = render(index)?;
                    check_cancel(cancelled)?;
                    let mut child = stage_file(&staging.join(filename), &data, cancelled)?;
                    members.push(Member {
                        name: filename.clone(),
                        identity: inspect(&child.file, false)?,
                        sha256: format!("{:x}", Sha256::digest(&data)),
                    });
                    child.remove = false;
                }
                folder.verify()?;
                before_commit();
                commit_group(folder, &staging, &members, cancelled, || {
                    try_rename(&directory.file, &target)
                })
            })();
            if let Err(error) = publication {
                // The directory itself remains pinned by our original handle.
                // Remove only unchanged members by verified handle. Unexpected
                // children or competing replacements are deliberately retained.
                let mut preserved = false;
                for member in &members {
                    match member.reopen(&staging) {
                        Ok(file) => drop(Owned { file, remove: true }),
                        Err(_) => preserved = true,
                    }
                }
                if preserved
                    || std::fs::read_dir(&staging)
                        .map_or(true, |mut entries| entries.next().is_some())
                {
                    return Err(format!("{error} 暂存内容有变动，已保留在 {temporary}。"));
                }
                return Err(error);
            }
            directory.remove = false;
            verify_group(&target, &members, None)
                .map_err(|_| "文件夹已发布，但回读内容有变化。请保留该目录并核对文件。")?;
            return Ok(Published {
                path: target,
                recovery_path: None,
            });
        }
        let data = render(0)?;
        check_cancel(cancelled)?;
        let mut staged = stage_file(&folder.path().join(&temporary), &data, cancelled)?;
        folder.verify()?;
        check_cancel(cancelled)?;
        let Some(expected) = confirmed else {
            before_commit();
            check_cancel(cancelled)?;
            rename(&staged.file, &target)?;
            staged.remove = false;
            return Ok(Published {
                path: target,
                recovery_path: None,
            });
        };
        let mut original = open_existing(&target)?.ok_or(CONFLICT)?;
        if !digest(&mut original)?.eq_ignore_ascii_case(expected) {
            return Err(CONFLICT.into());
        }
        check_cancel(cancelled)?;
        let backup_name = format!(".vss-export-recovery-{}.bak", nonce()?);
        rename(&original, &folder.path().join(&backup_name))?;
        // The original's handle denies writes/delete throughout. A crash leaves
        // this recoverable original intact; we never remove it on failed publish.
        before_commit();
        let publication = check_cancel(cancelled).and_then(|()| rename(&staged.file, &target));
        if let Err(error) = publication {
            if rename(&original, &target).is_err() {
                return Err(format!(
                    "{error} 原文件已保留，请在导出文件夹恢复：{backup_name}"
                ));
            }
            return Err(error);
        }
        staged.remove = false;
        // Retain recovery copy after successful replacement as well: deletion
        // would destroy the only crash recovery evidence of the confirmed original.
        Ok(Published {
            path: target,
            recovery_path: Some(folder.path().join(backup_name)),
        })
    }

    #[cfg(test)]
    mod fault_tests {
        use super::*;
        #[test]
        fn a_sharing_violation_rechecks_content_and_never_retries_a_collision() {
            let dir = tempfile::tempdir().unwrap();
            let folder = crate::folder::FolderGuard::open(dir.path()).unwrap();
            let path = dir.path().join("paper.txt");
            let mut staged = stage_file(&path, b"old", &AtomicBool::new(false)).unwrap();
            let member = Member {
                name: "paper.txt".into(),
                identity: inspect(&staged.file, false).unwrap(),
                sha256: format!("{:x}", Sha256::digest(b"old")),
            };
            staged.remove = false;
            drop(staged);
            let members = [member];
            let cancelled = AtomicBool::new(false);
            let mut attempts = 0;
            let result = commit_group(&folder, dir.path(), &members, &cancelled, || {
                attempts += 1;
                Err(std::io::Error::from_raw_os_error(183))
            });
            assert_eq!(result.unwrap_err(), CONFLICT);
            assert_eq!(attempts, 1);
            let result = commit_group(&folder, dir.path(), &members, &cancelled, || {
                attempts += 1;
                std::fs::write(&path, b"new").unwrap();
                Err(std::io::Error::from_raw_os_error(32))
            });
            assert_eq!(result.unwrap_err(), CONFLICT);
            assert_eq!(attempts, 2);
            assert_eq!(std::fs::read(path).unwrap(), b"new");
        }
        #[test]
        fn a_staged_member_replaced_by_another_writer_survives_cleanup() {
            let dir = tempfile::tempdir().unwrap();
            let folder = crate::folder::FolderGuard::open(dir.path()).unwrap();
            let result = publish_with_hook(
                &folder,
                &[
                    ("one.txt".into(), b"first".to_vec()),
                    ("two.txt".into(), b"second".to_vec()),
                ],
                Some("book"),
                None,
                &AtomicBool::new(false),
                || {
                    let staging = std::fs::read_dir(dir.path())
                        .unwrap()
                        .next()
                        .unwrap()
                        .unwrap()
                        .path();
                    std::fs::write(staging.join("one.txt"), b"changed").unwrap();
                },
            );
            assert!(result.unwrap_err().contains("已保留"));
            assert!(!dir.path().join("book").exists());
            let stage = std::fs::read_dir(dir.path())
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path();
            assert_eq!(std::fs::read(stage.join("one.txt")).unwrap(), b"changed");
            assert!(!stage.join("two.txt").exists());
        }
        #[test]
        fn cancelling_a_closed_group_with_verified_members_cleans_only_that_group() {
            let dir = tempfile::tempdir().unwrap();
            let folder = crate::folder::FolderGuard::open(dir.path()).unwrap();
            let cancelled = AtomicBool::new(false);
            let result = publish_with_hook(
                &folder,
                &[("one.txt".into(), vec![1; 65537])],
                Some("book"),
                None,
                &cancelled,
                || cancelled.store(true, Ordering::Release),
            );
            assert!(result.unwrap_err().contains("取消"));
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        }
        #[test]
        fn failed_second_write_preserves_existing_files_and_discards_only_our_partial() {
            let dir = tempfile::tempdir().unwrap();
            let target = dir.path().join("original.txt");
            std::fs::write(&target, b"old").unwrap();
            for (code, message) in [(112, "空间不足"), (5, "不可写"), (206, "路径过长")]
            {
                let mut writes = 0;
                let path = dir.path().join("isolated.partial");
                let result = stage_with(
                    &path,
                    &vec![8; 131_072],
                    &AtomicBool::new(false),
                    |f, bytes| {
                        writes += 1;
                        if writes == 2 {
                            return Err(std::io::Error::from_raw_os_error(code));
                        }
                        f.write_all(bytes)
                    },
                );
                assert!(result.err().unwrap().contains(message));
                assert_eq!(writes, 2);
                assert!(!path.exists());
                assert_eq!(std::fs::read(&target).unwrap(), b"old");
            }
        }

        #[test]
        fn locked_and_long_unicode_destinations_are_handled_without_overwriting() {
            let temp = tempfile::tempdir().unwrap();
            let mut dir = temp.path().to_path_buf();
            for _ in 0..4 {
                dir.push("路径编号甲".repeat(12));
            }
            std::fs::create_dir_all(&dir).unwrap();
            let folder = crate::folder::FolderGuard::open(&dir).unwrap();
            let path = dir.join("新稿 😀.txt");
            assert!(path.as_os_str().encode_wide().count() > 260);
            let files = [("新稿 😀.txt".to_string(), b"new".to_vec())];
            let cancelled = AtomicBool::new(false);
            std::fs::write(&path, b"locked").unwrap();
            let held = OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&path)
                .unwrap();
            assert!(existing_digest(&folder, &files[0].0).is_err());
            assert!(super::super::publish(&folder, &files, None, None, &cancelled).is_err());
            drop(held);
            assert_eq!(std::fs::read(&path).unwrap(), b"locked");
            let next = [("另一份 😀.txt".to_string(), b"new".to_vec())];
            let r = super::super::publish(&folder, &next, None, None, &cancelled);
            match r {
                Ok(result) => assert_eq!(std::fs::read(result.path).unwrap(), b"new"),
                Err(reason) => {
                    assert!(!dir.join(&next[0].0).exists());
                    assert!(reason.contains("路径") || reason.contains("导出"));
                }
            }
            assert_eq!(std::fs::read(&path).unwrap(), b"locked");
        }

        #[test]
        fn competing_creator_wins_without_being_overwritten() {
            let dir = tempfile::tempdir().unwrap();
            let folder = crate::folder::FolderGuard::open(dir.path()).unwrap();
            let target = dir.path().join("book.txt");
            let result = publish_with_hook(
                &folder,
                &[("book.txt".into(), b"export".to_vec())],
                None,
                None,
                &AtomicBool::new(false),
                || {
                    std::fs::write(&target, b"concurrent creator").unwrap();
                },
            );
            assert!(result.is_err());
            assert_eq!(std::fs::read(&target).unwrap(), b"concurrent creator");
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        }
        #[test]
        fn cancellation_after_original_move_restores_original() {
            let dir = tempfile::tempdir().unwrap();
            let folder = crate::folder::FolderGuard::open(dir.path()).unwrap();
            let target = dir.path().join("book.txt");
            std::fs::write(&target, b"original").unwrap();
            let hash = existing_digest(&folder, "book.txt").unwrap().unwrap();
            let cancelled = AtomicBool::new(false);
            assert!(
                publish_with_hook(
                    &folder,
                    &[("book.txt".into(), b"export".to_vec())],
                    None,
                    Some(&hash),
                    &cancelled,
                    || {
                        cancelled.store(true, Ordering::Release);
                    }
                )
                .is_err()
            );
            assert_eq!(std::fs::read(&target).unwrap(), b"original");
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        }
        #[test]
        fn replacement_race_preserves_both_competitor_and_original() {
            let dir = tempfile::tempdir().unwrap();
            let folder = crate::folder::FolderGuard::open(dir.path()).unwrap();
            let target = dir.path().join("book.txt");
            std::fs::write(&target, b"original").unwrap();
            let hash = existing_digest(&folder, "book.txt").unwrap().unwrap();
            let error = publish_with_hook(
                &folder,
                &[("book.txt".into(), b"export".to_vec())],
                None,
                Some(&hash),
                &AtomicBool::new(false),
                || {
                    std::fs::write(&target, b"competitor").unwrap();
                },
            )
            .unwrap_err();
            assert!(error.contains(".vss-export-recovery-"));
            assert_eq!(std::fs::read(&target).unwrap(), b"competitor");
            let recovery = std::fs::read_dir(dir.path())
                .unwrap()
                .map(Result::unwrap)
                .find(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .starts_with(".vss-export-recovery-")
                })
                .unwrap();
            assert_eq!(std::fs::read(recovery.path()).unwrap(), b"original");
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
        }
        #[test]
        fn cancelled_staged_file_cleans_only_owned_handle() {
            let dir = tempfile::tempdir().unwrap();
            let untouched = dir.path().join("foreign");
            std::fs::write(&untouched, b"untouched").unwrap();
            assert!(
                stage_file(
                    &dir.path().join("stage"),
                    b"payload",
                    &AtomicBool::new(true)
                )
                .is_err()
            );
            assert_eq!(std::fs::read(&untouched).unwrap(), b"untouched");
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_windows_components() {
        for bad in [
            "",
            ".",
            "..",
            "../a",
            "a\\b",
            "a:b",
            "a.",
            "a ",
            "NUL.txt",
            "COM1",
            "LPT².txt",
            "CONIN$",
        ] {
            assert!(name(bad).is_err(), "{bad}");
        }
        for good in ["小说.txt", "第 01 章.md", "comparison.txt"] {
            assert!(name(good).is_ok(), "{good}");
        }
    }
    #[cfg(windows)]
    mod windows {
        use super::*;
        fn data() -> Vec<(String, Vec<u8>)> {
            vec![("作品.txt".into(), b"new contents".to_vec())]
        }
        #[test]
        fn verbatim_publishes_exact_bytes_and_keeps_backup_on_empty_replacement() {
            use crate::export::{Manuscript, Section, filenames, tests::verbatim_options, text};
            let dir = tempfile::tempdir().unwrap();
            let folder = crate::folder::FolderGuard::open(dir.path()).unwrap();
            let options = verbatim_options();
            let write = |parts: [&str; 3], replace: Option<&str>| {
                let book = Manuscript {
                    title: "合成稿",
                    chapters: parts
                        .map(|text| Section {
                            title: "同名",
                            text,
                        })
                        .into(),
                };
                let (group, names) = filenames(&book, &options);
                publish_rendered(
                    &folder,
                    &names,
                    group.as_deref(),
                    replace,
                    &AtomicBool::new(false),
                    |_| text::render(&book, &options),
                )
                .unwrap()
            };
            let first = write(["  舟𠮷\r", "", "\n岸\t  "], None);
            let expected = "  舟𠮷\r\n岸\t  ".as_bytes();
            assert_eq!(std::fs::read(&first.path).unwrap(), expected);
            let digest = existing_digest(&folder, "合成稿.txt").unwrap().unwrap();
            let empty = write(["", "", ""], Some(&digest));
            assert_eq!(empty.path, first.path);
            assert!(std::fs::read(empty.path).unwrap().is_empty());
            assert_eq!(
                std::fs::read(empty.recovery_path.unwrap()).unwrap(),
                expected
            );
        }
        #[test]
        fn no_clobber_and_stale_confirmation_preserve_original() {
            let dir = tempfile::tempdir().unwrap();
            let folder = crate::folder::FolderGuard::open(dir.path()).unwrap();
            std::fs::write(dir.path().join("作品.txt"), b"old").unwrap();
            let digest = existing_digest(&folder, "作品.txt").unwrap().unwrap();
            assert!(publish(&folder, &data(), None, None, &AtomicBool::new(false)).is_err());
            std::fs::write(dir.path().join("作品.txt"), b"changed").unwrap();
            assert!(
                publish(
                    &folder,
                    &data(),
                    None,
                    Some(&digest),
                    &AtomicBool::new(false)
                )
                .is_err()
            );
            assert_eq!(
                std::fs::read(dir.path().join("作品.txt")).unwrap(),
                b"changed"
            );
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        }
        #[test]
        fn replacement_preserves_recovery_copy() {
            let dir = tempfile::tempdir().unwrap();
            let folder = crate::folder::FolderGuard::open(dir.path()).unwrap();
            std::fs::write(dir.path().join("作品.txt"), b"old").unwrap();
            let digest = existing_digest(&folder, "作品.txt").unwrap().unwrap();
            publish(
                &folder,
                &data(),
                None,
                Some(&digest),
                &AtomicBool::new(false),
            )
            .unwrap();
            assert_eq!(
                std::fs::read(dir.path().join("作品.txt")).unwrap(),
                b"new contents"
            );
            let backup = std::fs::read_dir(dir.path())
                .unwrap()
                .map(Result::unwrap)
                .find(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .starts_with(".vss-export-recovery-")
                })
                .unwrap();
            assert_eq!(std::fs::read(backup.path()).unwrap(), b"old");
        }
        #[test]
        fn cancelled_and_invalid_requests_leave_no_artifacts() {
            let dir = tempfile::tempdir().unwrap();
            let folder = crate::folder::FolderGuard::open(dir.path()).unwrap();
            assert!(publish(&folder, &data(), None, None, &AtomicBool::new(true)).is_err());
            assert!(
                publish(
                    &folder,
                    &[("a.txt".into(), vec![]), ("A.txt".into(), vec![])],
                    Some("书"),
                    None,
                    &AtomicBool::new(false)
                )
                .is_err()
            );
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        }
        #[test]
        fn a_late_render_failure_keeps_the_previous_group_and_leaves_no_partial_output() {
            let dir = tempfile::tempdir().unwrap();
            let folder = crate::folder::FolderGuard::open(dir.path()).unwrap();
            let untouched = dir.path().join("old");
            std::fs::create_dir(&untouched).unwrap();
            std::fs::write(untouched.join("one"), b"previous").unwrap();
            let out = publish_rendered(
                &folder,
                &["a.txt".into(), "b.txt".into()],
                Some("new"),
                None,
                &AtomicBool::new(false),
                |i| {
                    if i == 0 {
                        Ok(vec![3; 120_000])
                    } else {
                        Err("排版中断".into())
                    }
                },
            );
            assert_eq!(out.unwrap_err(), "排版中断");
            assert_eq!(std::fs::read(untouched.join("one")).unwrap(), b"previous");
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        }
        #[test]
        fn group_is_atomic_and_never_merged() {
            let dir = tempfile::tempdir().unwrap();
            let folder = crate::folder::FolderGuard::open(dir.path()).unwrap();
            let files = vec![
                ("甲.txt".into(), b"one".to_vec()),
                ("乙.txt".into(), b"two".to_vec()),
            ];
            publish(&folder, &files, Some("章节"), None, &AtomicBool::new(false)).unwrap();
            assert!(publish(&folder, &files, Some("章节"), None, &AtomicBool::new(false)).is_err());
            assert_eq!(
                std::fs::read(dir.path().join("章节/甲.txt")).unwrap(),
                b"one"
            );
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        }
        #[test]
        fn group_destination_handles_every_utf16_word_alignment_and_surrogate_pairs() {
            let dir = tempfile::tempdir().unwrap();
            let folder = crate::folder::FolderGuard::open(dir.path()).unwrap();
            let files = vec![("岸.txt".into(), b"protected".to_vec())];
            for length in 0..8 {
                let destination = format!("书𠮷{}", "章".repeat(length));
                let published = publish(
                    &folder,
                    &files,
                    Some(&destination),
                    None,
                    &AtomicBool::new(false),
                )
                .unwrap();
                assert_eq!(published.path, dir.path().join(&destination));
                assert_eq!(
                    std::fs::read(published.path.join("岸.txt")).unwrap(),
                    b"protected"
                );
                assert!(
                    publish(
                        &folder,
                        &files,
                        Some(&destination),
                        None,
                        &AtomicBool::new(false)
                    )
                    .is_err()
                );
                assert_eq!(
                    std::fs::read(published.path.join("岸.txt")).unwrap(),
                    b"protected"
                );
            }
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 8);
        }

        #[test]
        fn hardlinks_are_rejected_without_touching_either_name() {
            let dir = tempfile::tempdir().unwrap();
            let folder = crate::folder::FolderGuard::open(dir.path()).unwrap();
            std::fs::write(dir.path().join("original"), b"old").unwrap();
            std::fs::hard_link(dir.path().join("original"), dir.path().join("作品.txt")).unwrap();
            assert!(existing_digest(&folder, "作品.txt").is_err());
            assert_eq!(std::fs::read(dir.path().join("original")).unwrap(), b"old");
        }
    }
}
