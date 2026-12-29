//! The desktop caller holds the selected Development folder and excludes other
//! writers. This initializes its database only, without installing a Windows host
//! or registering a managed project package.

#[cfg(windows)]
pub(crate) mod development;

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::path::{Component, Path};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, TransactionBehavior, params};
use semver::Version;
use sha2::{Digest, Sha256};
use vss_migration_runner::{
    Environment, JournalPolicy, MIGRATIONS, MigrationContext, MigrationError, MigrationRunner,
    product_preflight,
};

const BASELINE: &str = include_str!(
    "../../../../crates/migration-runner/database/schema_vss_p0_baseline_retrieved_20261115.sql"
);
const SCHEMA: i64 = 4;
const LOCK: &str = ".vss-migration.lock";

fn migration_error(error: MigrationError) -> String {
    let mut message = format!("项目数据库检查或迁移失败（{}）。", error.code.as_str());
    if let Some(version) = error.last_confirmed_version {
        message.push_str(&format!("最后确认的数据库版本为 {version:03}。"));
    }
    if matches!(
        error.code,
        vss_migration_runner::ErrorCode::MigrationCommitUnknown
            | vss_migration_runner::ErrorCode::MigrationRollbackFailed
    ) {
        message
            .push_str("实际写入结果仍需核对。请保留完整项目、登记和所有日志，重新诊断后再操作。");
    }
    if let Some(backup) = error.backup {
        let source = error
            .backup_version
            .map(|v| format!(" {v:03} 版"))
            .unwrap_or_default();
        message.push_str(&format!(
            "请保留项目及{source}迁移前备份 {}。",
            backup.backup_path.display()
        ));
    }
    message
}

pub(crate) fn context(
    root: &Path,
    db_path: &Path,
    project_id: &str,
) -> Result<MigrationContext, String> {
    let environment = Environment::Development;
    let app_version = Version::new(0, 1, 0);
    let capability = product_preflight(environment, &app_version).map_err(migration_error)?;
    if capability.maximum_schema != SCHEMA
        || capability.application_id != environment.product_application_id()
        || MIGRATIONS.len() as i64 != SCHEMA
        || format!("{:x}", Sha256::digest(BASELINE.as_bytes())) != MIGRATIONS[0].sha256
    {
        return Err("当前版本的数据库迁移清单与内置脚本不一致。".into());
    }
    if project_id.is_empty() || project_id.trim() != project_id || project_id.contains('\0') {
        return Err("项目标识无效。".into());
    }
    let relative = db_path
        .strip_prefix(root)
        .map_err(|_| "数据库必须位于项目文件夹内。")?;
    if !root.is_absolute()
        || relative.as_os_str().is_empty()
        || relative.components().any(|part| {
            !matches!(part, Component::Normal(name) if !name.to_string_lossy().contains(':'))
        })
    {
        return Err("项目数据库路径无效。".into());
    }
    // The selected root is already pinned by the caller. Do not follow a
    // redirected database parent during the first create, before Runner opens it.
    let mut parent = root.to_owned();
    for part in relative.parent().into_iter().flat_map(Path::components) {
        parent.push(part);
        let meta = fs::symlink_metadata(&parent).map_err(|_| "无法访问项目数据目录。")?;
        if !meta.is_dir() || meta.is_symlink() {
            return Err("项目数据目录必须是普通文件夹。".into());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return Err("项目数据目录不能是重解析点。".into());
            }
        }
    }
    reject_sidecars(db_path)?;
    Ok(MigrationContext {
        environment,
        environment_id: environment.id().into(),
        project_id: project_id.into(),
        project_root: root.into(),
        database_path: db_path.into(),
        expected_application_id: capability.application_id,
        minimum_app_versions: std::array::from_fn(|_| app_version.clone()),
        app_version,
        journal_policy: JournalPolicy::Preserve,
    })
}

fn reject_sidecars(db_path: &Path) -> Result<(), String> {
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut sidecar = db_path.as_os_str().to_owned();
        sidecar.push(suffix);
        match fs::symlink_metadata(sidecar) {
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            _ => {
                return Err(
                    "数据库可能需要恢复。请保留整个项目文件夹和所有日志，勿删除日志或覆盖数据库。"
                        .into(),
                );
            }
        }
    }
    Ok(())
}

fn read_schema_header(mut database: &File, application_id: i32) -> Result<i64, String> {
    let mut header = [0; 72];
    database
        .read_exact(&mut header)
        .map_err(|_| "无法读取项目数据库文件头。")?;
    if &header[..16] != b"SQLite format 3\0"
        || header[18..20] != [1, 1]
        || header[68..72] != application_id.to_be_bytes()
    {
        return Err("需要使用回滚日志模式的开发环境项目数据库。".into());
    }
    Ok(i64::from(i32::from_be_bytes([
        header[60], header[61], header[62], header[63],
    ])))
}

/// Recheck the pinned database while the caller holds the migration lock, before
/// the first read-write SQLite connection can touch a newer database or journal.
pub(crate) fn verify_before_write(
    path: &Path,
    database: &File,
    supported_schema: i64,
) -> Result<(), String> {
    reject_sidecars(path)?;
    let schema = read_schema_header(database, Environment::Development.product_application_id())?;
    if schema > supported_schema {
        return Err(format!(
            "项目数据库版本 {schema:03} 高于此程序支持的 {supported_schema:03}，请使用兼容版本打开。"
        ));
    }
    if schema != supported_schema {
        return Err("项目数据库版本已变化，请重新打开并核对版本。".into());
    }
    Ok(())
}

fn seed(ctx: &MigrationContext, title: &str) -> rusqlite::Result<()> {
    let mut db = Connection::open_with_flags(
        &ctx.database_path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.busy_timeout(Duration::from_millis(500))?;
    db.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON; PRAGMA synchronous=FULL;",
    )?;
    let journal: String = db.query_row("PRAGMA journal_mode=DELETE", [], |row| row.get(0))?;
    if !journal.eq_ignore_ascii_case("delete") {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let migration = &MIGRATIONS[0];
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(BASELINE)?;
    let now_ms: i64 = tx.query_row(
        "SELECT CAST(round(unixepoch('subsec')*1000) AS INTEGER)",
        [],
        |row| row.get(0),
    )?;
    tx.execute(
        "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,?2,?3,?3)",
        params![ctx.project_id, title, now_ms],
    )?;
    tx.pragma_update(None, "application_id", ctx.expected_application_id)?;
    tx.execute(
        "INSERT INTO schema_migrations
         (version,migration_name,checksum,applied_at,execution_state,app_version,notes)
         VALUES(?1,?2,?3,unixepoch(),'applied',?4,NULL)",
        params![
            migration.version,
            migration.name,
            migration.sha256,
            ctx.app_version.to_string()
        ],
    )?;
    tx.pragma_update(None, "user_version", migration.version)?;
    let integrity: String = tx.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if integrity != "ok" || tx.prepare("PRAGMA foreign_key_check")?.exists([])? {
        return Err(rusqlite::Error::InvalidQuery);
    }
    tx.commit()?;
    db.close().map_err(|(_, error)| error)
}

/// Only call for a new, empty selection. On failure leave the unpublished
/// database and any Runner backup intact for diagnosis. Never retry in place.
pub fn initialize(
    root: &Path,
    db_path: &Path,
    project_id: &str,
    title: &str,
) -> Result<(), String> {
    if title.trim().is_empty() || title.contains('\0') {
        return Err("请填写有效的项目名称。".into());
    }
    let ctx = context(root, db_path, project_id)?;
    let mut options = OpenOptions::new();
    options.create_new(true).read(true).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0x03); // FILE_SHARE_READ | FILE_SHARE_WRITE, no deletion
    }
    let file = options
        .open(db_path)
        .map_err(|_| "无法独占新建数据库，未覆盖已有文件。")?;
    seed(&ctx, title).map_err(|_| "项目数据库初始化未确认完成，请保留该文件夹。")?;
    let report = MigrationRunner::default()
        .migrate(&ctx)
        .map_err(migration_error)?;
    if report.from_version != 1
        || report.to_version != SCHEMA
        || report.integrity.version != SCHEMA
        || report.backup.is_none()
        || !report
            .applied
            .iter()
            .map(|step| step.migration.version)
            .eq(2..=SCHEMA)
    {
        return Err("项目数据库迁移记录不完整，请保留该文件夹。".into());
    }
    file.sync_all()
        .map_err(|_| "无法确认项目数据库已写入磁盘。")?;
    verify(root, db_path, project_id)
}

/// Existing Development databases only. Never migrate or recover on open.
pub fn verify(root: &Path, db_path: &Path, project_id: &str) -> Result<(), String> {
    let ctx = context(root, db_path, project_id)?;
    // Runner normally creates a missing lock even for inspection. Refuse that
    // case, and reject WAL before a read-only SQLite connection can create SHM.
    let lock = root.join(LOCK);
    for path in [lock.as_path(), db_path] {
        if !fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file()) {
            return Err("项目数据库或迁移锁文件缺失或异常。".into());
        }
    }
    let file = File::open(db_path).map_err(|_| "无法读取项目数据库文件头。")?;
    read_schema_header(&file, ctx.expected_application_id)?;
    let report = MigrationRunner::default()
        .verify(&ctx)
        .map_err(migration_error)?;
    if report.version != SCHEMA {
        return Err("项目数据库版本不匹配，打开时不会自动升级。".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_upgrade_distinguishes_the_backup_from_the_last_confirmed_step() {
        let message = migration_error(MigrationError {
            code: vss_migration_runner::ErrorCode::MigrationCommitUnknown,
            detail: "synthetic unconfirmed commit".into(),
            scope_violations: Vec::new(),
            backup: Some(Box::new(vss_migration_runner::Backup {
                backup_path: "合成备份/database.sqlite".into(),
                manifest_path: "合成备份/manifest.json".into(),
            })),
            backup_version: Some(4),
            last_confirmed_version: Some(5),
        });
        assert!(message.contains("最后确认的数据库版本为 005"));
        assert!(message.contains("实际写入结果仍需核对"));
        assert!(message.contains("004 版迁移前备份 合成备份/database.sqlite"));
    }

    #[test]
    fn before_write_rejects_changed_schema_and_preserves_a_recovery_sidecar() {
        let folder = tempfile::tempdir().unwrap();
        let database = folder.path().join("test.sqlite3");
        initialize(folder.path(), &database, "synthetic", "测试").unwrap();
        let open = || File::open(&database).unwrap();
        verify_before_write(&database, &open(), SCHEMA).unwrap();
        let original = fs::read(&database).unwrap();
        assert!(
            verify_before_write(&database, &open(), SCHEMA - 1)
                .unwrap_err()
                .contains("高于此程序")
        );
        let sidecar = folder.path().join("test.sqlite3-journal");
        fs::write(&sidecar, b"synthetic preserved evidence").unwrap();
        assert!(
            verify_before_write(&database, &open(), SCHEMA)
                .unwrap_err()
                .contains("数据库可能需要恢复")
        );
        assert_eq!(fs::read(sidecar).unwrap(), b"synthetic preserved evidence");
        assert_eq!(fs::read(database).unwrap(), original);
    }

    #[test]
    fn new_database_has_verified_lineage_and_reopens_without_upgrading() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let data = root.join("data");
        fs::create_dir(&data).unwrap();
        let path = data.join("创作.sqlite3");
        initialize(root, &path, "synthetic", "测试 ' 剧本").unwrap();
        verify(root, &path, "synthetic").unwrap();
        assert!(verify(root, &path, "other").is_err());
        let db = Connection::open(&path).unwrap();
        let title: String = db
            .query_row(
                "SELECT name FROM projects WHERE id='synthetic' AND typeof(created_at)='integer'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(title, "测试 ' 剧本");
        for migration in &MIGRATIONS {
            let exists: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=?1
                 AND migration_name=?2 AND checksum=?3 AND execution_state='applied'
                 AND app_version='0.1.0')",
                    params![migration.version, migration.name, migration.sha256],
                    |row| row.get(0),
                )
                .unwrap();
            assert!(exists);
        }
        drop(db);
        let pair = fs::read_dir(root.join("backups/pre-migration"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert!(pair.join("manifest.json").is_file());
        let original = pair.join("database.sqlite");
        let before = fs::read(&original).unwrap();
        assert!(verify(root, &original, "synthetic").is_err());
        assert_eq!(fs::read(&original).unwrap(), before);
    }

    #[test]
    fn rejects_overwrite_escapes_and_unresolved_sidecars() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("project");
        fs::create_dir(&root).unwrap();
        let outside = root.join("../outside.sqlite3");
        assert!(initialize(&root, &outside, "synthetic", "测试").is_err());
        assert!(!outside.exists());
        let path = root.join("test.sqlite3");
        let journal = root.join("test.sqlite3-journal");
        fs::write(&journal, b"preserve").unwrap();
        assert!(initialize(&root, &path, "synthetic", "测试").is_err());
        assert!(!path.exists());
        assert_eq!(fs::read(&journal).unwrap(), b"preserve");
        let existing = root.join("existing.sqlite3");
        fs::write(&existing, b"original").unwrap();
        assert!(initialize(&root, &existing, "synthetic", "测试").is_err());
        assert_eq!(fs::read(existing).unwrap(), b"original");
    }

    #[test]
    fn opening_never_recreates_a_missing_lock_or_accepts_a_foreign_header() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let path = root.join("test.sqlite3");
        initialize(root, &path, "synthetic", "测试").unwrap();
        let lock = root.join(LOCK);
        let saved = root.join("saved.lock");
        fs::rename(&lock, &saved).unwrap();
        assert!(verify(root, &path, "synthetic").is_err());
        assert!(!lock.exists());
        fs::rename(&saved, &lock).unwrap();
        let db = Connection::open(&path).unwrap();
        db.pragma_update(None, "application_id", 1234).unwrap();
        drop(db);
        let before = fs::read(&path).unwrap();
        assert!(verify(root, &path, "synthetic").is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}
