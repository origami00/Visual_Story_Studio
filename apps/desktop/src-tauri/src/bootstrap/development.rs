//! Explicit candidate upgrade of a closed, registered Development project.
//! A01 must connect this through a separate migration action, never normal open.
use super::*;
use crate::{
    binding::Binding,
    folder::{FolderGuard, verify_regular},
};
use vss_migration_runner::{ErrorCode, desktop_development};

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

impl<'a> Pinned<'a> {
    fn open(
        profile: &'a Path,
        directory: &'a FolderGuard,
        project_id: &str,
    ) -> Result<Self, String> {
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
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Deny writes/deletes to the descriptor. An activated project owns
            // a write handle and therefore cannot enter this closed-project path.
            options.share_mode(1).custom_flags(0x0020_0000);
        }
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
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(3);
        }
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
            if fresh.actor != self.binding.actor || fresh.title != self.binding.title {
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
    let pinned = Pinned::open(profile, directory, project_id)?;
    let ctx = context(
        directory.path(),
        &pinned.data.path().join("project.sqlite3"),
        &pinned.binding.id,
    )?;
    desktop_development::verify(&ctx, || pinned.revalidate())
        .map(|report| report.version)
        .map_err(migration_error)
}

pub(crate) fn migrate(
    profile: &Path,
    directory: &FolderGuard,
    project_id: &str,
) -> Result<vss_migration_runner::MigrationReport, String> {
    let pinned = Pinned::open(profile, directory, project_id)?;
    let ctx = context(
        directory.path(),
        &pinned.data.path().join("project.sqlite3"),
        &pinned.binding.id,
    )?;
    desktop_development::migrate(&ctx, || pinned.revalidate()).map_err(migration_error)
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
        assert!(migrate(&profile, &selected, &id).is_err());
        drop(project);
        let registration = profile.join(format!("{id}.dev-project.json"));
        let before = fs::read(&registration).unwrap();
        let report = migrate(&profile, &selected, &id).unwrap();
        assert_eq!((report.from_version, report.to_version), (4, 5));
        assert!(report.backup.is_some());
        assert_eq!(verify(&profile, &selected, &id).unwrap(), 5);
        assert_eq!(before, fs::read(registration).unwrap());
        Binding::read(&profile, &id)
            .unwrap()
            .verify(&root, &root.join("data/project.sqlite3"))
            .unwrap();
        let copied = temp.path().join("unregistered");
        fs::create_dir(&copied).unwrap();
        assert!(migrate(&profile, &FolderGuard::open(&copied).unwrap(), &id).is_err());
    }
}
