use crate::{folder::FolderGuard, ids};
use std::{fs::File, io, io::Write, path::Path};

pub(crate) fn file_stem(title: &str) -> String {
    // Even 100 non-BMP characters leave room for the suffix on NTFS.
    let cleaned: String = title
        .trim()
        .chars()
        .take(100)
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let stem = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if stem.is_empty() {
        return "未命名".into();
    }

    // Windows also recognizes device names before an extension, e.g. CON.txt.
    let base = stem.split('.').next().unwrap_or_default().trim_end();
    let base = base.to_ascii_uppercase();
    let port = base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"));
    if matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) || port.is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
    {
        format!("_{stem}")
    } else {
        stem.to_owned()
    }
}

/// Export the current editor buffer independently of the project database.
pub fn save_copy(folder: &Path, title: &str, text: &str) -> Result<String, String> {
    let guard = FolderGuard::open(folder)?;
    write_copy(&guard, title, &ids::new_id()?, |file| {
        file.write_all(text.as_bytes())
    })
}

#[cfg(windows)]
fn write_copy(
    guard: &FolderGuard,
    title: &str,
    id: &str,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> Result<String, String> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::{
        Foundation::GENERIC_WRITE,
        Storage::FileSystem::{
            DELETE, FILE_DISPOSITION_INFO, FileDispositionInfo, SetFileInformationByHandle,
        },
    };

    let suffix = id.rsplit('-').next().unwrap_or(id);
    let path = guard
        .path()
        .join(format!("{}-{suffix}.txt", file_stem(title)));
    let display = path
        .to_str()
        .ok_or("保存路径含有无效字符，请另选文件夹。")?;

    let pending = guard.path().join(format!(".vss-{id}.partial"));
    guard.verify()?;
    let mut file = File::options()
        .write(true)
        .create_new(true)
        .access_mode(GENERIC_WRITE | DELETE)
        .share_mode(0)
        .open(pending)
        .map_err(|_| "无法新建文本副本，请检查文件夹权限和剩余空间，或另选文件夹。")?;
    let result = write(&mut file)
        .and_then(|()| file.sync_all())
        .map_err(|_| "文本副本写入失败，请保留当前编辑内容，检查磁盘空间后重新另存。")
        .and_then(|()| {
            guard
                .verify()
                .map_err(|_| "无法确认副本位置，请保留当前输入并重新另存。")
        })
        .and_then(|()| {
            publish(&file, &path)
                .map_err(|_| "无法完成另存，未覆盖已有文件。请保留当前输入并重试。")
        });
    if let Err(message) = result {
        // Clean up only our own exclusive handle. Even if deletion fails, the
        // failed write stays a .partial rather than looking like a valid TXT.
        let discard = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: file and the disposition record live through this call.
        let removed = unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileDispositionInfo,
                (&raw const discard).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        };
        if removed == 0 {
            return Err(format!("{message} 目录中可能留有未完成的 .partial 文件。"));
        }
        return Err(message.into());
    }
    Ok(display.to_owned())
}

#[cfg(windows)]
fn publish(file: &File, destination: &Path) -> io::Result<()> {
    use std::{
        mem::offset_of,
        os::windows::{ffi::OsStrExt, io::AsRawHandle},
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_RENAME_INFO, FileRenameInfo, SetFileInformationByHandle,
    };

    let name: Vec<_> = destination.as_os_str().encode_wide().collect();
    if name.len() > 32_767 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let bytes = name.len() * size_of::<u16>();
    let offset = offset_of!(FILE_RENAME_INFO, FileName);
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
fn write_copy(
    _: &FolderGuard,
    _: &str,
    _: &str,
    _: impl FnOnce(&mut File) -> io::Result<()>,
) -> Result<String, String> {
    Err("当前版本仅支持 Windows 本地项目文件夹。".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_one_safe_windows_component() {
        assert_eq!(file_stem(" . . "), "未命名");
        assert_eq!(file_stem(" ../甲\\乙:草稿?\0. "), "_甲_乙_草稿__");
        for title in ["con", "PrN.txt", "NUL .稿", "COM1", "Lpt².txt", "CONOUT$"] {
            assert_eq!(file_stem(title), format!("_{title}"));
        }
        assert_eq!(file_stem("COM10"), "COM10");
        assert_eq!(file_stem(&"🎬".repeat(200)), "🎬".repeat(100));
    }

    #[cfg(windows)]
    #[test]
    fn copies_exact_utf8_without_replacing_previous_copy() {
        let folder = tempfile::tempdir().unwrap();
        let text = "第一行 🎬\n\n末行  \n";
        let first = save_copy(folder.path(), "章/一", text).unwrap();
        let second = save_copy(folder.path(), "章/一", "").unwrap();
        assert_ne!(first, second);
        assert_eq!(Path::new(&first).parent(), Some(folder.path()));
        assert!(first.ends_with(".txt"));
        assert_eq!(std::fs::read(first).unwrap(), text.as_bytes());
        assert!(std::fs::read(second).unwrap().is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn interrupted_write_does_not_publish_a_truncated_copy() {
        let folder = tempfile::tempdir().unwrap();
        let guard = FolderGuard::open(folder.path()).unwrap();
        let mut started = false;
        let result = write_copy(&guard, "渡口", &ids::new_id().unwrap(), |file| {
            file.write_all("第一行".as_bytes())?;
            started = true;
            Err(io::ErrorKind::StorageFull.into())
        });
        assert!(started && result.is_err());
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[cfg(windows)]
    #[test]
    fn publishing_never_replaces_a_colliding_destination() {
        let folder = tempfile::tempdir().unwrap();
        let guard = FolderGuard::open(folder.path()).unwrap();
        let id = "12345678-1234-4abc-a000-0123456789ab";
        let existing = folder.path().join("渡口-0123456789ab.txt");
        let result = write_copy(&guard, "渡口", id, |file| {
            file.write_all("新稿".as_bytes())?;
            std::fs::write(&existing, "旧稿")
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read_to_string(existing).unwrap(), "旧稿");
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
    }
}
