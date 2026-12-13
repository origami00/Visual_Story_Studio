use super::*;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
};

const FORMAT: &str = "vss.development.backup-catalog.v1";
const LIMIT: u64 = 16 * 1024 * 1024;
const INVALID: &str = "本机备份目录登记无效或已变化，请重新选择目录。";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Directory {
    pub path: PathBuf,
    identity: (u32, u32, u32),
}
impl Directory {
    pub fn capture(folder: &FolderGuard) -> Result<Self, String> {
        folder.verify()?;
        let (_, identity) = checked(folder.path(), true)?;
        Ok(Self {
            path: folder.path().to_owned(),
            identity,
        })
    }
    pub fn open(&self) -> Result<FolderGuard, String> {
        let folder = FolderGuard::open(&self.path)?;
        if checked(&self.path, true)?.1 != self.identity {
            return Err(INVALID.into());
        }
        Ok(folder)
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Record {
    pub report: Report,
    pub directory: Directory,
    pub verification: Verification,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Catalog {
    format: String,
    project_id: String,
    actor: String,
    generation: u64,
    pub enabled: bool,
    pub interval_minutes: u32,
    pub directory: Option<Directory>,
    pub entries: Vec<Record>,
    pub last_attempt_ms: i64,
    pub last_error: Option<String>,
}
impl Catalog {
    pub fn settings(&self) -> Settings {
        Settings {
            enabled: self.enabled,
            interval_minutes: self.interval_minutes,
            folder: self
                .directory
                .as_ref()
                .map(|d| d.path.to_string_lossy().into_owned()),
        }
    }
    pub fn put(&mut self, report: Report, directory: Directory) -> Result<(), String> {
        if report.project_id != self.project_id {
            return Err(INVALID.into());
        }
        if let Some(existing) = self.entries.iter_mut().find(|r| r.report.id == report.id) {
            // The same backup ID cannot silently migrate to a different directory.
            if existing.directory.path != directory.path
                || existing.directory.identity != directory.identity
                || existing.report.manifest_sha256.is_some()
                    && existing.report.manifest_sha256 != report.manifest_sha256
            {
                return Err(INVALID.into());
            }
            *existing = Record {
                report,
                directory,
                verification: Verification::Verified,
            };
        } else {
            if self.entries.len() >= 10_000 {
                return Err("备份清单已达上限，请保留备份并联系维护。".into());
            }
            self.entries.push(Record {
                report,
                directory,
                verification: Verification::Verified,
            });
        }
        self.last_error = None;
        Ok(())
    }
    pub fn entry(&self, id: &str) -> Result<&Record, String> {
        if !ids::valid_id(id) {
            return Err(INVALID.into());
        }
        self.entries
            .iter()
            .find(|r| r.report.id == id)
            .ok_or_else(|| "此备份未登记在当前项目的本机清单中。".into())
    }
}

pub(super) fn load(profile: &Path, project_id: &str) -> Result<Catalog, String> {
    let binding = crate::binding::Binding::read(profile, project_id)?;
    let prefix = format!("{project_id}.dev-backups-");
    let mut latest: Option<(u64, PathBuf)> = None;
    for entry in fs::read_dir(profile).map_err(|_| INVALID)? {
        let entry = entry.map_err(|_| INVALID)?;
        let filename = entry.file_name();
        let Some(serial) = filename
            .to_str()
            .and_then(|n| n.strip_prefix(&prefix))
            .and_then(|n| n.strip_suffix(".json"))
        else {
            continue;
        };
        if serial.len() != 20 || !serial.bytes().all(|c| c.is_ascii_digit()) {
            return Err(INVALID.into());
        }
        let generation: u64 = serial.parse().map_err(|_| INVALID)?;
        if latest
            .as_ref()
            .is_none_or(|(previous, _)| generation > *previous)
        {
            latest = Some((generation, entry.path()));
        }
    }
    let Some((generation, path)) = latest else {
        return Ok(Catalog {
            format: FORMAT.into(),
            project_id: project_id.into(),
            actor: binding.actor,
            generation: 0,
            enabled: false,
            interval_minutes: 30,
            directory: None,
            entries: vec![],
            last_attempt_ms: 0,
            last_error: None,
        });
    };
    let (file, _) = checked(&path, false)?;
    let mut bytes = Vec::new();
    file.take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() as u64 > LIMIT {
        return Err(INVALID.into());
    }
    let catalog: Catalog = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    if catalog.format != FORMAT
        || catalog.project_id != project_id
        || catalog.actor != binding.actor
        || catalog.generation != generation
        || !(5..=1440).contains(&catalog.interval_minutes)
        || catalog.enabled && catalog.directory.is_none()
        || catalog.entries.len() > 10_000
    {
        return Err(INVALID.into());
    }
    let mut ids_seen = std::collections::BTreeSet::new();
    for entry in &catalog.entries {
        if entry.report.project_id != project_id
            || !ids::valid_id(&entry.report.id)
            || !entry.directory.path.is_absolute()
            || entry.report.path != entry.directory.path
            || entry.report.manifest_sha256.as_ref().is_some_and(|digest| {
                digest.len() != 64
                    || !digest
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            })
            || !ids_seen.insert(&entry.report.id)
        {
            return Err(INVALID.into());
        }
    }
    if catalog
        .directory
        .as_ref()
        .is_some_and(|d| !d.path.is_absolute())
    {
        return Err(INVALID.into());
    }
    Ok(catalog)
}

pub(super) fn save(profile: &FolderGuard, catalog: &mut Catalog) -> Result<(), String> {
    profile.verify()?;
    let binding = crate::binding::Binding::read(profile.path(), &catalog.project_id)?;
    if binding.actor != catalog.actor {
        return Err(INVALID.into());
    }
    let next = catalog.generation.checked_add(1).ok_or(INVALID)?;
    let mut snapshot = catalog.clone();
    snapshot.generation = next;
    let bytes = serde_json::to_vec(&snapshot).map_err(|_| INVALID)?;
    if bytes.len() as u64 > LIMIT {
        return Err(INVALID.into());
    }
    let temporary = profile
        .path()
        .join(format!(".vss-backup-catalog-{}.pending", ids::new_id()?));
    let destination = profile.path().join(format!(
        "{}.dev-backups-{next:020}.json",
        catalog.project_id
    ));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0).access_mode(0x40010000);
    }
    let mut file = options.open(&temporary).map_err(|_| "无法保存备份设置。")?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|_| "无法保存备份设置；未完成记录已保留。")?;
    // Publish the exact still-owned file, with a native no-clobber rename.
    // A competing generation causes failure instead of lost settings.
    #[cfg(windows)]
    {
        publish_record(&file, &destination)?;
    }
    #[cfg(not(windows))]
    {
        let _ = destination;
        return Err(INVALID.into());
    }
    catalog.generation = next;
    Ok(())
}

#[cfg(windows)]
fn publish_record(file: &File, destination: &Path) -> Result<(), String> {
    use std::{
        ffi::c_void,
        mem,
        os::windows::{ffi::OsStrExt, io::AsRawHandle},
        ptr,
    };
    use windows_sys::Win32::Storage::FileSystem::SetFileInformationByHandle;
    #[repr(C)]
    struct Rename {
        replace: u32,
        root: *mut c_void,
        length: u32,
        filename: [u16; 1],
    }
    let wide: Vec<u16> = destination.as_os_str().encode_wide().collect();
    let offset = mem::offset_of!(Rename, filename);
    let length = offset + wide.len() * 2;
    let mut buffer = vec![0usize; length.div_ceil(mem::size_of::<usize>())];
    let header = buffer.as_mut_ptr().cast::<Rename>();
    // SAFETY: word-aligned buffer has room for the header and UTF-16 name.
    unsafe {
        (*header).length = (wide.len() * 2) as u32;
        ptr::copy_nonoverlapping(
            wide.as_ptr(),
            buffer.as_mut_ptr().cast::<u8>().add(offset).cast(),
            wide.len(),
        );
        if SetFileInformationByHandle(
            file.as_raw_handle(),
            3,
            buffer.as_ptr().cast(),
            length as u32,
        ) == 0
        {
            return Err("备份设置发生并发变化，未覆盖原记录。".into());
        }
    }
    Ok(())
}

#[cfg(windows)]
fn checked(path: &Path, directory: bool) -> Result<(File, (u32, u32, u32)), String> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::*;
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | if directory { FILE_SHARE_WRITE } else { 0 })
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| INVALID)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns the handle and output storage is live for the call.
    if unsafe {
        GetFileType(file.as_raw_handle()) != FILE_TYPE_DISK
            || GetFileInformationByHandle(file.as_raw_handle(), &mut info) == 0
    } || info.dwFileAttributes
        & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_DEVICE)
        != 0
        || (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0) != directory
        || !directory && info.nNumberOfLinks != 1
    {
        return Err(INVALID.into());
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
fn checked(_: &Path, _: bool) -> Result<(File, (u32, u32, u32)), String> {
    Err(INVALID.into())
}
