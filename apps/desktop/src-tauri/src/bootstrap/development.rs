//! Explicit candidate upgrade of a closed, registered Development project.
//! A01 must connect this through a separate migration action, never normal open.
use super::*;
use crate::{
    binding::Binding,
    folder::{FolderGuard, verify_regular},
};
use vss_migration_runner::{ErrorCode, desktop_development};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

const INVALID: &str =
    "开发项目迁移检查失败；请保留原项目和迁移备份，不会自动重新绑定或覆盖数据库。";

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Descriptor {
    format: String,
    version: u32,
    project_id: String,
}

struct Pinned<'a> {
    directory: &'a FolderGuard,
    data: FolderGuard,
    binding: Binding,
    profile: &'a Path,
    _marker: fs::File,
    _database: fs::File,
}

enum Access {
    Verify,
    Prepare,
    Migrate,
}

impl<'a> Pinned<'a> {
    fn open(
        profile: &'a Path,
        directory: &'a FolderGuard,
        project_id: &str,
        access: Access,
    ) -> Result<Self, String> {
        use std::os::windows::fs::OpenOptionsExt;
        directory.verify()?;
        let binding = Binding::read(profile, project_id)?;
        let data = FolderGuard::open(&directory.path().join("data"))?;
        let database = data.path().join("project.sqlite3");
        binding.verify(directory.path(), &database)?;
        let marker_path = directory.path().join("project.vss-dev.json");
        verify_regular(&marker_path)?;
        verify_regular(&database)?;
        verify_regular(&directory.path().join(LOCK))?;
        let mut options = OpenOptions::new();
        // Ordinary open already owns a descriptor writer. Both stages of an
        // explicit upgrade require a closed project.
        let shared = FILE_SHARE_READ | FILE_SHARE_WRITE;
        options
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(match access {
                Access::Verify => shared,
                Access::Prepare | Access::Migrate => FILE_SHARE_READ,
            });
        let marker = options
            .open(&marker_path)
            .map_err(|_| "请先关闭正在使用的项目，再明确执行开发项目迁移。")?;
        let mut bytes = Vec::new();
        (&marker)
            .take(4097)
            .read_to_end(&mut bytes)
            .map_err(|_| INVALID)?;
        if bytes.len() > 4096 {
            return Err(INVALID.into());
        }
        let descriptor: Descriptor = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
        if descriptor.format != "vss.desktop.writing.development"
            || descriptor.version != 1
            || descriptor.project_id != binding.id
        {
            return Err(INVALID.into());
        }
        // Bind the digest to the very same read-only preflight. Release the
        // write exclusion before asking the user, then validate the digest
        // under BEGIN IMMEDIATE when applying the reviewed plan.
        options.share_mode(match access {
            Access::Prepare => FILE_SHARE_READ,
            Access::Verify | Access::Migrate => shared,
        });
        let database_file = options.open(&database).map_err(|_| INVALID)?;
        let pinned = Self {
            directory,
            data,
            binding,
            profile,
            _marker: marker,
            _database: database_file,
        };
        pinned.revalidate().map_err(migration_error)?;
        Ok(pinned)
    }

    fn revalidate(&self) -> std::result::Result<(), MigrationError> {
        let check = || -> Result<(), String> {
            self.directory.verify()?;
            self.data.verify()?;
            let fresh = Binding::read(self.profile, &self.binding.id)?;
            if fresh != self.binding {
                return Err(INVALID.into());
            }
            fresh.verify(
                self.directory.path(),
                &self.data.path().join("project.sqlite3"),
            )
        };
        check().map_err(|_| MigrationError {
            code: ErrorCode::DatabaseIdentityMismatch,
            detail: "native Development registration changed".into(),
            scope_violations: Vec::new(),
            backup: None,
            backup_version: None,
            last_confirmed_version: None,
        })
    }
}

pub(crate) fn verify(
    profile: &Path,
    directory: &FolderGuard,
    project_id: &str,
) -> Result<i64, String> {
    let pinned = Pinned::open(profile, directory, project_id, Access::Verify)?;
    let ctx = context(
        directory.path(),
        &pinned.data.path().join("project.sqlite3"),
        &pinned.binding.id,
    )?;
    desktop_development::verify(&ctx, || pinned.revalidate())
        .map(|report| report.version)
        .map_err(migration_error)
}

pub(crate) fn prepare_upgrade(
    profile: &Path,
    directory: &FolderGuard,
    binding: &Binding,
) -> Result<desktop_development::UpgradeSource, String> {
    let _registration = binding.pin_current(profile)?;
    let pinned = Pinned::open(profile, directory, &binding.id, Access::Prepare)?;
    let ctx = context(
        directory.path(),
        &pinned.data.path().join("project.sqlite3"),
        &binding.id,
    )?;
    desktop_development::prepare_upgrade(&ctx, &binding.title, || pinned.revalidate()).map_err(
        |error| match error.code {
            ErrorCode::DatabaseIdentityMismatch => {
                "项目数据库与本机登记不符。请保留项目目录及登记，重新诊断后再打开。".into()
            }
            ErrorCode::DocumentWorkScopeInvalid => {
                "项目中的作品与内容关联未通过升级检查。请保留完整项目和登记，不要改动数据库。"
                    .into()
            }
            ErrorCode::MigrationContextInvalid => {
                "无法确认当前项目适用本次升级。请保留项目目录，重新诊断并核对版本。".into()
            }
            _ => migration_error(error),
        },
    )
}

pub(crate) fn migrate_confirmed(
    profile: &Path,
    directory: &FolderGuard,
    project_id: &str,
    from: i64,
    sha256: &str,
) -> Result<vss_migration_runner::MigrationReport, String> {
    let pinned = Pinned::open(profile, directory, project_id, Access::Migrate)?;
    let ctx = context(
        directory.path(),
        &pinned.data.path().join("project.sqlite3"),
        &pinned.binding.id,
    )?;
    desktop_development::migrate_confirmed(&ctx, from, sha256, || pinned.revalidate())
        .map_err(migration_error)
}

/// Project::create only: caller owns the newly-created marker, empty data
/// directory and root pins. No registration exists until this succeeds.
pub(crate) fn initialize(
    directory: &FolderGuard,
    project_id: &str,
    title: &str,
) -> Result<vss_migration_runner::MigrationReport, String> {
    directory.verify()?;
    let marker = directory.path().join("project.vss-dev.json");
    verify_regular(&marker)?;
    // Project::create reserves an empty descriptor before initialization and
    // writes its identity only after all initialization succeeds.
    if fs::metadata(&marker).map_err(|_| INVALID)?.len() != 0 {
        return Err(INVALID.into());
    }
    let data = FolderGuard::open(&directory.path().join("data"))?;
    if fs::read_dir(data.path())
        .map_err(|_| INVALID)?
        .next()
        .is_some()
    {
        return Err(INVALID.into());
    }
    let database = data.path().join("project.sqlite3");
    super::initialize(directory.path(), &database, project_id, title)?;
    verify_regular(&database)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(3).custom_flags(0x0020_0000);
    }
    let _database = options.open(&database).map_err(|_| INVALID)?;
    let ctx = context(directory.path(), &database, project_id)?;
    desktop_development::migrate(&ctx, || {
        directory
            .verify()
            .and_then(|()| data.verify())
            .and_then(|()| verify_regular(&database))
            .map_err(|_| MigrationError {
                code: ErrorCode::DatabaseIdentityMismatch,
                detail: "new Development project identity changed".into(),
                scope_violations: Vec::new(),
                backup: None,
                backup_version: None,
                last_confirmed_version: None,
            })
    })
    .map_err(migration_error)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::project::Project;

    #[test]
    fn candidate_upgrade_requires_closed_registered_project_and_preserves_binding() {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("profile");
        let root = temp.path().join("合成项目");
        fs::create_dir(&profile).unwrap();
        fs::create_dir(&root).unwrap();
        let project = Project::create(&profile, FolderGuard::open(&root).unwrap(), "测试").unwrap();
        let id = project.id().to_owned();
        let selected = FolderGuard::open(&root).unwrap();
        assert!(migrate_confirmed(&profile, &selected, &id, 4, "").is_err());
        let source_version: i64 = Connection::open_with_flags(
            root.join("data/project.sqlite3"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap()
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
        drop(project);
        let registration = profile.join(format!("{id}.dev-project.json"));
        let before = fs::read(&registration).unwrap();
        let digest = format!(
            "{:x}",
            Sha256::digest(fs::read(root.join("data/project.sqlite3")).unwrap())
        );
        let report = migrate_confirmed(&profile, &selected, &id, source_version, &digest).unwrap();
        assert_eq!(
            (report.from_version, report.to_version),
            (source_version, desktop_development::MAXIMUM_SCHEMA)
        );
        assert_eq!(
            report.backup.is_some(),
            source_version < desktop_development::MAXIMUM_SCHEMA
        );
        assert_eq!(
            verify(&profile, &selected, &id).unwrap(),
            desktop_development::MAXIMUM_SCHEMA
        );
        assert_eq!(before, fs::read(registration).unwrap());
        Binding::read(&profile, &id)
            .unwrap()
            .verify(&root, &root.join("data/project.sqlite3"))
            .unwrap();
        let copied = temp.path().join("unregistered");
        fs::create_dir(&copied).unwrap();
        assert!(
            migrate_confirmed(
                &profile,
                &FolderGuard::open(&copied).unwrap(),
                &id,
                source_version,
                &digest
            )
            .is_err()
        );
    }

    #[test]
    fn new_project_candidate_initialization_never_enrolls_or_overwrites() {
        let temp = tempfile::tempdir().unwrap();
        let directory = FolderGuard::open(temp.path()).unwrap();
        fs::create_dir(temp.path().join("data")).unwrap();
        let _marker = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(temp.path().join("project.vss-dev.json"))
            .unwrap();
        let report = initialize(
            &directory,
            "79dcf915-3dd4-4d53-806c-bb7f8b95aa81",
            "新建合成项目",
        )
        .unwrap();
        assert_eq!(
            (report.from_version, report.to_version),
            (4, desktop_development::MAXIMUM_SCHEMA)
        );
        assert!(report.backup.is_some());
        let before = fs::read(temp.path().join("data/project.sqlite3")).unwrap();
        assert!(
            initialize(
                &directory,
                "79dcf915-3dd4-4d53-806c-bb7f8b95aa81",
                "覆盖被拒绝"
            )
            .is_err()
        );
        assert_eq!(
            fs::read(temp.path().join("data/project.sqlite3")).unwrap(),
            before
        );
        assert!(temp.path().read_dir().unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".dev-project.json")
        }));
    }
}
