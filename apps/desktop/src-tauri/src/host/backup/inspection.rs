//! Independent, native-only read access to registered preservation copies.
//! No Project::open, Binding::register, managed-host adoption or activation.
use super::*;
use crate::{
    binding::Binding,
    host::{Store, owner},
    project::backup::{self, VerifiedBundle},
    recovery_read,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, io::ErrorKind, path::Path};
const STALE: &str = "RECOVERY_COPY_STALE";
const BLOCKED: &str = "这是本机登记的保全副本，只提供独立核验、只读文本检查和另存。桌面 v1 没有恢复代次协议，不能激活、替换或重新登记原项目。";
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Source {
    pub project_id: String,
    pub backup_id: String,
    pub copy_token: Option<String>,
    pub context_hash: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SourceEntry {
    report: Report,
    context_hash: String,
    eligible: bool,
    diagnostic: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Sources {
    project_id: String,
    title: String,
    entries: Vec<SourceEntry>,
    can_activate: bool,
    diagnostic: &'static str,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Overview {
    report: Report,
    context_hash: String,
    read_only: bool,
    can_activate: bool,
    diagnostic: &'static str,
    content: recovery_read::Catalog,
}
#[derive(Clone, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Read {
    Catalog {
        after: Option<String>,
    },
    Units {
        state: recovery_read::State,
        after: Option<String>,
    },
    Versions {
        target: recovery_read::Target,
        before: Option<i64>,
    },
    Text {
        selection: recovery_read::Selection,
        start: usize,
    },
}
fn seal(value: &impl Serialize) -> Result<String, String> {
    let bytes = serde_jcs::to_vec(value).map_err(|_| STALE)?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}
struct Context {
    binding: Binding,
    entry: storage::Record,
    hash: String,
}
fn context(profile: &Path, project: &str, backup: &str) -> Result<Context, String> {
    // Reading this native record does not access the registered project's drive.
    let binding = Binding::read(profile, project)?;
    let catalog = storage::load(profile, project)?;
    let entry = catalog.entry(backup)?.clone();
    let hash = seal(
        &json!({"schema":"vss.readonly-preservation-context.v1","binding":binding,"entry":entry}),
    )?;
    Ok(Context {
        binding,
        entry,
        hash,
    })
}
fn selected(profile: &Path, source: &Source) -> Result<Context, String> {
    let context = context(profile, &source.project_id, &source.backup_id)?;
    if context.hash != source.context_hash || context.entry.report.manifest_sha256.is_none() {
        return Err(STALE.into());
    }
    Ok(context)
}
fn opened(
    state: &BackupState,
    source: &Source,
    context: &Context,
) -> Result<Arc<FolderGuard>, String> {
    if let Some(token) = &source.copy_token {
        state.token(token, &source.project_id, Purpose::Inspect)
    } else {
        Ok(Arc::new(context.entry.directory.open()?))
    }
}
fn verify_copy(
    folder: &FolderGuard,
    context: &Context,
    flag: &AtomicBool,
) -> Result<VerifiedBundle, String> {
    let expected = context
        .entry
        .report
        .manifest_sha256
        .as_deref()
        .ok_or(STALE)?;
    let checked = backup::verify_preservation(folder, &context.binding.id, Some(expected), flag)?;
    let mut report: Report = checked.report.clone().into();
    // A restored copy has a new native location, so compare every sealed content
    // property separately from path. Neither location becomes a writable binding.
    report.path = context.entry.report.path.clone();
    if report != context.entry.report {
        return Err(STALE.into());
    }
    Ok(checked)
}
fn with_copy<T>(
    s: &Store,
    state: &BackupState,
    source: &Source,
    flag: &AtomicBool,
    action: impl FnOnce(&recovery_read::Reader<'_>) -> Result<T, String>,
) -> Result<T, String> {
    check(flag)?;
    let context = selected(s.profile.path(), source)?;
    let folder = opened(state, source, &context)?;
    let checked = verify_copy(&folder, &context, flag)?;
    let reader = recovery_read::Reader::new(&checked.db, &context.binding.id)?;
    let result = action(&reader)?;
    check(flag)?;
    checked.revalidate(&folder, flag)?;
    if selected(s.profile.path(), source)?.hash != context.hash {
        return Err(STALE.into());
    }
    Ok(result)
}
/// Native library entry; no active Project or original database is required.
#[tauri::command]
pub(crate) async fn recovery_copy_sources(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
) -> Result<Sources, String> {
    owner(&window)?;
    store.run(move|s|{
  let binding=Binding::read(s.profile.path(),&project_id)?;let catalog=storage::load(s.profile.path(),&project_id)?;
  let mut entries=vec![];for entry in catalog.entries {let hash=seal(&json!({"schema":"vss.readonly-preservation-context.v1","binding":binding,"entry":entry}))?;let eligible=entry.report.manifest_sha256.is_some();entries.push(SourceEntry{report:entry.report,context_hash:hash,eligible,diagnostic:(!eligible).then(||"此旧清单没有可信清单摘要。原项目恢复前不能将其提升为可核验来源。".into())})}
  Ok(Sources{project_id,title:binding.title,entries,can_activate:false,diagnostic:BLOCKED})
 }).await
}
/// Select the enclosing directory containing backup.json and project/. A path
/// is a read capability only, never registration or a write permission.
#[tauri::command]
pub(crate) async fn recovery_copy_choose(
    window: Window,
    store: State<'_, Desktop>,
    backup: State<'_, BackupState>,
    source: Source,
) -> Result<Option<Folder>, String> {
    owner(&window)?;
    let before = source.clone();
    store
        .run(move |s| selected(s.profile.path(), &before).map(|_| ()))
        .await?;
    let Some(path) = choose(&window, "选择含 backup.json 与 project 的只读保全副本").await?
    else {
        return Ok(None);
    };
    let state = backup.inner().clone();
    store
        .run(move |s| {
            selected(s.profile.path(), &source)?;
            let folder = Arc::new(FolderGuard::open(&path)?);
            let token = ids::new_id()?;
            let mut runtime = state.inner.lock().map_err(|_| "备份管理器未响应。")?;
            runtime
                .tokens
                .retain(|_, t| t.created.elapsed() < Duration::from_secs(1800));
            if runtime.tokens.len() >= 32 {
                return Err("目录选择过多，请先关闭其他核验面板。".into());
            }
            runtime.tokens.insert(
                token.clone(),
                Token {
                    project: source.project_id,
                    purpose: Purpose::Inspect,
                    folder,
                    created: Instant::now(),
                },
            );
            Ok(Some(Folder { token, path }))
        })
        .await
}
#[tauri::command]
pub(crate) async fn recovery_copy_inspect(
    window: Window,
    store: State<'_, Desktop>,
    backup: State<'_, BackupState>,
    source: Source,
    job_id: String,
) -> Result<Overview, String> {
    owner(&window)?;
    let job = backup.begin(&source.project_id, job_id, false)?;
    let flag = Arc::clone(&job.flag);
    let state = backup.inner().clone();
    let result = store
        .run(move |s| {
            let context = selected(s.profile.path(), &source)?;
            let folder = opened(&state, &source, &context)?;
            let checked = verify_copy(&folder, &context, &flag)?;
            let content =
                recovery_read::Reader::new(&checked.db, &context.binding.id)?.catalog(None)?;
            checked.revalidate(&folder, &flag)?;
            selected(s.profile.path(), &source)?;
            Ok(Overview {
                report: checked.report.into(),
                context_hash: context.hash,
                read_only: true,
                can_activate: false,
                diagnostic: BLOCKED,
                content,
            })
        })
        .await;
    drop(job);
    result
}
#[tauri::command]
pub(crate) async fn recovery_copy_read(
    window: Window,
    store: State<'_, Desktop>,
    backup: State<'_, BackupState>,
    source: Source,
    request: Read,
    job_id: String,
) -> Result<Value, String> {
    owner(&window)?;
    let job = backup.begin(&source.project_id, job_id, false)?;
    let flag = Arc::clone(&job.flag);
    let state = backup.inner().clone();
    let result = store
        .run(move |s| {
            with_copy(s, &state, &source, &flag, |reader| match request {
                Read::Catalog { after } => Ok(json!(reader.catalog(after.as_deref())?)),
                Read::Units { state, after } => Ok(json!(reader.units(&state, after.as_deref())?)),
                Read::Versions { target, before } => Ok(json!(reader.versions(&target, before)?)),
                Read::Text { selection, start } => Ok(json!(recovery_read::page(
                    &reader.text(&selection)?,
                    start
                )?)),
            })
        })
        .await;
    drop(job);
    result
}
fn export_destination(
    folder: &FolderGuard,
    profile: &Path,
    binding: &Binding,
    bundle: &FolderGuard,
) -> Result<(), String> {
    folder.require_creation_access()?;
    let destination = folder.path().canonicalize().map_err(|_| STALE)?;
    let root = profile
        .ancestors()
        .find(|p| p.file_name() == Some(crate::APP_ID.as_ref()))
        .unwrap_or(profile);
    for protected in [root, bundle.path(), binding.path.as_path()] {
        // Canonicalization may be unavailable for the faulted original. This is a
        // conservative spelling rejection; it never grants access or proves identity.
        let protected = protected
            .canonicalize()
            .unwrap_or_else(|_| protected.to_owned());
        let parts = |path: &Path| {
            path.components()
                .map(|p| p.as_os_str().to_string_lossy().to_uppercase())
                .collect::<Vec<_>>()
        };
        if parts(&destination).starts_with(&parts(&protected)) {
            return Err("请另选原项目、保全副本和应用登记之外的另存目录。".into());
        }
    }
    for ancestor in destination.ancestors() {
        for marker in ["project.vss-dev.json", "project.vss.json", "backup.json"] {
            match fs::symlink_metadata(ancestor.join(marker)) {
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                _ => return Err("请另选项目及保全副本之外的另存目录。".into()),
            }
        }
    }
    Ok(())
}
#[tauri::command]
pub(crate) async fn recovery_copy_export(
    window: Window,
    store: State<'_, Desktop>,
    backup: State<'_, BackupState>,
    source: Source,
    selection: recovery_read::Selection,
    expected_sha256: String,
    job_id: String,
) -> Result<Option<String>, String> {
    owner(&window)?;
    let job = backup.begin(&source.project_id, job_id, false)?;
    let state = backup.inner().clone();
    let flag = Arc::clone(&job.flag);
    let initial = source.clone();
    let selected_text = selection.clone();
    let expected = expected_sha256.clone();
    store
        .run(move |s| {
            with_copy(s, &state, &initial, &flag, |reader| {
                let text = reader.text(&selected_text)?;
                if format!("{:x}", Sha256::digest(text.text.as_bytes())) != expected {
                    return Err(STALE.into());
                }
                Ok(())
            })
        })
        .await?;
    let Some(path) = choose(&window, "另存选中的核验文本到独立目录").await? else {
        return Ok(None);
    };
    let state = backup.inner().clone();
    let flag = Arc::clone(&job.flag);
    let result = store
        .run(move |s| {
            let context = selected(s.profile.path(), &source)?;
            let bundle = opened(&state, &source, &context)?;
            let destination = FolderGuard::open(&path)?;
            export_destination(&destination, s.profile.path(), &context.binding, &bundle)?;
            let text = with_copy(s, &state, &source, &flag, |reader| reader.text(&selection))?;
            if format!("{:x}", Sha256::digest(text.text.as_bytes())) != expected_sha256 {
                return Err(STALE.into());
            }
            check(&flag)?;
            export_destination(&destination, s.profile.path(), &context.binding, &bundle)?;
            crate::copy_text::save_copy(destination.path(), &text.title, &text.text).map(Some)
        })
        .await;
    drop(job);
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_registration_and_catalog_authorize_readonly_copy_without_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join("profile");
        let original = dir.path().join("original");
        let destination = dir.path().join("backup");
        for p in [&profile, &original, &destination] {
            fs::create_dir(p).unwrap()
        }
        let project = crate::project::Project::create(
            &profile,
            FolderGuard::open(&original).unwrap(),
            "合成核验",
        )
        .unwrap();
        let id = project.id().to_owned();
        let report: Report = project
            .create_backup(
                &profile,
                &FolderGuard::open(&destination).unwrap(),
                &AtomicBool::new(false),
            )
            .unwrap()
            .into();
        let folder = FolderGuard::open(&report.path).unwrap();
        let mut catalog = storage::load(&profile, &id).unwrap();
        catalog
            .put(report.clone(), Directory::capture(&folder).unwrap())
            .unwrap();
        storage::save(&FolderGuard::open(&profile).unwrap(), &mut catalog).unwrap();
        drop(project);
        fs::write(original.join("data/project.sqlite3"), b"synthetic fault").unwrap();
        let original_before = fs::read(original.join("data/project.sqlite3")).unwrap();
        let selected = context(&profile, &id, &report.id).unwrap();
        let source = Source {
            project_id: id.clone(),
            backup_id: report.id.clone(),
            copy_token: None,
            context_hash: selected.hash.clone(),
        };
        assert!(super::selected(&profile, &source).is_ok());
        let checked = verify_copy(&folder, &selected, &AtomicBool::new(false)).unwrap();
        assert_eq!(checked.report.project_id, id);
        drop(checked);
        let mut stale = source.clone();
        stale.context_hash = "0".repeat(64);
        assert!(super::selected(&profile, &stale).is_err());
        let mut foreign = source;
        foreign.project_id = ids::new_id().unwrap();
        assert!(super::selected(&profile, &foreign).is_err());
        assert_eq!(
            fs::read(original.join("data/project.sqlite3")).unwrap(),
            original_before
        );
        let outside = dir.path().join("outside");
        fs::create_dir(&outside).unwrap();
        let permitted = FolderGuard::open(&outside).unwrap();
        export_destination(&permitted, &profile, &selected.binding, &folder).unwrap();
        let output =
            crate::copy_text::save_copy(permitted.path(), "已核验文本", "合成🙂\r\n原行尾")
                .unwrap();
        assert_eq!(fs::read(output).unwrap(), "合成🙂\r\n原行尾".as_bytes());
        for protected in [
            &profile,
            &original,
            &report.path,
            &report.path.join("project"),
        ] {
            assert!(
                export_destination(
                    &FolderGuard::open(protected).unwrap(),
                    &profile,
                    &selected.binding,
                    &folder
                )
                .is_err()
            )
        }
    }
}
