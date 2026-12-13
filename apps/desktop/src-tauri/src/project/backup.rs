//! Read-only backup of an already activated Development project. This is a
//! preservation bundle, never a portable registration or an adopted project.
mod media;
mod restore;
mod sqlite_snapshot;
use super::*;
use sha2::{Digest, Sha256};
use sqlite_snapshot::FAILED;
use std::{
    collections::BTreeSet,
    io::Seek,
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const INDEX: &str = "backup.json";
const PAYLOAD: &str = "project";
const MIGRATION_LOCK: &str = ".vss-migration.lock";
const DATABASE: &str = "data/project.sqlite3";
const BACKUP_FORMAT: &str = "vss.development.preservation.v1";
const INVALID: &str = "备份内容、完整性或项目身份不匹配，未修改任何原项目或备份。";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Entry {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Index {
    format: String,
    id: String,
    project_id: String,
    created_at: u64,
    schema: u32,
    directories: Vec<String>,
    files: Vec<Entry>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackupReport {
    pub id: String,
    pub project_id: String,
    pub created_at: u64,
    pub schema: u32,
    pub files: usize,
    pub bytes: u64,
    pub path: PathBuf,
    pub manifest_sha256: String,
}

struct Inventory {
    directories: Vec<(String, FolderGuard)>,
    files: Vec<(String, File)>,
}

// Keep file names, SQL values and internal errors out of diagnostics.
// Synthetic Windows tests can still distinguish a rejected source, copy
// and read-back without exposing project contents through the host.
#[track_caller]
fn invalid() -> &'static str {
    #[cfg(test)]
    eprintln!("Backup rejected at {}", std::panic::Location::caller());
    INVALID
}

fn cancelled(flag: &AtomicBool) -> Result<(), String> {
    if flag.load(Ordering::Relaxed) {
        Err("备份操作已取消；已写入的独立目录保留供检查。".into())
    } else {
        Ok(())
    }
}

fn regular(path: &Path, share_write: bool) -> Result<File, String> {
    verify_regular(path).map_err(|_| invalid())?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::*;
        options
            .share_mode(FILE_SHARE_READ | if share_write { FILE_SHARE_WRITE } else { 0 })
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        let file = options.open(path).map_err(|_| invalid())?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: file owns the handle and info remains writable for the call.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0
            || info.nNumberOfLinks != 1
            || info.dwFileAttributes
                & (FILE_ATTRIBUTE_REPARSE_POINT
                    | FILE_ATTRIBUTE_DIRECTORY
                    | FILE_ATTRIBUTE_OFFLINE
                    | FILE_ATTRIBUTE_DEVICE)
                != 0
        {
            return Err(invalid().into());
        }
        Ok(file)
    }
    #[cfg(not(windows))]
    {
        let _ = (options, share_write);
        Err(INVALID.into())
    }
}

fn name(path: &Path, root: &Path) -> Result<String, String> {
    let relative = path.strip_prefix(root).map_err(|_| invalid())?;
    let value = relative.to_str().ok_or(INVALID)?.replace('\\', "/");
    if value.is_empty()
        || value
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
    {
        return Err(invalid().into());
    }
    Ok(value)
}

fn inventory(root: &FolderGuard, active: bool, flag: &AtomicBool) -> Result<Inventory, String> {
    root.verify()?;
    let mut result = Inventory {
        directories: vec![],
        files: vec![],
    };
    let mut pending = vec![root.path().to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory).map_err(|_| invalid())? {
            cancelled(flag)?;
            let path = entry.map_err(|_| invalid())?.path();
            let relative = name(&path, root.path())?;
            if result.files.len() + result.directories.len() >= 100_000
                || relative.split('/').count() > 128
            {
                return Err("项目文件过多或层级过深，未生成不完整备份。".into());
            }
            let meta = fs::symlink_metadata(&path).map_err(|_| invalid())?;
            if meta.is_dir() {
                let pin = FolderGuard::open(&path)?;
                pending.push(path);
                result.directories.push((relative, pin));
            } else {
                if relative.starts_with("data/project.sqlite3-") {
                    return Err(
                        "项目存在数据库日志或恢复文件，请保留现场，完成恢复后再备份。".into(),
                    );
                }
                if active && relative == DATABASE {
                    continue;
                }
                let share_write = active && (relative == MARKER || relative == MIGRATION_LOCK);
                result.files.push((relative, regular(&path, share_write)?));
            }
        }
    }
    result.directories.sort_by(|a, b| a.0.cmp(&b.0));
    result.files.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(result)
}

fn create_file(path: &Path) -> Result<File, String> {
    let mut options = OpenOptions::new();
    options.write(true).read(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(3);
    }
    options.open(path).map_err(|_| FAILED.into())
}

fn digest(
    mut source: &File,
    mut target: Option<&File>,
    flag: &AtomicBool,
) -> Result<(u64, String), String> {
    let mut hash = Sha256::new();
    let mut bytes = 0u64;
    let mut buffer = [0u8; 65536];
    loop {
        cancelled(flag)?;
        let count = source.read(&mut buffer).map_err(|_| invalid())?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
        bytes = bytes.checked_add(count as u64).ok_or(INVALID)?;
        if let Some(file) = target.as_mut() {
            file.write_all(&buffer[..count]).map_err(|_| FAILED)?;
        }
    }
    if let Some(file) = target {
        file.sync_all().map_err(|_| FAILED)?;
    }
    Ok((bytes, format!("{:x}", hash.finalize())))
}

const ACTIVE_SCHEMA: u32 = vss_migration_runner::desktop_development::MAXIMUM_SCHEMA as u32;

fn validate_db(db: &Connection, root: &Path, id: &str, expected: u32) -> Result<(), String> {
    let ctx = bootstrap::context(root, &root.join(DATABASE), id)?;
    vss_migration_runner::desktop_development::verify_snapshot(db, &ctx, expected.into())
        .map_err(|_| invalid().to_owned())?;
    let one:bool=db.query_row(
        "SELECT (SELECT count(*) FROM projects)=1 AND EXISTS(SELECT 1 FROM projects WHERE id=?1 AND deleted_at IS NULL)",
        [id],|r| r.get(0)).map_err(|_|INVALID)?;
    if !one {
        return Err(invalid().into());
    }
    Ok(())
}

fn verify_asset_entries(
    db: &Connection,
    project: &str,
    schema: u32,
    entries: &[Entry],
) -> Result<(), String> {
    if schema < 5 {
        return Ok(());
    }
    let mut files: std::collections::BTreeMap<_, _> = entries
        .iter()
        .filter(|entry| entry.path.starts_with("assets/"))
        .map(|entry| (entry.path.as_str(), entry))
        .collect();
    let mut statement = db
        .prepare("SELECT relative_path,file_size,hash FROM assets WHERE project_id=?1")
        .map_err(|_| INVALID)?;
    let mut rows = statement.query([project]).map_err(|_| INVALID)?;
    while let Some(asset) = rows.next().map_err(|_| INVALID)? {
        let path: String = asset.get(0).map_err(|_| INVALID)?;
        let size: i64 = asset.get(1).map_err(|_| INVALID)?;
        let hash: String = asset.get(2).map_err(|_| INVALID)?;
        vss_migration_runner::windows_host::asset_path_components(&path).map_err(|_| INVALID)?;
        if !files
            .remove(path.as_str())
            .is_some_and(|file| Some(file.bytes) == u64::try_from(size).ok() && file.sha256 == hash)
        {
            return Err("素材文件缺失或与数据库记录的大小、指纹不符，无法完成完整备份。".into());
        }
    }
    if !files.is_empty() {
        return Err("素材目录含未登记文件，无法完成完整备份。请保留原文件并核对素材登记。".into());
    }
    Ok(())
}

impl Project {
    pub(crate) fn check_backup_destination(&self, destination: &FolderGuard) -> Result<(), String> {
        destination.require_creation_access()?;
        if restore::within(destination.path(), self.directory.path())? {
            return Err("备份位置必须在原项目文件夹之外。".into());
        }
        Ok(())
    }

    pub(crate) fn create_backup(
        &self,
        profile: &Path,
        destination: &FolderGuard,
        flag: &AtomicBool,
    ) -> Result<BackupReport, String> {
        self.authorize(profile)?;
        self.verify()?;
        self.check_backup_destination(destination)?;
        cancelled(flag)?;
        let transaction = self.db.unchecked_transaction().map_err(|_| invalid())?;
        validate_db(
            &transaction,
            self.directory.path(),
            self.id(),
            ACTIVE_SCHEMA,
        )?; // Establish the source read snapshot before copying.
        let source = inventory(&self.directory, true, flag)?;
        let id = ids::new_id()?;
        let path = destination.path().join(format!("vss-backup-{id}"));
        fs::create_dir(&path).map_err(|_| FAILED)?;
        let bundle = FolderGuard::open(&path)?;
        fs::create_dir(path.join(PAYLOAD)).map_err(|_| FAILED)?;
        let payload = FolderGuard::open(&path.join(PAYLOAD))?;
        let mut destination_pins = Vec::new();
        for (relative, _) in &source.directories {
            cancelled(flag)?;
            let target = payload.path().join(relative);
            fs::create_dir(&target).map_err(|_| FAILED)?;
            destination_pins.push(FolderGuard::open(&target)?);
        }
        let target_path = payload.path().join(DATABASE);
        let target_file = create_file(&target_path)?;
        let mut db = Connection::open_with_flags(&target_path, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(|_| FAILED)?;
        sqlite_snapshot::copy(&transaction, &mut db, || cancelled(flag))?;
        validate_db(&db, payload.path(), self.id(), ACTIVE_SCHEMA)?;
        db.close().map_err(|_| FAILED)?;
        target_file.sync_all().map_err(|_| FAILED)?;
        drop(target_file);
        let (bytes, sha256) = digest(&regular(&target_path, false)?, None, flag)?;
        let mut files = vec![Entry {
            path: DATABASE.into(),
            bytes,
            sha256,
        }];
        for (relative, input) in &source.files {
            let output = create_file(&payload.path().join(relative))?;
            // Windows byte-range locks apply to other handles in this process,
            // too. Inventory still pins and validates this entry. Read through
            // the owning handle without ever dropping the live project lock.
            let input = if relative == MIGRATION_LOCK {
                let mut owner = &self._migration_lock;
                owner.rewind().map_err(|_| invalid())?;
                owner
            } else {
                input
            };
            let (bytes, sha256) = digest(input, Some(&output), flag)?;
            drop(output);
            let verified = digest(&regular(&payload.path().join(relative), false)?, None, flag)?;
            if verified != (bytes, sha256.clone()) {
                return Err(FAILED.into());
            }
            files.push(Entry {
                path: relative.clone(),
                bytes,
                sha256,
            });
        }
        let after = inventory(&self.directory, true, flag)?;
        if source
            .files
            .iter()
            .map(|e| &e.0)
            .ne(after.files.iter().map(|e| &e.0))
            || source
                .directories
                .iter()
                .map(|e| &e.0)
                .ne(after.directories.iter().map(|e| &e.0))
        {
            return Err("项目文件集合发生变化，未发布不完整备份。".into());
        }
        self.authorize(profile)?;
        self.verify()?;
        verify_asset_entries(&transaction, self.id(), ACTIVE_SCHEMA, &files)?;
        transaction.commit().map_err(|_| FAILED)?;
        files.sort_by(|a, b| a.path.cmp(&b.path));
        let index = Index {
            format: BACKUP_FORMAT.into(),
            id,
            project_id: self.id().into(),
            created_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|_| FAILED)?
                .as_secs(),
            schema: ACTIVE_SCHEMA,
            directories: source.directories.iter().map(|e| e.0.clone()).collect(),
            files,
        };
        cancelled(flag)?;
        bundle.verify()?;
        destination.verify()?;
        // A bundle without this complete, synced index is never reported valid.
        let bytes = serde_json::to_vec_pretty(&index).map_err(|_| FAILED)?;
        let mut output = create_file(&path.join(INDEX))?;
        output
            .write_all(&bytes)
            .and_then(|()| output.sync_all())
            .map_err(|_| FAILED)?;
        drop(output);
        let verified = self.verify_backup_cancelled(profile, &bundle, flag)?;
        if verified.manifest_sha256 != format!("{:x}", Sha256::digest(&bytes)) {
            return Err(invalid().into());
        }
        Ok(verified)
    }

    #[cfg(test)]
    pub(crate) fn verify_backup(
        &self,
        profile: &Path,
        bundle: &FolderGuard,
    ) -> Result<BackupReport, String> {
        self.verify_backup_cancelled(profile, bundle, &AtomicBool::new(false))
    }

    pub(crate) fn verify_backup_cancelled(
        &self,
        profile: &Path,
        bundle: &FolderGuard,
        flag: &AtomicBool,
    ) -> Result<BackupReport, String> {
        self.authorize(profile)?;
        self.verify()?;
        let checked = verify_preservation(bundle, self.id(), None, flag)?;
        self.authorize(profile)?;
        self.verify()?;
        Ok(checked.report)
    }
}

/// A read-only preservation copy. This never calls Binding::register, changes
/// activation, opens the faulted package or acquires its migration lock.
pub(crate) struct VerifiedBundle {
    pub(crate) report: BackupReport,
    pub(crate) db: Connection,
    _index_file: File,
    payload: FolderGuard,
    inventory: Inventory,
}
impl VerifiedBundle {
    pub(crate) fn revalidate(&self, bundle: &FolderGuard, flag: &AtomicBool) -> Result<(), String> {
        bundle.verify()?;
        self.payload.verify()?;
        let top: BTreeSet<_> = fs::read_dir(bundle.path())
            .map_err(|_| INVALID)?
            .map(|entry| entry.map(|e| e.file_name()))
            .collect::<Result<_, _>>()
            .map_err(|_| INVALID)?;
        if top != [INDEX.into(), PAYLOAD.into()].into() {
            return Err(INVALID.into());
        }
        let actual = inventory(&self.payload, false, flag)?;
        if actual
            .files
            .iter()
            .map(|x| &x.0)
            .ne(self.inventory.files.iter().map(|x| &x.0))
            || actual.directories.iter().map(|x| &x.0).ne(self
                .inventory
                .directories
                .iter()
                .map(|x| &x.0))
        {
            return Err(INVALID.into());
        }
        Ok(())
    }
}
pub(crate) fn verify_preservation(
    bundle: &FolderGuard,
    project: &str,
    expected_manifest: Option<&str>,
    flag: &AtomicBool,
) -> Result<VerifiedBundle, String> {
    verify_preservation_inner(bundle, project, expected_manifest, flag).map_err(|error| {
        if matches!(error.as_str(), media::MISSING | media::MISMATCH) {
            INVALID.into()
        } else {
            error
        }
    })
}

pub(crate) fn verify_preservation_for_inspection(
    bundle: &FolderGuard,
    project: &str,
    expected_manifest: &str,
    flag: &AtomicBool,
) -> Result<VerifiedBundle, String> {
    verify_preservation_inner(bundle, project, Some(expected_manifest), flag)
}

fn verify_preservation_inner(
    bundle: &FolderGuard,
    project: &str,
    expected_manifest: Option<&str>,
    flag: &AtomicBool,
) -> Result<VerifiedBundle, String> {
    cancelled(flag)?;
    bundle.verify()?;
    let mut bytes = Vec::new();
    let index_file = regular(&bundle.path().join(INDEX), false)?;
    (&index_file)
        .take(32 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid())?;
    if bytes.len() > 32 * 1024 * 1024 {
        return Err(invalid().into());
    }
    let manifest_sha256 = format!("{:x}", Sha256::digest(&bytes));
    if expected_manifest.is_some_and(|expected| expected != manifest_sha256) {
        return Err("RECOVERY_COPY_STALE".into());
    }
    let index: Index = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if index.format != BACKUP_FORMAT
        || !(4..=ACTIVE_SCHEMA).contains(&index.schema)
        || index.project_id != project
        || !ids::valid_id(&index.id)
        || ![DATABASE, MARKER, MIGRATION_LOCK]
            .iter()
            .all(|required| index.files.iter().any(|file| file.path == *required))
    {
        return Err(invalid().into());
    }
    let top: BTreeSet<_> = fs::read_dir(bundle.path())
        .map_err(|_| invalid())?
        .map(|e| e.map(|e| e.file_name()))
        .collect::<Result<_, _>>()
        .map_err(|_| invalid())?;
    if top != [INDEX.into(), PAYLOAD.into()].into() {
        return Err(invalid().into());
    }
    let payload = FolderGuard::open(&bundle.path().join(PAYLOAD))?;
    let actual = inventory(&payload, false, flag)?;
    if actual
        .directories
        .iter()
        .map(|e| &e.0)
        .ne(index.directories.iter())
        || actual
            .files
            .iter()
            .map(|e| &e.0)
            .ne(index.files.iter().map(|e| &e.path))
    {
        if index
            .files
            .iter()
            .filter(|entry| entry.path.starts_with("assets/"))
            .any(|entry| {
                actual
                    .files
                    .binary_search_by(|(path, _)| path.cmp(&entry.path))
                    .is_err()
            })
        {
            return Err(media::MISSING.into());
        }
        return Err(invalid().into());
    }
    let mut total = 0u64;
    for ((_, input), expected) in actual.files.iter().zip(&index.files) {
        let (bytes, hash) = digest(input, None, flag)?;
        if bytes != expected.bytes || hash != expected.sha256 {
            if expected.path.starts_with("assets/") {
                return Err(media::MISMATCH.into());
            }
            return Err(invalid().into());
        }
        total = total.checked_add(bytes).ok_or(INVALID)?;
    }
    // Reject WAL/recovery headers before opening SQLite: even a read-only
    // WAL connection can otherwise create shared-memory sidecars.
    let mut header = [0u8; 72];
    regular(&payload.path().join(DATABASE), false)?
        .read_exact(&mut header)
        .map_err(|_| invalid())?;
    if &header[..16] != b"SQLite format 3\0"
        || header[18..20] != [1, 1]
        || header[68..72]
            != vss_migration_runner::Environment::Development
                .product_application_id()
                .to_be_bytes()
    {
        return Err(invalid().into());
    }
    let db = Connection::open_with_flags(
        payload.path().join(DATABASE),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(|_| invalid())?;
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")
        .map_err(|_| invalid())?;
    cancelled(flag)?;
    validate_db(&db, payload.path(), project, index.schema)?;
    verify_asset_entries(&db, project, index.schema, &index.files)?;
    cancelled(flag)?;
    let marker = read_manifest(&regular(&payload.path().join(MARKER), false)?)?;
    if marker.project_id != project {
        return Err(invalid().into());
    }
    let report = BackupReport {
        id: index.id,
        project_id: index.project_id,
        created_at: index.created_at,
        schema: index.schema,
        files: index.files.len(),
        bytes: total,
        path: bundle.path().to_owned(),
        manifest_sha256,
    };
    Ok(VerifiedBundle {
        report,
        db,
        _index_file: index_file,
        payload,
        inventory: actual,
    })
}

#[cfg(all(test, windows))]
mod tests;

#[cfg(all(test, windows))]
#[path = "backup/inspection_tests.rs"]
mod inspection_tests;

#[cfg(all(test, windows))]
#[path = "backup/schema027_tests.rs"]
mod schema027_tests;
