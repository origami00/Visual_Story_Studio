//! Never accept a path from the renderer. Browsing registrations must work
//! even when the original drive is unavailable.
use crate::{
    binding::Binding,
    bootstrap::development,
    folder::{FolderGuard, verify_regular},
    ids,
    project::Summary,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read},
    path::Path,
    time::{Duration, Instant, UNIX_EPOCH},
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Registry {
    projects: Vec<Summary>,
    invalid_count: usize,
}

pub(crate) fn registered(profile: &Path) -> Result<Registry, String> {
    const UNAVAILABLE: &str = "无法读取本机项目登记，请检查开发环境的访问权限。";
    let guard = FolderGuard::open(profile)?;
    let mut projects = Vec::new();
    let mut invalid_count = 0;
    for (index, entry) in fs::read_dir(profile).map_err(|_| UNAVAILABLE)?.enumerate() {
        // Do not silently truncate the project center to a list of recent items.
        if index >= 65_536 {
            return Err("本机登记目录条目过多，无法显示完整清单。".into());
        }
        let entry = entry.map_err(|_| UNAVAILABLE)?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some(id) = name.strip_suffix(".dev-project.json") else {
            continue;
        };
        let Ok(binding) = Binding::read(profile, id) else {
            invalid_count += 1;
            continue;
        };
        let created = entry
            .metadata()
            .and_then(|m| m.created())
            .unwrap_or(UNIX_EPOCH);
        projects.push((created, Summary::from(&binding)));
    }
    guard.verify()?;
    projects.sort_unstable_by(|(a, left), (b, right)| b.cmp(a).then(right.id.cmp(&left.id)));
    Ok(Registry {
        projects: projects.into_iter().map(|(_, project)| project).collect(),
        invalid_count,
    })
}

#[derive(Serialize, Clone, Copy, Debug, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Status {
    Ok,
    Partial,
    Missing,
    Inaccessible,
    IdentityMismatch,
    InvalidPackage,
    VerificationFailed,
}

impl Status {
    fn message(self) -> &'static str {
        match self {
            Self::Ok => "开发项目校验通过。统计为普通文件的逻辑大小，含数据库及项目目录内的备份。",
            Self::Partial => {
                "开发项目校验通过。部分条目无法安全统计或已达到扫描上限，容量仅含已统计文件。"
            }
            Self::Missing => "登记的项目目录已找不到。请确认原磁盘和目录仍在原位置。",
            Self::Inaccessible => {
                "项目位置不可访问或正在使用。请检查本机磁盘、权限和其他写作窗口。"
            }
            Self::IdentityMismatch => {
                "项目目录或数据库与本机登记不符，已停止检查。请保留原目录和登记。"
            }
            Self::InvalidPackage => {
                "项目标识缺失、异常或不属于此开发项目。请保留原目录，勿重新初始化。"
            }
            Self::VerificationFailed => {
                "数据库校验未通过或迁移锁异常。请保留完整项目、日志和备份，关闭其他写作窗口后重试。"
            }
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Report {
    project_id: String,
    status: Status,
    message: &'static str,
    schema_version: Option<i64>,
    total_bytes: Option<u64>,
    database_bytes: Option<u64>,
    file_count: Option<u32>,
    skipped_count: Option<u32>,
    truncated: bool,
}

pub(crate) fn diagnose(profile: &Path, id: &str) -> Result<Report, String> {
    if !ids::valid_id(id) {
        return Err("请选择有效的本机项目登记。".into());
    }
    let binding = Binding::read(profile, id)?;
    let (status, version, stats) = match inspect(profile, &binding) {
        Ok((version, stats)) => {
            let status = if stats.skipped != 0 || stats.truncated {
                Status::Partial
            } else {
                Status::Ok
            };
            (status, Some(version), Some(stats))
        }
        Err(status) => (status, None, None),
    };
    let stats = stats.as_ref();
    Ok(Report {
        project_id: id.to_owned(),
        status,
        message: status.message(),
        schema_version: version,
        total_bytes: stats.map(|s| s.bytes),
        database_bytes: stats.map(|s| s.database_bytes),
        file_count: stats.map(|s| s.files),
        skipped_count: stats.map(|s| s.skipped),
        truncated: stats.is_some_and(|s| s.truncated),
    })
}

fn unavailable(path: &Path) -> Status {
    use std::path::{Component, Prefix};
    // A shorter prefix must never legitimize a rejected device or relative path.
    if !path.is_absolute()
        || !matches!(path.components().next(), Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        || path
            .as_os_str()
            .as_encoded_bytes()
            .split(|c| br"\/".contains(c))
            .any(|part| part == b"." || part == b"..")
    {
        return Status::Inaccessible;
    }
    // Walk upwards using the normal native checks. Inspect only the immediate
    // child of the nearest pinned parent. An existing child is never followed.
    for child in path.ancestors() {
        let (Some(parent), Some(name)) = (child.parent(), child.file_name()) else {
            break;
        };
        let name = name.as_encoded_bytes();
        if name.ends_with(b".")
            || name.ends_with(b" ")
            || name.iter().any(|c| *c < 32 || b"\"*/:<>?\\|".contains(c))
        {
            break;
        }
        if let Ok(_pin) = FolderGuard::open(parent) {
            if fs::symlink_metadata(child).is_err_and(|e| e.kind() == ErrorKind::NotFound) {
                return Status::Missing;
            }
            break;
        }
    }
    Status::Inaccessible
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Descriptor {
    format: String,
    version: u32,
    project_id: String,
}

fn pin(path: &Path, share_write: bool, invalid: Status) -> Result<File, Status> {
    verify_regular(path).map_err(|_| invalid)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        options
            .share_mode(FILE_SHARE_READ | if share_write { FILE_SHARE_WRITE } else { 0 })
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path).map_err(|_| Status::Inaccessible)?;
    verify_regular(path).map_err(|_| invalid)?;
    Ok(file)
}

fn inspect(profile: &Path, binding: &Binding) -> Result<(i64, Scan), Status> {
    use Status::{IdentityMismatch, InvalidPackage, VerificationFailed};
    let directory = FolderGuard::open(&binding.path).map_err(|_| unavailable(&binding.path))?;
    let root = directory.path();
    let data = FolderGuard::open(&root.join("data")).map_err(|_| IdentityMismatch)?;
    let database = data.path().join("project.sqlite3");
    binding
        .verify(root, &database)
        .map_err(|_| IdentityMismatch)?;

    // Keep the original identities pinned across verification and sizing.
    // Deny new writers, except on the existing lock used by the verifier.
    let db = pin(&database, false, IdentityMismatch)?;
    binding
        .verify(root, &database)
        .map_err(|_| IdentityMismatch)?;
    for marker in ["project.vss.json", "project.vss"] {
        if !fs::symlink_metadata(root.join(marker)).is_err_and(|e| e.kind() == ErrorKind::NotFound)
        {
            return Err(InvalidPackage);
        }
    }
    let marker = pin(&root.join("project.vss-dev.json"), false, InvalidPackage)?;
    let mut bytes = Vec::new();
    (&marker)
        .take(4097)
        .read_to_end(&mut bytes)
        .map_err(|_| InvalidPackage)?;
    if bytes.len() > 4096 {
        return Err(InvalidPackage);
    }
    let descriptor: Descriptor = serde_json::from_slice(&bytes).map_err(|_| InvalidPackage)?;
    if descriptor.format != "vss.desktop.writing.development"
        || descriptor.version != 1
        || descriptor.project_id != binding.id
    {
        return Err(InvalidPackage);
    }
    let _lock = pin(&root.join(".vss-migration.lock"), true, VerificationFailed)?;
    let version =
        development::verify(profile, &directory, &binding.id).map_err(|_| VerificationFailed)?;
    let mut stats = Scan::new(&db)?;
    stats.visit(&directory, 0);

    let fresh = Binding::read(profile, &binding.id).map_err(|_| IdentityMismatch)?;
    if fresh.actor != binding.actor || fresh.title != binding.title || fresh.path != binding.path {
        return Err(IdentityMismatch);
    }
    directory
        .verify()
        .and_then(|_| data.verify())
        .and_then(|_| fresh.verify(root, &database))
        .map_err(|_| IdentityMismatch)?;
    Ok((version, stats))
}

// Logical bytes only, not allocated clusters, alternate streams or free space.
// Preserve exact integer counts across the JSON / JavaScript boundary.
const MAX_BYTES: u64 = (1 << 53) - 1;
const MAX_ENTRIES: u32 = 20_000;
const MAX_DEPTH: u32 = 16;
const MAX_DURATION: Duration = Duration::from_secs(8);
type FileId = (u32, u32, u32);

#[cfg(windows)]
fn info(file: &File) -> Option<(FileId, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_DIRECTORY,
        FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_TYPE_DISK,
        GetFileInformationByHandle, GetFileType,
    };
    let handle = file.as_raw_handle();
    let mut stat = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns the handle and stat is live and writable throughout.
    if unsafe {
        GetFileType(handle) != FILE_TYPE_DISK || GetFileInformationByHandle(handle, &mut stat) == 0
    } || stat.nNumberOfLinks != 1
        || stat.dwFileAttributes
            & (FILE_ATTRIBUTE_DIRECTORY
                | FILE_ATTRIBUTE_DEVICE
                | FILE_ATTRIBUTE_REPARSE_POINT
                | FILE_ATTRIBUTE_OFFLINE)
            != 0
    {
        return None;
    }
    Some((
        (
            stat.dwVolumeSerialNumber,
            stat.nFileIndexHigh,
            stat.nFileIndexLow,
        ),
        u64::from(stat.nFileSizeHigh) << 32 | u64::from(stat.nFileSizeLow),
    ))
}

#[cfg(not(windows))]
fn info(_: &File) -> Option<(FileId, u64)> {
    None
}

fn file_size(path: &Path) -> Option<(FileId, u64)> {
    // The caller holds a FolderGuard for this exact parent. Request attributes
    // only and check the opened handle, never read user files to measure them.
    let mut options = OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        options
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    info(&options.open(path).ok()?)
}

struct Scan {
    started: Instant,
    entries: u32,
    database: FileId,
    database_bytes: u64,
    bytes: u64,
    files: u32,
    skipped: u32,
    truncated: bool,
}

impl Scan {
    fn new(db: &File) -> Result<Self, Status> {
        let (database, database_bytes) = info(db)
            .filter(|(_, size)| *size <= MAX_BYTES)
            .ok_or(Status::VerificationFailed)?;
        // Include the verified database exactly once even if a scan ends early.
        Ok(Self {
            started: Instant::now(),
            entries: 0,
            database,
            database_bytes,
            bytes: database_bytes,
            files: 1,
            skipped: 0,
            truncated: false,
        })
    }

    fn visit(&mut self, dir: &FolderGuard, depth: u32) {
        let Ok(entries) = fs::read_dir(dir.path()) else {
            self.skipped += 1;
            return;
        };
        for item in entries {
            if self.entries >= MAX_ENTRIES || self.started.elapsed() >= MAX_DURATION {
                self.truncated = true;
                return;
            }
            self.entries += 1;
            if let Ok(entry) = item
                && let Ok(kind) = entry.file_type()
            {
                if kind.is_dir() {
                    if depth >= MAX_DEPTH {
                        self.truncated = true;
                    } else if let Ok(child) = FolderGuard::open(&entry.path()) {
                        self.visit(&child, depth + 1);
                        continue;
                    }
                } else if kind.is_file()
                    && let Some((id, size)) = file_size(&entry.path())
                {
                    if id == self.database {
                        continue;
                    }
                    if size <= MAX_BYTES - self.bytes {
                        self.bytes += size;
                        self.files += 1;
                        continue;
                    }
                    self.truncated = true;
                }
            }
            // Count skipped entries, never guess the contents of excluded trees.
            self.skipped += 1;
        }
    }
}

#[cfg(all(test, windows))]
#[path = "tests.rs"]
mod tests;
