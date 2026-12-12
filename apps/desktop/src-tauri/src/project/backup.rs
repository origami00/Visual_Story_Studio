//! Read-only backup of an already activated Development project. This is a
//! preservation bundle, never a portable registration or an adopted project.
mod restore;
use super::*;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const INDEX: &str = "backup.json";
const PAYLOAD: &str = "project";
const DATABASE: &str = "data/project.sqlite3";
const BACKUP_FORMAT: &str = "vss.development.preservation.v1";
const FAILED: &str = "备份未完成，请保留未完成目录和原项目；已有文件未被覆盖。";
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
}

struct Inventory {
    directories: Vec<(String, FolderGuard)>,
    files: Vec<(String, File)>,
}

fn cancelled(flag: &AtomicBool) -> Result<(), String> {
    if flag.load(Ordering::Relaxed) {
        Err("备份操作已取消；已写入的独立目录保留供检查。".into())
    } else {
        Ok(())
    }
}

fn regular(path: &Path, share_write: bool) -> Result<File, String> {
    verify_regular(path).map_err(|_| INVALID)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::*;
        options
            .share_mode(FILE_SHARE_READ | if share_write { FILE_SHARE_WRITE } else { 0 })
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        let file = options.open(path).map_err(|_| INVALID)?;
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
            return Err(INVALID.into());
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
    let relative = path.strip_prefix(root).map_err(|_| INVALID)?;
    let value = relative.to_str().ok_or(INVALID)?.replace('\\', "/");
    if value.is_empty()
        || value
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
    {
        return Err(INVALID.into());
    }
    Ok(value)
}

fn inventory(root: &FolderGuard, active: bool) -> Result<Inventory, String> {
    root.verify()?;
    let mut result = Inventory {
        directories: vec![],
        files: vec![],
    };
    let mut pending = vec![root.path().to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory).map_err(|_| INVALID)? {
            let path = entry.map_err(|_| INVALID)?.path();
            let relative = name(&path, root.path())?;
            if result.files.len() + result.directories.len() >= 100_000
                || relative.split('/').count() > 128
            {
                return Err("项目文件过多或层级过深，未生成不完整备份。".into());
            }
            let meta = fs::symlink_metadata(&path).map_err(|_| INVALID)?;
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
                let share_write =
                    active && (relative == MARKER || relative == ".vss-migration.lock");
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
        let count = source.read(&mut buffer).map_err(|_| INVALID)?;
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

fn validate_db(db: &Connection, project_id: &str) -> Result<(), String> {
    let valid: bool = db.query_row(
        "SELECT (SELECT application_id FROM pragma_application_id)=?1 AND
         (SELECT user_version FROM pragma_user_version)=4 AND
         (SELECT count(*) FROM projects)=1 AND EXISTS(SELECT 1 FROM projects WHERE id=?2 AND deleted_at IS NULL)",
        rusqlite::params![vss_migration_runner::Environment::Development.product_application_id(), project_id], |r|r.get(0)
    ).map_err(|_| INVALID)?;
    if !valid {
        return Err(INVALID.into());
    }
    let mut check = db.prepare("PRAGMA integrity_check").map_err(|_| INVALID)?;
    let rows = check
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|_| INVALID)?;
    let messages: Result<Vec<_>, _> = rows.collect();
    if messages.map_err(|_| INVALID)? != ["ok"]
        || db
            .prepare("PRAGMA foreign_key_check")
            .map_err(|_| INVALID)?
            .exists([])
            .map_err(|_| INVALID)?
    {
        return Err(INVALID.into());
    }
    let count: i64 = db
        .query_row("SELECT count(*) FROM schema_migrations", [], |r| r.get(0))
        .map_err(|_| INVALID)?;
    if count != 4 {
        return Err(INVALID.into());
    }
    for migration in vss_migration_runner::MIGRATIONS {
        let ok: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=?1 AND migration_name=?2 AND checksum=?3 AND execution_state='applied')",
            rusqlite::params![migration.version,migration.name,migration.sha256], |r|r.get(0)).map_err(|_| INVALID)?;
        if !ok {
            return Err(INVALID.into());
        }
    }
    Ok(())
}

impl Project {
    pub(crate) fn create_backup(
        &self,
        profile: &Path,
        destination: &FolderGuard,
        flag: &AtomicBool,
    ) -> Result<BackupReport, String> {
        self.authorize(profile)?;
        self.verify()?;
        destination.require_creation_access()?;
        let original = self.directory.path().canonicalize().map_err(|_| INVALID)?;
        let selected = destination.path().canonicalize().map_err(|_| INVALID)?;
        if selected.starts_with(&original) {
            return Err("备份位置必须在原项目文件夹之外。".into());
        }
        cancelled(flag)?;
        let transaction = self.db.unchecked_transaction().map_err(|_| INVALID)?;
        validate_db(&transaction, self.id())?; // Establish the source read snapshot before copying.
        let source = inventory(&self.directory, true)?;
        let id = ids::new_id()?;
        let path = destination.path().join(format!("vss-backup-{id}"));
        fs::create_dir(&path).map_err(|_| FAILED)?;
        let bundle = FolderGuard::open(&path)?;
        fs::create_dir(path.join(PAYLOAD)).map_err(|_| FAILED)?;
        let payload = FolderGuard::open(&path.join(PAYLOAD))?;
        let mut destination_pins = Vec::new();
        for (relative, _) in &source.directories {
            let target = payload.path().join(relative);
            fs::create_dir(&target).map_err(|_| FAILED)?;
            destination_pins.push(FolderGuard::open(&target)?);
        }
        let target_path = payload.path().join(DATABASE);
        let target_file = create_file(&target_path)?;
        let mut db = Connection::open_with_flags(&target_path, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(|_| FAILED)?;
        {
            let backup =
                rusqlite::backup::Backup::new(&transaction, &mut db).map_err(|_| FAILED)?;
            loop {
                cancelled(flag)?;
                match backup.step(256).map_err(|_| FAILED)? {
                    rusqlite::backup::StepResult::Done => break,
                    rusqlite::backup::StepResult::More => {}
                    _ => return Err("数据库忙，备份未完成；请稍后重新创建备份。".into()),
                }
            }
        }
        validate_db(&db, self.id())?;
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
        let after = inventory(&self.directory, true)?;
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
            schema: 4,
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
        self.verify_backup_cancelled(profile, &bundle, flag)
    }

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
        cancelled(flag)?;
        self.authorize(profile)?;
        self.verify()?;
        bundle.verify()?;
        let mut bytes = Vec::new();
        regular(&bundle.path().join(INDEX), false)?
            .take(32 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| INVALID)?;
        if bytes.len() > 32 * 1024 * 1024 {
            return Err(INVALID.into());
        }
        let index: Index = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
        if index.format != BACKUP_FORMAT
            || index.schema != 4
            || index.project_id != self.id()
            || !ids::valid_id(&index.id)
        {
            return Err(INVALID.into());
        }
        let top: BTreeSet<_> = fs::read_dir(bundle.path())
            .map_err(|_| INVALID)?
            .map(|e| e.map(|e| e.file_name()))
            .collect::<Result<_, _>>()
            .map_err(|_| INVALID)?;
        if top != [INDEX.into(), PAYLOAD.into()].into() {
            return Err(INVALID.into());
        }
        let payload = FolderGuard::open(&bundle.path().join(PAYLOAD))?;
        let actual = inventory(&payload, false)?;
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
            return Err(INVALID.into());
        }
        let mut total = 0u64;
        for ((_, input), expected) in actual.files.iter().zip(&index.files) {
            let (bytes, hash) = digest(input, None, flag)?;
            if bytes != expected.bytes || hash != expected.sha256 {
                return Err(INVALID.into());
            }
            total = total.checked_add(bytes).ok_or(INVALID)?;
        }
        // Reject WAL/recovery headers before opening SQLite: even a read-only
        // WAL connection can otherwise create shared-memory sidecars.
        let mut header = [0u8; 72];
        regular(&payload.path().join(DATABASE), false)?
            .read_exact(&mut header)
            .map_err(|_| INVALID)?;
        if &header[..16] != b"SQLite format 3\0"
            || header[18..20] != [1, 1]
            || header[68..72]
                != vss_migration_runner::Environment::Development
                    .product_application_id()
                    .to_be_bytes()
        {
            return Err(INVALID.into());
        }
        let db = Connection::open_with_flags(
            payload.path().join(DATABASE),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .map_err(|_| INVALID)?;
        db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")
            .map_err(|_| INVALID)?;
        cancelled(flag)?;
        validate_db(&db, self.id())?;
        cancelled(flag)?;
        let marker = read_manifest(&regular(&payload.path().join(MARKER), false)?)?;
        if marker.project_id != self.id() {
            return Err(INVALID.into());
        }
        self.authorize(profile)?;
        self.verify()?;
        Ok(BackupReport {
            id: index.id,
            project_id: index.project_id,
            created_at: index.created_at,
            schema: index.schema,
            files: index.files.len(),
            bytes: total,
            path: bundle.path().to_owned(),
        })
    }
}

#[cfg(all(test, windows))]
mod tests;
