use super::{CHANGED, Input, Physical, UNAVAILABLE, media};
use crate::{
    folder::{FolderGuard, verify_regular},
    ids,
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Seek, SeekFrom, Write},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_SHARE_READ, FILE_TYPE_DISK, GetFileInformationByHandle, GetFileType,
    SetFileInformationByHandle,
};

pub(crate) struct Selected {
    pub(super) recovered: bool,
    parent: FolderGuard,
    path: PathBuf,
    file: File,
    pub(crate) name: String,
    pub(crate) size: u64,
}

fn open_file(path: &Path) -> Result<(File, u64), String> {
    verify_regular(path)?;
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| UNAVAILABLE)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the File owns the handle, and info remains writable.
    let regular = unsafe {
        GetFileType(file.as_raw_handle()) == FILE_TYPE_DISK
            && GetFileInformationByHandle(file.as_raw_handle(), &mut info) != 0
    };
    if !regular
        || info.nNumberOfLinks != 1
        || info.dwFileAttributes
            & (FILE_ATTRIBUTE_DIRECTORY
                | FILE_ATTRIBUTE_REPARSE_POINT
                | FILE_ATTRIBUTE_DEVICE
                | FILE_ATTRIBUTE_OFFLINE)
            != 0
    {
        return Err(UNAVAILABLE.into());
    }
    verify_regular(path)?;
    Ok((
        file,
        u64::from(info.nFileSizeHigh) << 32 | u64::from(info.nFileSizeLow),
    ))
}

impl Selected {
    pub(crate) fn open(path: PathBuf) -> Result<Self, String> {
        let parent = FolderGuard::open(path.parent().ok_or(UNAVAILABLE)?)?;
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|s| {
                !s.trim().is_empty() && s.chars().count() <= 256 && !s.chars().any(char::is_control)
            })
            .ok_or(UNAVAILABLE)?
            .to_owned();
        let (file, size) = open_file(&path)?;
        if size > super::MAX_BYTES {
            return Err(UNAVAILABLE.into());
        }
        Ok(Self {
            recovered: false,
            parent,
            path,
            file,
            name,
            size,
        })
    }

    fn reader(&self) -> Result<File, String> {
        self.parent.verify()?;
        verify_regular(&self.path)?;
        let mut file = self.file.try_clone().map_err(|_| CHANGED)?;
        file.seek(SeekFrom::Start(0)).map_err(|_| CHANGED)?;
        Ok(file)
    }

    pub(super) fn inspect(&self) -> Result<Input, String> {
        let file = self.reader()?;
        let (size, sha256, prefix) = stream(file, None, media::PREFIX_LIMIT)?;
        if size != self.size {
            return Err(CHANGED.into());
        }
        let media = media::identify(&prefix);
        Ok(Input {
            recovered: self.recovered,
            name: self.name.clone(),
            size,
            sha256,
            media,
            dimensions: media::dimensions(media.mime, &prefix),
        })
    }

    pub(super) fn copy_to(&self, root: &FolderGuard, physical: &Physical) -> Result<(), String> {
        let (parent, path) = asset_destination(root, physical)?;
        let data = FolderGuard::open(&root.path().join("data"))?;
        parent.require_creation_access()?;
        data.require_creation_access()?;
        match fs::symlink_metadata(&path) {
            Ok(_) => return verify(root, physical),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(_) => return Err(UNAVAILABLE.into()),
        }
        let stage = data
            .path()
            .join(format!(".vss-asset-{}.pending", ids::new_id()?));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .access_mode(0x4001_0000)
            .open(stage)
            .map_err(|_| UNAVAILABLE)?;
        let staged = (|| {
            let (size, hash, _) = stream(self.reader()?, Some(&mut file), 0)?;
            require_match(physical, size, &hash)?;
            file.sync_all().map_err(|_| UNAVAILABLE)?;
            parent.verify()?;
            data.verify()?;
            self.parent.verify()?;
            Ok::<_, String>(())
        })();
        let published = staged.and_then(|()| rename_owned(&file, &path));
        if let Err(reason) = published {
            // Cleanup targets the owned stage handle. A concurrently created
            // destination may satisfy this import only if all its bytes match.
            let delete: u8 = 1;
            // SAFETY: the live stage handle has DELETE access and remains exclusive.
            unsafe {
                SetFileInformationByHandle(
                    file.as_raw_handle(),
                    4,
                    (&delete as *const u8).cast(),
                    1,
                );
            }
            drop(file);
            if path.try_exists().unwrap_or(false) {
                return verify(root, physical);
            }
            return Err(reason);
        }
        drop(file);
        Ok(())
    }

    pub(super) fn restore_to(
        &self,
        root: &FolderGuard,
        physical: &Physical,
    ) -> Result<AssetPin, String> {
        use super::restore::{SOURCE_MISMATCH, TARGET_OCCUPIED};
        if self.recovered || Some(self.size) != u64::try_from(physical.size).ok() {
            return Err(SOURCE_MISMATCH.into());
        }
        let (size, hash, _) = stream(self.reader()?, None, 0)?;
        require_match(physical, size, &hash).map_err(|_| SOURCE_MISMATCH)?;
        match verify_pinned(root, physical) {
            Ok(pin) => return Ok(pin),
            Err(reason) if reason == CHANGED => return Err(TARGET_OCCUPIED.into()),
            Err(reason) if reason == super::MISSING => {}
            Err(reason) => return Err(reason),
        }
        self.copy_to(root, physical).map_err(|reason| {
            if reason == CHANGED {
                TARGET_OCCUPIED.into()
            } else {
                reason
            }
        })?;
        verify_pinned(root, physical)
    }
}

fn asset_destination(
    root: &FolderGuard,
    physical: &Physical,
) -> Result<(FolderGuard, PathBuf), String> {
    use vss_migration_runner::windows_host::asset_path_components;
    let components = asset_path_components(&physical.relative).map_err(|_| UNAVAILABLE)?;
    let (file, ancestors) = components.split_last().ok_or(UNAVAILABLE)?;
    let mut parent = FolderGuard::open(root.path())?;
    root.verify()?;
    for part in std::iter::once(&"assets").chain(ancestors) {
        let path = parent.path().join(part);
        if fs::symlink_metadata(&path).is_err_and(|error| error.kind() == ErrorKind::NotFound) {
            parent.require_creation_access()?;
            match fs::create_dir(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(_) => return Err(UNAVAILABLE.into()),
            }
        }
        parent = FolderGuard::open(&path)?;
    }
    let path = parent.path().join(file);
    Ok((parent, path))
}

fn require_match(physical: &Physical, size: u64, hash: &str) -> Result<(), String> {
    if Some(size) == u64::try_from(physical.size).ok() && hash == physical.sha256 {
        Ok(())
    } else {
        Err(CHANGED.into())
    }
}

fn stream(
    mut file: File,
    mut output: Option<&mut File>,
    prefix_limit: usize,
) -> Result<(u64, String, Vec<u8>), String> {
    let mut bytes = 0u64;
    let mut hash = Sha256::new();
    let mut prefix = Vec::new();
    let mut buffer = [0u8; 65536];
    loop {
        let length = file.read(&mut buffer).map_err(|_| CHANGED)?;
        if length == 0 {
            break;
        }
        bytes = bytes
            .checked_add(length as u64)
            .filter(|bytes| *bytes <= super::MAX_BYTES)
            .ok_or(UNAVAILABLE)?;
        hash.update(&buffer[..length]);
        let remaining = prefix_limit.saturating_sub(prefix.len());
        prefix.extend_from_slice(&buffer[..remaining.min(length)]);
        if let Some(file) = output.as_mut() {
            file.write_all(&buffer[..length]).map_err(|_| UNAVAILABLE)?;
        }
    }
    Ok((bytes, format!("{:x}", hash.finalize()), prefix))
}

fn recorded(root: &FolderGuard, physical: &Physical) -> Result<(File, FolderGuard), String> {
    use vss_migration_runner::windows_host::asset_path_components;
    root.verify()?;
    let components = asset_path_components(&physical.relative).map_err(|_| UNAVAILABLE)?;
    let path = components
        .iter()
        .fold(root.path().join("assets"), |path, name| path.join(name));
    let mut ancestor = root.path().to_owned();
    let mut guards = Vec::new();
    for part in std::iter::once(&"assets").chain(components[..components.len() - 1].iter()) {
        ancestor.push(part);
        match fs::symlink_metadata(&ancestor) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Err(super::MISSING.into()),
            Err(_) => return Err(UNAVAILABLE.into()),
            Ok(_) => {}
        }
        guards.push(FolderGuard::open(&ancestor)?);
    }
    let parent = guards.pop().ok_or(UNAVAILABLE)?;
    if fs::symlink_metadata(&path).is_err_and(|e| e.kind() == ErrorKind::NotFound) {
        return Err(super::MISSING.into());
    }
    let (file, size) = open_file(&path)?;
    if Some(size) != u64::try_from(physical.size).ok() {
        return Err(CHANGED.into());
    }
    Ok((file, parent))
}

/// Keep both the checked file and its ancestor chain fixed through a domain commit.
pub(crate) struct AssetPin {
    _file: File,
    _parent: FolderGuard,
}

pub(super) struct ImageRead {
    pub(super) pin: AssetPin,
    pub(super) bytes: Vec<u8>,
    pub(super) width: u32,
    pub(super) height: u32,
}

pub(super) fn verify_pinned(root: &FolderGuard, physical: &Physical) -> Result<AssetPin, String> {
    let (file, parent) = recorded(root, physical)?;
    let (size, hash, _) = stream(file.try_clone().map_err(|_| UNAVAILABLE)?, None, 0)?;
    require_match(physical, size, &hash)?;
    parent.verify()?;
    root.verify()?;
    Ok(AssetPin {
        _file: file,
        _parent: parent,
    })
}

pub(super) fn verify(root: &FolderGuard, physical: &Physical) -> Result<(), String> {
    verify_pinned(root, physical).map(drop)
}

pub(super) fn verify_presence(root: &FolderGuard, physical: &Physical) -> Result<(), String> {
    let (_file, parent) = recorded(root, physical)?;
    parent.verify()?;
    root.verify()
}

pub(super) fn preview_bytes(
    root: &FolderGuard,
    physical: &Physical,
    limit: usize,
) -> Result<(AssetPin, Vec<u8>), String> {
    if !(1..=limit as i64).contains(&physical.size) {
        return Err(super::PREVIEW_INVALID.into());
    }
    let (file, parent) = recorded(root, physical)?;
    let (size, hash, bytes) = stream(file.try_clone().map_err(|_| UNAVAILABLE)?, None, limit)?;
    require_match(physical, size, &hash)?;
    parent.verify()?;
    root.verify()?;
    Ok((
        AssetPin {
            _file: file,
            _parent: parent,
        },
        bytes,
    ))
}

pub(super) fn image(root: &FolderGuard, physical: &Physical) -> Result<ImageRead, String> {
    if physical.kind != "image" {
        return Err(super::PREVIEW_INVALID.into());
    }
    let (pin, bytes) = preview_bytes(root, physical, media::MAX_PREVIEW)?;
    if media::identify(&bytes).mime != physical.mime || !media::static_image(&physical.mime, &bytes)
    {
        return Err(super::PREVIEW_INVALID.into());
    }
    let (width, height) =
        media::dimensions(&physical.mime, &bytes).ok_or(super::PREVIEW_INVALID)?;
    Ok(ImageRead {
        pin,
        bytes,
        width,
        height,
    })
}

pub(super) fn copy_attachment(
    root: &FolderGuard,
    physical: &Physical,
    destination: &FolderGuard,
    name: &str,
) -> Result<(), String> {
    use windows_sys::Win32::Foundation::GENERIC_WRITE;
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_DISPOSITION_INFO, FileDispositionInfo,
    };
    let (source, parent) = recorded(root, physical)?;
    destination.verify()?;
    destination.require_creation_access()?;
    let target = destination.path().join(name);
    if fs::symlink_metadata(&target).is_ok() {
        return Err("ASSET_COPY_EXISTS".into());
    }
    let stage = destination
        .path()
        .join(format!(".vss-copy-{}.pending", ids::new_id()?));
    let mut output = OpenOptions::new()
        .create_new(true)
        .write(true)
        .access_mode(GENERIC_WRITE | DELETE)
        .share_mode(0)
        .open(stage)
        .map_err(|_| UNAVAILABLE)?;
    let result = (|| {
        let (size, hash, _) = stream(
            source.try_clone().map_err(|_| UNAVAILABLE)?,
            Some(&mut output),
            0,
        )?;
        require_match(physical, size, &hash)?;
        output.sync_all().map_err(|_| UNAVAILABLE)?;
        parent.verify()?;
        root.verify()?;
        destination.verify()?;
        rename_owned(&output, &target).map_err(|reason| {
            if fs::symlink_metadata(&target).is_ok() {
                "ASSET_COPY_EXISTS".into()
            } else {
                reason
            }
        })
    })();
    if result.is_err() {
        let cleanup = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: output is our exclusively opened stage and was never published.
        unsafe {
            SetFileInformationByHandle(
                output.as_raw_handle(),
                FileDispositionInfo,
                (&raw const cleanup).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            );
        }
    }
    result
}

fn rename_owned(file: &File, destination: &Path) -> Result<(), String> {
    crate::folder::rename_new(file, destination).map_err(|_| UNAVAILABLE.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picked_source_is_pinned_and_duplicate_deposit_never_overwrites() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("合成项目");
        fs::create_dir_all(root.join("data")).unwrap();
        let source = temp.path().join("合成原件.bin");
        fs::write(&source, b"original bytes").unwrap();
        let selected = Selected::open(source.clone()).unwrap();
        assert!(fs::write(&source, b"replace").is_err());
        let input = selected.inspect().unwrap();
        let id = ids::new_id().unwrap();
        let physical = Physical {
            relative: format!("assets/{id}.bin"),
            id,
            kind: input.media.kind.into(),
            mime: input.media.mime.into(),
            size: input.size as i64,
            sha256: input.sha256,
        };
        let root = FolderGuard::open(&root).unwrap();
        selected.copy_to(&root, &physical).unwrap();
        selected.copy_to(&root, &physical).unwrap();
        assert_eq!(
            fs::read(root.path().join(&physical.relative)).unwrap(),
            b"original bytes"
        );
        fs::write(root.path().join(&physical.relative), b"changed bytes!").unwrap();
        assert_eq!(selected.copy_to(&root, &physical).unwrap_err(), CHANGED);
        assert_eq!(
            fs::read(root.path().join(&physical.relative)).unwrap(),
            b"changed bytes!"
        );
        assert_eq!(fs::read(source).unwrap(), b"original bytes");
    }

    #[test]
    fn native_selection_refuses_hard_links() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("plain.bin");
        let alias = temp.path().join("aliased.bin");
        fs::write(&file, b"isolated").unwrap();
        fs::hard_link(&file, &alias).unwrap();
        assert!(Selected::open(alias).is_err());
        assert_eq!(fs::read(file).unwrap(), b"isolated");
    }

    #[test]
    fn exact_restore_recreates_nested_legacy_path_without_replacing_a_file() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("合成项目");
        fs::create_dir_all(root.join("data")).unwrap();
        let original = temp.path().join("原件.bin");
        let wrong = temp.path().join("同大小异内容.bin");
        fs::write(&original, b"original").unwrap();
        fs::write(&wrong, b"modified").unwrap();
        let selected = Selected::open(original).unwrap();
        let other = Selected::open(wrong).unwrap();
        let physical = Physical {
            id: ids::new_id().unwrap(),
            relative: "assets/legacy/海岸.bin".into(),
            kind: "attachment".into(),
            mime: "application/octet-stream".into(),
            size: 8,
            sha256: format!("{:x}", Sha256::digest(b"original")),
        };
        let destination = root.join(&physical.relative);
        let root = FolderGuard::open(&root).unwrap();
        assert_eq!(
            other.restore_to(&root, &physical).err().unwrap(),
            super::super::restore::SOURCE_MISMATCH,
        );
        assert!(!root.path().join("assets").exists());
        drop(selected.restore_to(&root, &physical).unwrap());
        assert_eq!(fs::read(&destination).unwrap(), b"original");
        fs::write(&destination, b"occupied").unwrap();
        assert_eq!(
            selected.restore_to(&root, &physical).err().unwrap(),
            super::super::restore::TARGET_OCCUPIED,
        );
        assert_eq!(fs::read(&destination).unwrap(), b"occupied");
    }
}
