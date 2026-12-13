use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, backup::StepResult};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    ErrorCode, MigrationContext, MigrationError, Result, WithCode, checks, connect, lineage, paths,
};

const BACKUP_DB: &str = "database.sqlite";
const MANIFEST: &str = "manifest.json";
const BACKUP_LIMIT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug)]
pub struct Backup {
    pub backup_path: PathBuf,
    pub manifest_path: PathBuf,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Manifest {
    project_id: String,
    environment_id: String,
    schema_version: i64,
    app_version: String,
    application_id: i32,
    created_at: u64,
    backup_sha256: String,
}

pub(crate) fn create(
    root: &Path,
    source: &Connection,
    ctx: &MigrationContext,
    version: i64,
) -> Result<Backup> {
    create_pair(
        root,
        source,
        ctx,
        version,
        ctx.schema_limit()?,
        &ctx.app_version.to_string(),
    )
    .code(ErrorCode::MigrationBackupFailed)
}

#[cfg(all(
    any(windows, test, feature = "desktop-service-tests"),
    feature = "desktop-development-006"
))]
pub(crate) fn create_desktop(
    root: &Path,
    source: &Connection,
    ctx: &MigrationContext,
    version: i64,
) -> Result<Backup> {
    if ctx.environment != crate::Environment::Development
        || ctx.expected_application_id != crate::Environment::Development.product_application_id()
    {
        return Err(MigrationError::new(
            ErrorCode::MigrationContextInvalid,
            "desktop backup requires Development identity",
        ));
    }
    let label = match version {
        4 => ctx.app_version.to_string(),
        5 => lineage::D09_LABEL.into(),
        lineage::WORK_METADATA_SCHEMA..=crate::DESKTOP_MAXIMUM_SCHEMA => {
            lineage::WORK_METADATA_LABEL.into()
        }
        _ => {
            return Err(MigrationError::new(
                ErrorCode::MigrationContextInvalid,
                "unsupported desktop backup schema",
            ));
        }
    };
    create_pair(
        root,
        source,
        ctx,
        version,
        crate::DESKTOP_MAXIMUM_SCHEMA,
        &label,
    )
    .code(ErrorCode::MigrationBackupFailed)
}

fn create_pair(
    root: &Path,
    source: &Connection,
    ctx: &MigrationContext,
    version: i64,
    supported: i64,
    label: &str,
) -> Result<Backup> {
    let parent = directory(&root.join("backups"))?;
    let parent = directory(&parent.join("pre-migration"))?;
    let staging = tempfile::Builder::new()
        .prefix(".partial-")
        .tempdir_in(&parent)
        .code(ErrorCode::MigrationBackupFailed)?;
    let database = staging.path().join(BACKUP_DB);
    {
        let mut destination = Connection::open(&database).code(ErrorCode::MigrationBackupFailed)?;
        destination
            .busy_timeout(Duration::from_millis(500))
            .code(ErrorCode::MigrationBackupFailed)?;
        let online = rusqlite::backup::Backup::new(source, &mut destination)
            .code(ErrorCode::MigrationBackupFailed)?;
        let start = Instant::now();
        loop {
            if start.elapsed() >= BACKUP_LIMIT {
                return Err(MigrationError::new(
                    ErrorCode::MigrationBackupFailed,
                    "online backup exceeded 30-second step budget",
                ));
            }
            match online.step(128).code(ErrorCode::MigrationBackupFailed)? {
                StepResult::Done => break,
                StepResult::More => (),
                _ => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        drop(online);
        let mode: String = destination
            .query_row("PRAGMA journal_mode=DELETE", [], |row| row.get(0))
            .code(ErrorCode::MigrationBackupFailed)?;
        if !mode.eq_ignore_ascii_case("delete") {
            return Err(MigrationError::new(
                ErrorCode::MigrationBackupFailed,
                "backup could not be made standalone",
            ));
        }
        destination
            .close()
            .map_err(|(_, error)| error)
            .code(ErrorCode::MigrationBackupFailed)?;
    }
    validate_database_at(&database, ctx, version, supported)?;
    sync_file(&database)?;
    let manifest = Manifest {
        project_id: ctx.project_id.clone(),
        environment_id: ctx.environment_id.clone(),
        schema_version: version,
        app_version: label.into(),
        application_id: ctx.expected_application_id,
        created_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .code(ErrorCode::MigrationBackupFailed)?
            .as_secs(),
        backup_sha256: digest_file(&database)?,
    };
    let manifest_path = staging.path().join(MANIFEST);
    {
        let mut writer =
            BufWriter::new(File::create(&manifest_path).code(ErrorCode::MigrationBackupFailed)?);
        serde_json::to_writer_pretty(&mut writer, &manifest)
            .code(ErrorCode::MigrationBackupFailed)?;
        writer.flush().code(ErrorCode::MigrationBackupFailed)?;
        writer
            .get_ref()
            .sync_all()
            .code(ErrorCode::MigrationBackupFailed)?;
    }
    // A single directory rename publishes both files together.
    let suffix = staging
        .path()
        .file_name()
        .expect("tempdir has a name")
        .to_string_lossy();
    let published = parent.join(format!("backup-{}", suffix.trim_start_matches(".partial-")));
    if published.exists() {
        return Err(MigrationError::new(
            ErrorCode::MigrationBackupFailed,
            "backup name collision",
        ));
    }
    publish_directory(staging.path(), &published)?;
    let backup = Backup {
        backup_path: published.join(BACKUP_DB),
        manifest_path: published.join(MANIFEST),
    };
    if read_manifest(&backup.manifest_path)? != manifest
        || digest_file(&backup.backup_path)? != manifest.backup_sha256
    {
        return Err(MigrationError::new(
            ErrorCode::MigrationBackupFailed,
            "published backup readback differs",
        ));
    }
    Ok(backup)
}

fn directory(path: &Path) -> Result<PathBuf> {
    match fs::create_dir(path) {
        Ok(()) => (),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(error) => return Err(MigrationError::new(ErrorCode::MigrationBackupFailed, error)),
    }
    paths::canonical_plain(path, true)
}

fn sync_file(path: &Path) -> Result<()> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .and_then(|file| file.sync_all())
        .code(ErrorCode::MigrationBackupFailed)
}

#[cfg(windows)]
pub(crate) fn verify_managed_pair(
    database: &Path,
    manifest: &Path,
    context: &MigrationContext,
    version: i64,
) -> Result<String> {
    verify_captured_pair(database, manifest, context, version)
}

#[cfg(windows)]
pub(crate) fn verify_captured_pair(
    database: &Path,
    manifest: &Path,
    context: &MigrationContext,
    version: i64,
) -> Result<String> {
    let label = captured_label(context, version);
    let manifest = read_manifest(manifest)?;
    let digest = digest_file(database)?;
    if manifest.project_id != context.project_id
        || manifest.environment_id != context.environment_id
        || manifest.application_id != context.expected_application_id
        || manifest.schema_version != version
        || manifest.app_version != label
        || manifest.backup_sha256 != digest
    {
        return Err(MigrationError::new(
            ErrorCode::MigrationBackupFailed,
            "managed backup pair evidence is inconsistent",
        ));
    }
    validate_database_at(database, context, version, version)?;
    Ok(digest)
}

/// Seals a schema-4 pair copied from a pinned standalone database by the host.
#[cfg(windows)]
pub(crate) fn seal_captured_pair(
    database: &Path,
    manifest: &Path,
    context: &MigrationContext,
    version: i64,
) -> Result<()> {
    validate_database_at(database, context, version, version)?;
    let evidence = Manifest {
        project_id: context.project_id.clone(),
        environment_id: context.environment_id.clone(),
        schema_version: version,
        app_version: captured_label(context, version),
        application_id: context.expected_application_id,
        created_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .code(ErrorCode::MigrationBackupFailed)?
            .as_secs(),
        backup_sha256: digest_file(database)?,
    };
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(manifest)
        .code(ErrorCode::MigrationBackupFailed)?;
    serde_json::to_writer(&mut file, &evidence).code(ErrorCode::MigrationBackupFailed)?;
    file.sync_all().code(ErrorCode::MigrationBackupFailed)
}

#[cfg(windows)]
fn captured_label(context: &MigrationContext, version: i64) -> String {
    if version == lineage::D09_SCHEMA {
        lineage::D09_LABEL.into()
    } else {
        context.app_version.to_string()
    }
}

pub(crate) fn digest_file(path: &Path) -> Result<String> {
    let mut file = File::open(path).code(ErrorCode::MigrationBackupFailed)?;
    let mut hash = Sha256::new();
    std::io::copy(&mut file, &mut hash).code(ErrorCode::MigrationBackupFailed)?;
    Ok(format!("{:x}", hash.finalize()))
}

fn read_manifest(path: &Path) -> Result<Manifest> {
    let bytes = fs::read(path).code(ErrorCode::MigrationBackupFailed)?;
    serde_json::from_slice(&bytes).code(ErrorCode::MigrationBackupFailed)
}

fn validate_database_at(
    path: &Path,
    ctx: &MigrationContext,
    version: i64,
    limit: i64,
) -> Result<()> {
    let db = connect(path, true)?;
    if lineage::read_state_at(&db, ctx, limit)?.version != version {
        return Err(MigrationError::new(
            ErrorCode::MigrationBackupFailed,
            "backup source and destination versions differ",
        ));
    }
    checks::verify(&db, ctx, version)?;
    Ok(())
}

pub struct RestoreService;

impl RestoreService {
    /// Copies the pair into a new offline file. Caller controls the destination
    /// directory and excludes all package writers while restoring.
    pub fn restore(
        &self,
        ctx: &MigrationContext,
        backup: &Backup,
        destination: &Path,
    ) -> Result<PathBuf> {
        ctx.validate_write()?;
        self.restore_inner(ctx, backup, destination, ctx.schema_limit()?)
            .code(ErrorCode::RestoreFailed)
    }

    fn restore_inner(
        &self,
        ctx: &MigrationContext,
        backup: &Backup,
        destination: &Path,
        limit: i64,
    ) -> Result<PathBuf> {
        let root = paths::canonical_plain(&ctx.project_root, true)?;
        let _lock = paths::lock_root(&root, true)?;
        let backup_db = paths::canonical_plain(&backup.backup_path, false)?;
        let manifest_path = paths::canonical_plain(&backup.manifest_path, false)?;
        let parent = root.join("backups").join("pre-migration");
        let is_published = backup_db
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix("backup-"))
            .is_some_and(|suffix| !suffix.is_empty());
        if !is_published
            || backup_db.parent().and_then(Path::parent) != Some(parent.as_path())
            || manifest_path.parent() != backup_db.parent()
            || backup_db.file_name().is_none_or(|name| name != BACKUP_DB)
            || manifest_path
                .file_name()
                .is_none_or(|name| name != MANIFEST)
        {
            return Err(MigrationError::new(
                ErrorCode::RestoreFailed,
                "backup pair is outside the trusted backup directory",
            ));
        }
        let manifest = read_manifest(&manifest_path)?;
        if manifest.project_id != ctx.project_id
            || manifest.environment_id != ctx.environment_id
            || manifest.application_id != ctx.expected_application_id
            || semver::Version::parse(&manifest.app_version).is_err()
        {
            return Err(MigrationError::new(
                ErrorCode::RestoreFailed,
                "backup manifest does not match the registered project",
            ));
        }
        let name = destination
            .file_name()
            .filter(|name| {
                !name.to_string_lossy().contains(':')
                    && !name.to_string_lossy().ends_with(['.', ' '])
            })
            .ok_or_else(|| {
                MigrationError::new(ErrorCode::RestoreFailed, "invalid restore file name")
            })?;
        let parent = destination.parent().ok_or_else(|| {
            MigrationError::new(ErrorCode::RestoreFailed, "missing restore parent")
        })?;
        let parent = paths::canonical_plain(parent, true)?;
        let target = parent.join(name);
        // Keep the recovered file offline and away from the project package.
        if target.starts_with(&root) {
            return Err(MigrationError::new(
                ErrorCode::RestoreFailed,
                "restore destination must be outside the original project package",
            ));
        }
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let mut sidecar = target.as_os_str().to_os_string();
            sidecar.push(suffix);
            match fs::symlink_metadata(&sidecar) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
                _ => {
                    return Err(MigrationError::new(
                        ErrorCode::RestoreFailed,
                        "restore destination or a SQLite sidecar already exists",
                    ));
                }
            }
        }
        let mut temp = tempfile::NamedTempFile::new_in(&parent).code(ErrorCode::RestoreFailed)?;
        let mut source = File::open(&backup_db).code(ErrorCode::RestoreFailed)?;
        std::io::copy(&mut source, temp.as_file_mut()).code(ErrorCode::RestoreFailed)?;
        temp.as_file().sync_all().code(ErrorCode::RestoreFailed)?;
        if digest_file(temp.path())? != manifest.backup_sha256 {
            return Err(MigrationError::new(
                ErrorCode::RestoreFailed,
                "backup SHA-256 differs from its manifest",
            ));
        }
        validate_database_at(temp.path(), ctx, manifest.schema_version, limit)?;
        temp.persist_noclobber(&target)
            .code(ErrorCode::RestoreFailed)?;
        Ok(target)
    }

    #[cfg(all(
        any(windows, test, feature = "desktop-service-tests"),
        feature = "desktop-development-006"
    ))]
    pub(crate) fn restore_desktop(
        &self,
        ctx: &MigrationContext,
        backup: &Backup,
        destination: &Path,
    ) -> Result<PathBuf> {
        ctx.validate_write()?;
        if ctx.environment != crate::Environment::Development
            || ctx.expected_application_id
                != crate::Environment::Development.product_application_id()
        {
            return Err(MigrationError::new(
                ErrorCode::MigrationContextInvalid,
                "desktop restore requires Development identity",
            ));
        }
        self.restore_inner(ctx, backup, destination, crate::DESKTOP_MAXIMUM_SCHEMA)
            .code(ErrorCode::RestoreFailed)
    }
}

#[cfg(windows)]
fn publish_directory(staged: &Path, published: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW};

    let staged: Vec<_> = staged.as_os_str().encode_wide().chain([0]).collect();
    let published: Vec<_> = published.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: both vectors hold NUL-terminated paths and remain alive until
    // the same-volume, no-replacement call returns.
    if unsafe { MoveFileExW(staged.as_ptr(), published.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
        return Err(MigrationError::new(
            ErrorCode::MigrationBackupFailed,
            std::io::Error::last_os_error(),
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn publish_directory(staged: &Path, published: &Path) -> Result<()> {
    File::open(staged)
        .and_then(|directory| directory.sync_all())
        .code(ErrorCode::MigrationBackupFailed)?;
    fs::rename(staged, published).code(ErrorCode::MigrationBackupFailed)?;
    if let Some(parent) = published.parent() {
        File::open(parent)
            .and_then(|directory| directory.sync_all())
            .code(ErrorCode::MigrationBackupFailed)?;
    }
    Ok(())
}
