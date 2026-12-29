//! The Development writer never opens a managed/production package and never
//! grants access based on a path supplied by the webview.
mod annotations;
#[cfg(windows)]
mod asset_library;
#[cfg(windows)]
mod atlas;
#[cfg(windows)]
pub(crate) mod backup;
mod boards;
#[cfg(windows)]
mod business_api;
mod character_arcs;
mod characters;
mod curves;
mod events;
mod export;
#[cfg(windows)]
mod extensions;
mod history;
#[cfg(windows)]
mod interchange;
#[cfg(windows)]
mod maps;
mod narrative_diagnostics;
mod node_screenplays;
mod presentations;
mod project_search;
#[cfg(windows)]
mod project_workspaces;
#[cfg(windows)]
mod prompt_tasks;
pub(crate) mod replace;
mod shots;
pub(crate) mod structure;
mod timelines;
#[cfg(windows)]
mod work_relations;
pub(crate) mod works;
mod worldbook;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use crate::{
    binding::Binding,
    bootstrap,
    folder::{FolderGuard, verify_regular},
    ids,
    manuscripts::{self, Work},
    save,
};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

const MARKER: &str = "project.vss-dev.json";
const FORMAT: &str = "vss.desktop.writing.development";
const BUSY: &str = "项目正在另一个窗口中使用或不可写，请关闭占用它的程序后重试。";
const UNKNOWN: &str = "请选中本机 vss 创建的项目目录。不会在这里新建或覆盖文件。";
const MISMATCH: &str = "项目登记信息与磁盘不一致，已停止读写，请保留现有文件。";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: String,
    version: u32,
    project_id: String,
}

#[derive(Serialize)]
pub struct Summary {
    pub id: String,
    pub title: String,
    pub path: PathBuf,
}

impl From<&Binding> for Summary {
    fn from(b: &Binding) -> Self {
        Self {
            id: b.id.clone(),
            title: b.title.clone(),
            path: b.path.clone(),
        }
    }
}

#[derive(Serialize)]
pub struct ProjectView {
    #[serde(flatten)]
    pub summary: Summary,
    pub works: Vec<Work>,
    pub scripts: Vec<crate::documents::Entry>,
    #[serde(rename = "manuscriptDocuments")]
    pub manuscript_documents: Vec<crate::documents::Entry>,
    pub drafts: Vec<crate::checkpoints::Draft>,
    #[serde(rename = "creativeDrafts")]
    pub creative_drafts: Vec<crate::creative_recovery::Draft>,
}

/// One read transaction projects the catalog, both editors and recovery slots.
/// The caller supplies the native binding (or a test-only synthetic summary).
pub(crate) fn project_view(
    db: &Connection,
    summary: Summary,
    actor: &str,
) -> Result<ProjectView, String> {
    let project = &summary.id;
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    let (works, catalog) = manuscripts::list(&tx, project)?;
    let (scripts, manuscript_documents): (Vec<_>, Vec<_>) = catalog
        .into_iter()
        .filter(|d| !d.archived && d.kind != "assembly")
        .partition(|d| d.kind == "screenplay");
    for entry in &scripts {
        crate::screenplay::read_catalog_entry(&tx, project, entry)?;
    }
    let mut drafts = Vec::new();
    for work in &works {
        drafts.extend(crate::checkpoints::pending(&tx, project, actor, work)?);
    }
    let creative_drafts = crate::creative_recovery::pending(&tx, project, actor)?;
    tx.commit().map_err(save::sql_error)?;
    Ok(ProjectView {
        summary,
        works,
        scripts,
        manuscript_documents,
        drafts,
        creative_drafts,
    })
}

pub struct Project {
    // Drop the connection before releasing the native locks or directory pins.
    db: Connection,
    binding: Binding,
    directory: FolderGuard,
    data: FolderGuard,
    _database_file: File,
    _migration_lock: File,
    _manifest: File,
}

fn read_manifest(file: &File) -> Result<Manifest, String> {
    let mut bytes = vec![];
    file.take(4097)
        .read_to_end(&mut bytes)
        .map_err(|_| UNKNOWN)?;
    if bytes.len() > 4096 {
        return Err(UNKNOWN.into());
    }
    let meta: Manifest = serde_json::from_slice(&bytes).map_err(|_| UNKNOWN)?;
    if meta.format != FORMAT || meta.version != 1 || !ids::valid_id(&meta.project_id) {
        return Err(UNKNOWN.into());
    }
    Ok(meta)
}

fn marker_file(path: &Path, new: bool) -> Result<File, String> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(new);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        options
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    if !new {
        verify_regular(path).map_err(|_| UNKNOWN)?;
    }
    let file = options.open(path).map_err(|_| {
        if new {
            "无法新建项目。请使用可写的空目录，已有项目不会被覆盖。"
        } else {
            BUSY
        }
    })?;
    // Windows exclusive writer sharing holds throughout this session.
    Ok(file)
}

fn pin_database(path: &Path) -> Result<File, String> {
    verify_regular(path)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        options
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options.open(path).map_err(|_| MISMATCH.to_string())
}

fn read_write(path: &Path) -> Result<Connection, String> {
    // In particular, no CREATE: a missing document must never be replaced by an empty database.
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| "无法打开项目数据库，请核对目录和写入权限。")?;
    if db.is_readonly(rusqlite::MAIN_DB).map_err(|_| BUSY)? {
        return Err(BUSY.into());
    }
    db.busy_timeout(Duration::from_millis(850))
        .map_err(|_| BUSY)?;
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON; PRAGMA synchronous=FULL; PRAGMA trusted_schema=OFF;")
        .map_err(|_| "无法设置项目数据库写入保护。")?;
    Ok(db)
}

impl Project {
    #[cfg(windows)]
    pub fn create(profile: &Path, directory: FolderGuard, title: &str) -> Result<Self, String> {
        let title = ids::title(title)?;
        directory.require_creation_access()?;
        let root = directory.path();
        if root.parent().is_none()
            || fs::read_dir(root)
                .map_err(|_| "无法读取该目录。")?
                .next()
                .is_some()
        {
            return Err("请选择一个空文件夹。此处已有内容，未写入任何文件。".into());
        }
        let id = ids::new_id()?;
        // Reserve the chosen root exclusively, and use only private, fixed names.
        // An interrupted creation is not a valid project. Never erase or repair
        // an unfamiliar directory on the user's behalf.
        let mut marker = marker_file(&root.join(MARKER), true)?;
        let data_dir = root.join("data");
        fs::create_dir(&data_dir).map_err(|_| "无法创建数据目录，请保留现场并换一个空目录。")?;
        let data = FolderGuard::open(&data_dir)?;
        let db_path = data_dir.join("project.sqlite3");
        let report = bootstrap::development::initialize(&directory, &id, &title)?;
        if report.to_version != vss_migration_runner::DESKTOP_MAXIMUM_SCHEMA
            || report.backup.is_none()
        {
            return Err("项目初始化未完成。请保留该目录，勿在此重试。".into());
        }
        let database = pin_database(&db_path)?;
        directory.verify()?;
        let descriptor = Manifest {
            format: FORMAT.into(),
            version: 1,
            project_id: id.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&descriptor).map_err(|_| MISMATCH)?;
        marker
            .write_all(&bytes)
            .and_then(|()| marker.sync_all())
            .map_err(|_| "项目未完整建立。请保留该目录，不要覆盖其中的文件。")?;
        let native = Binding::register(profile, root, &db_path, &id, &title)?;
        Self::activate(directory, data, database, marker, native)
    }

    #[cfg(windows)]
    pub fn open(
        profile: &Path,
        directory: FolderGuard,
        expected: Option<&str>,
    ) -> Result<Self, String> {
        directory.verify()?;
        let root = directory.path();
        let marker = marker_file(&root.join(MARKER), false)?;
        let manifest = read_manifest(&marker)?;
        if expected.is_some_and(|id| id != manifest.project_id) {
            return Err(MISMATCH.into());
        }
        let native = Binding::read(profile, &manifest.project_id)?;
        let data = FolderGuard::open(&root.join("data"))?;
        let db_path = data.path().join("project.sqlite3");
        let database = pin_database(&db_path)?;
        native.verify(root, &db_path)?;
        verify_regular(&root.join(".vss-migration.lock"))?;
        // Verify registration, identities and schema. Never migrate merely by opening.
        let verified = bootstrap::development::verify(profile, &directory, &native.id)?;
        if verified != vss_migration_runner::DESKTOP_MAXIMUM_SCHEMA {
            return Err(format!("VSS_UPGRADE_REQUIRED:{}:{verified}", native.id));
        }
        Self::activate(directory, data, database, marker, native)
    }

    fn activate(
        directory: FolderGuard,
        data: FolderGuard,
        file: File,
        marker: File,
        binding: Binding,
    ) -> Result<Self, String> {
        let db_path = data.path().join("project.sqlite3");
        binding.verify(directory.path(), &db_path)?;
        let lock = directory.path().join(".vss-migration.lock");
        verify_regular(&lock)?;
        let mut options = OpenOptions::new();
        options.read(true).write(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{
                FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
            };
            options
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        }
        let migration_lock = options.open(&lock).map_err(|_| BUSY)?;
        verify_regular(&lock)?;
        migration_lock.try_lock().map_err(|_| BUSY)?;
        bootstrap::verify_before_write(
            &db_path,
            &file,
            vss_migration_runner::DESKTOP_MAXIMUM_SCHEMA,
        )?;
        let db = read_write(&db_path)?;
        let current = Self {
            db,
            binding,
            directory,
            data,
            _database_file: file,
            _manifest: marker,
            _migration_lock: migration_lock,
        };
        current.verify()?;
        Ok(current)
    }

    fn verify(&self) -> Result<(), String> {
        self.directory.verify()?;
        self.data.verify()?;
        self.binding.verify(
            self.directory.path(),
            &self.data.path().join("project.sqlite3"),
        )?;
        let ok: bool = self
            .db
            .query_row(
                "SELECT (SELECT application_id FROM pragma_application_id) = ?1
             AND (SELECT user_version FROM pragma_user_version)=?4
             AND (SELECT count(*) FROM projects WHERE deleted_at IS NULL)=1
             AND EXISTS(SELECT 1 FROM projects WHERE id=?2 AND name=?3 AND deleted_at IS NULL)",
                rusqlite::params![
                    vss_migration_runner::Environment::Development.product_application_id(),
                    self.binding.id,
                    self.binding.title,
                    vss_migration_runner::DESKTOP_MAXIMUM_SCHEMA
                ],
                |row| row.get(0),
            )
            .map_err(|error| match error.sqlite_error_code() {
                Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) => {
                    "PROJECT_BUSY"
                }
                _ => MISMATCH,
            })?;
        if !ok {
            return Err(MISMATCH.into());
        }
        Ok(())
    }

    pub fn id(&self) -> &str {
        &self.binding.id
    }
    pub fn authorize(&self, profile: &Path) -> Result<(), String> {
        let recent = Binding::read(profile, self.id())?;
        if recent.actor != self.binding.actor || recent.title != self.binding.title {
            return Err(MISMATCH.into());
        }
        recent.verify(
            self.directory.path(),
            &self.data.path().join("project.sqlite3"),
        )
    }

    pub fn view(&self) -> Result<ProjectView, String> {
        self.verify()?;
        let view = project_view(&self.db, Summary::from(&self.binding), &self.binding.actor)?;
        self.verify()?;
        Ok(view)
    }

    pub(crate) fn current_work(&self, doc: &str) -> Result<Work, String> {
        manuscripts::get(&self.db, self.id(), doc)
    }

    pub fn create_work(&mut self, name: &str, command: &str) -> Result<Work, String> {
        if !ids::valid_id(command) {
            return Err("无效的命令编号。".into());
        }
        if name.trim().chars().count() > 100 {
            return Err("作品名最多 100 个字符。".into());
        }
        self.verify()?;
        let work = save::create_work(
            &mut self.db,
            &self.binding.id,
            &self.binding.actor,
            name,
            command,
        )?;
        self.verify()?;
        Ok(work)
    }

    pub fn import_manuscript(&mut self, request: &save::ImportManuscript) -> Result<Work, String> {
        self.verify()?;
        let work =
            save::import_manuscript(&mut self.db, &self.binding.id, &self.binding.actor, request)?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(work)
    }

    pub fn check_save(
        &mut self,
        doc: &str,
        chapter: Option<&str>,
        revision: i64,
        text: &str,
        command: &str,
        previous: &str,
    ) -> Result<bool, String> {
        self.verify()?;
        save::check(
            &mut self.db,
            &self.binding.id,
            &self.binding.actor,
            save::Edit {
                document: doc,
                chapter,
                expected: revision,
                text,
                command,
            },
            previous,
        )
    }

    pub fn save_text(
        &mut self,
        doc: &str,
        revision: i64,
        text: &str,
        command: &str,
    ) -> Result<i64, String> {
        self.write_edit(save::Edit {
            document: doc,
            chapter: None,
            expected: revision,
            text,
            command,
        })
    }

    pub fn save_chapter(
        &mut self,
        doc: &str,
        chapter: &str,
        revision: i64,
        text: &str,
        command: &str,
    ) -> Result<i64, String> {
        self.write_edit(save::Edit {
            document: doc,
            chapter: Some(chapter),
            expected: revision,
            text,
            command,
        })
    }

    fn write_edit(&mut self, edit: save::Edit<'_>) -> Result<i64, String> {
        self.verify()?;
        let saved = save::save(&mut self.db, &self.binding.id, &self.binding.actor, edit)?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(saved)
    }

    pub fn edit_chapters(
        &mut self,
        doc: &str,
        expected: i64,
        id: &str,
        action: &crate::chapters::ChapterAction,
        command: &str,
    ) -> Result<crate::chapters::ChapterResult, String> {
        self.verify()?;
        let updated = crate::chapters::edit(
            &mut self.db,
            &self.binding.id,
            &self.binding.actor,
            crate::chapters::Request {
                document: doc,
                expected,
                id,
                action,
                command,
            },
        )?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(updated)
    }
}

impl Project {
    pub(crate) fn script(&self, document: &str) -> Result<crate::screenplay::Snapshot, String> {
        self.verify()?;
        crate::screenplay::get(&self.db, self.id(), document)
    }
    pub(crate) fn create_script(
        &mut self,
        work: &str,
        title: &str,
        command: &str,
    ) -> Result<crate::screenplay::Snapshot, String> {
        self.verify()?;
        let result = crate::screenplay::create(
            &mut self.db,
            &self.binding.id,
            &self.binding.actor,
            work,
            title,
            command,
        )?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(result)
    }
    pub(crate) fn save_script(
        &mut self,
        request: &crate::screenplay::Request,
    ) -> Result<crate::screenplay::Receipt, String> {
        self.verify()?;
        crate::screenplay::save(&mut self.db, &self.binding.id, &self.binding.actor, request)?;
        crate::screenplay::check(&mut self.db, &self.binding.id, &self.binding.actor, request)?
            .ok_or_else(|| "MIGRATION_COMMIT_UNKNOWN".into())
    }
    pub(crate) fn check_script(
        &mut self,
        request: &crate::screenplay::Request,
    ) -> Result<Option<crate::screenplay::Receipt>, String> {
        self.verify()?;
        crate::screenplay::check(&mut self.db, &self.binding.id, &self.binding.actor, request)
    }
}

impl Project {
    pub(crate) fn assemblies(&self, work: &str) -> Result<crate::assembly::Catalog, String> {
        self.verify()?;
        crate::assembly::list(&self.db, self.id(), work)
    }
    pub(crate) fn assembly_history(
        &self,
        work: &str,
        document: &str,
    ) -> Result<Vec<crate::assembly::history::Version>, String> {
        self.verify()?;
        crate::assembly::history::list(&self.db, self.id(), work, document)
    }
    pub(crate) fn save_assembly(
        &mut self,
        request: &crate::assembly::Request,
    ) -> Result<crate::assembly::Saved, String> {
        self.verify()?;
        let result =
            crate::assembly::save(&mut self.db, &self.binding.id, &self.binding.actor, request)?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(result)
    }
    pub(crate) fn variants(&self, work: &str) -> Result<crate::variants::Catalog, String> {
        self.verify()?;
        let tx = self.db.unchecked_transaction().map_err(save::sql_error)?;
        let result = crate::variants::list(&tx, self.id(), work)?;
        tx.commit().map_err(save::sql_error)?;
        Ok(result)
    }
    pub(crate) fn variant_origin(
        &self,
        request: &crate::variants::origins::Request,
    ) -> Result<crate::variants::origins::Inspection, String> {
        self.verify()?;
        let tx = self.db.unchecked_transaction().map_err(save::sql_error)?;
        let result = crate::variants::origins::inspect(&tx, self.id(), request)?;
        tx.commit().map_err(save::sql_error)?;
        Ok(result)
    }
    pub(crate) fn variant_history(
        &self,
        work: &str,
        id: &str,
    ) -> Result<Vec<crate::variants::Version>, String> {
        self.verify()?;
        let tx = self.db.unchecked_transaction().map_err(save::sql_error)?;
        let result = crate::variants::history(&tx, self.id(), work, id)?;
        tx.commit().map_err(save::sql_error)?;
        Ok(result)
    }
    pub(crate) fn create_node_screenplay(
        &mut self,
        request: &crate::screenplay::node::Create,
    ) -> Result<crate::screenplay::Snapshot, String> {
        self.verify()?;
        let result = crate::screenplay::node::create(
            &mut self.db,
            &self.binding.id,
            &self.binding.actor,
            request,
        )?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(result)
    }
    pub(crate) fn create_variant(
        &mut self,
        request: &crate::variants::Create,
    ) -> Result<crate::variants::Variant, String> {
        self.verify()?;
        let result =
            crate::variants::create(&mut self.db, &self.binding.id, &self.binding.actor, request)?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(result)
    }
    pub(crate) fn save_variant(
        &mut self,
        request: &crate::variants::Edit,
    ) -> Result<crate::variants::Variant, String> {
        self.verify()?;
        let result =
            crate::variants::save(&mut self.db, &self.binding.id, &self.binding.actor, request)?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(result)
    }
    pub(crate) fn check_variant(
        &mut self,
        request: &crate::variants::Edit,
    ) -> Result<Option<crate::variants::Variant>, String> {
        self.verify()?;
        crate::variants::check(&mut self.db, &self.binding.id, &self.binding.actor, request)
    }
    pub(crate) fn primary_variant(
        &mut self,
        request: &crate::variants::Primary,
    ) -> Result<crate::variants::Variant, String> {
        self.verify()?;
        let result =
            crate::variants::primary(&mut self.db, &self.binding.id, &self.binding.actor, request)?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(result)
    }
}

impl Project {
    pub(crate) fn creative_drafts(&self) -> Result<Vec<crate::creative_recovery::Draft>, String> {
        self.verify()?;
        let tx = self.db.unchecked_transaction().map_err(save::sql_error)?;
        let result = crate::creative_recovery::pending(&tx, self.id(), &self.binding.actor)?;
        tx.commit().map_err(save::sql_error)?;
        Ok(result)
    }
    pub(crate) fn stage_creative(
        &mut self,
        request: &crate::creative_recovery::Stage,
    ) -> Result<(), String> {
        self.verify()?;
        crate::creative_recovery::stage(
            &mut self.db,
            &self.binding.id,
            &self.binding.actor,
            request,
        )?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN".into())
    }
    pub(crate) fn resolve_creative(
        &mut self,
        request: &crate::creative_recovery::Resolve,
    ) -> Result<ProjectView, String> {
        self.verify()?;
        crate::creative_recovery::resolve(
            &mut self.db,
            &self.binding.id,
            &self.binding.actor,
            request,
        )?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        self.view()
    }
    pub(crate) fn script_history(
        &self,
        work: &str,
        document: &str,
    ) -> Result<Vec<crate::screenplay_history::Version>, String> {
        self.verify()?;
        let tx = self.db.unchecked_transaction().map_err(save::sql_error)?;
        let result = crate::screenplay_history::list(&tx, self.id(), work, document)?;
        tx.commit().map_err(save::sql_error)?;
        Ok(result)
    }
    pub(crate) fn restore_script(
        &mut self,
        request: &crate::screenplay_history::Restore,
    ) -> Result<crate::screenplay::Snapshot, String> {
        self.verify()?;
        let result = crate::screenplay_history::restore(
            &mut self.db,
            &self.binding.id,
            &self.binding.actor,
            request,
        )?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(result)
    }
}

impl Project {
    pub(crate) fn merge_sources(
        &self,
        request: &crate::advanced_history::SourceRequest,
    ) -> Result<crate::advanced_history::Sources, String> {
        self.verify()?;
        let tx = self.db.unchecked_transaction().map_err(save::sql_error)?;
        let result = crate::advanced_history::sources(&tx, self.id(), request)?;
        tx.commit().map_err(save::sql_error)?;
        Ok(result)
    }
    pub(crate) fn merge_preview(
        &self,
        request: &crate::advanced_history::Selection,
    ) -> Result<crate::advanced_history::Plan, String> {
        self.verify()?;
        let tx = self.db.unchecked_transaction().map_err(save::sql_error)?;
        let result = crate::advanced_history::preview(&tx, self.id(), request)?;
        tx.commit().map_err(save::sql_error)?;
        Ok(result)
    }
    pub(crate) fn merge_review(
        &self,
        request: &crate::advanced_history::ReviewRequest,
    ) -> Result<crate::advanced_history::Review, String> {
        self.verify()?;
        let tx = self.db.unchecked_transaction().map_err(save::sql_error)?;
        let result = crate::advanced_history::review(&tx, self.id(), request)?;
        tx.commit().map_err(save::sql_error)?;
        Ok(result)
    }
    pub(crate) fn merge_current(
        &self,
        target: &crate::advanced_history::Target,
    ) -> Result<crate::advanced_history::Outcome, String> {
        self.verify()?;
        let tx = self.db.unchecked_transaction().map_err(save::sql_error)?;
        let result = crate::advanced_history::current(&tx, self.id(), target)?;
        tx.commit().map_err(save::sql_error)?;
        Ok(result)
    }
    pub(crate) fn merge_commit(
        &mut self,
        request: &crate::advanced_history::Commit,
    ) -> Result<crate::advanced_history::Outcome, String> {
        self.verify()?;
        let result = crate::advanced_history::commit(
            &mut self.db,
            &self.binding.id,
            &self.binding.actor,
            request,
        )?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(result)
    }
}

impl Project {
    pub(crate) fn history_pack_list(
        &self,
        target: &crate::history_pack::Target,
        before: Option<i64>,
    ) -> Result<crate::history_pack::Listing, String> {
        self.verify()?;
        let tx = self.db.unchecked_transaction().map_err(save::sql_error)?;
        let result = crate::history_pack::list(&tx, self.id(), target, before)?;
        tx.commit().map_err(save::sql_error)?;
        self.verify()?;
        Ok(result)
    }
    pub(crate) fn history_pack_build(
        &self,
        request: &crate::history_pack::Request,
        flag: &std::sync::atomic::AtomicBool,
    ) -> Result<crate::history_pack::Package, String> {
        self.verify()?;
        let tx = self.db.unchecked_transaction().map_err(save::sql_error)?;
        let result = crate::history_pack::build(&tx, self.id(), request, flag)?;
        tx.commit().map_err(save::sql_error)?;
        self.verify()?;
        Ok(result)
    }
    pub(crate) fn history_pack_compare(
        &self,
        package: &crate::history_pack::Package,
        flag: &std::sync::atomic::AtomicBool,
    ) -> Result<crate::history_pack::Comparison, String> {
        self.verify()?;
        let tx = self.db.unchecked_transaction().map_err(save::sql_error)?;
        let result = crate::history_pack::compare(&tx, self.id(), package, flag)?;
        tx.commit().map_err(save::sql_error)?;
        self.verify()?;
        Ok(result)
    }
}
