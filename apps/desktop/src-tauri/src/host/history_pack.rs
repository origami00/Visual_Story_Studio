//! Explicit native selection, bounded read capabilities and new-file publication.
//! An opened package is always untrusted read-only data, never project admission.
use super::{
    Desktop, choose,
    export::{Jobs, check_folder},
    owner,
};
use crate::{
    folder::{self, FolderGuard},
    history_pack::{self as service, Package, Request, Summary},
    ids, picker, recovery_read,
};
use serde::{Deserialize, Serialize};
use std::os::windows::fs::OpenOptionsExt;
use std::{
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    sync::{Arc, Mutex, atomic::AtomicBool},
    time::{Duration, Instant},
};
use tauri::{State, Window};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
const STALE: &str = "HISTORY_PACK_STALE";
#[derive(Clone)]
struct Planned {
    token: String,
    package: Package,
    sha256: String,
    created: Instant,
}
struct Opened {
    token: String,
    folder: FolderGuard,
    file: File,
    path: PathBuf,
    package: Package,
    sha256: String,
    created: Instant,
}
#[derive(Default)]
struct Runtime {
    plan: Option<Planned>,
    opened: Option<Opened>,
}
#[derive(Clone, Default)]
pub(crate) struct Packs(Arc<Mutex<Runtime>>);
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Preview {
    token: String,
    summary: Summary,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Published {
    path: PathBuf,
    sha256: String,
    bytes: usize,
}
fn valid(created: Instant) -> bool {
    created.elapsed() < Duration::from_secs(1800)
}
fn plan(state: &Packs, token: &str, expected: &str) -> Result<Planned, String> {
    let locked = state.0.lock().map_err(|_| STALE)?;
    let plan = locked
        .plan
        .as_ref()
        .filter(|p| p.token == token && p.sha256 == expected && valid(p.created))
        .ok_or(STALE)?;
    Ok(plan.clone())
}
fn read_file(file: &mut File, flag: &AtomicBool) -> Result<Vec<u8>, String> {
    if file.metadata().map_err(|_| STALE)?.len() > service::MAX_FILE as u64 {
        return Err("HISTORY_PACK_BUDGET".into());
    }
    file.seek(SeekFrom::Start(0)).map_err(|_| STALE)?;
    let mut bytes = vec![];
    let mut chunk = [0u8; 64 * 1024];
    loop {
        service::check(flag)?;
        let n = file.read(&mut chunk).map_err(|_| STALE)?;
        if n == 0 {
            break;
        }
        if bytes.len().saturating_add(n) > service::MAX_FILE {
            return Err("HISTORY_PACK_BUDGET".into());
        }
        bytes.extend_from_slice(&chunk[..n]);
    }
    Ok(bytes)
}
fn with_open<T>(
    state: &Packs,
    token: &str,
    flag: &AtomicBool,
    action: impl FnOnce(&Package) -> Result<T, String>,
) -> Result<T, String> {
    let mut locked = state.0.lock().map_err(|_| STALE)?;
    let p = locked
        .opened
        .as_mut()
        .filter(|p| p.token == token && valid(p.created))
        .ok_or(STALE)?;
    p.folder.verify()?;
    folder::verify_regular(&p.path)?;
    let bytes = read_file(&mut p.file, flag)?;
    if service::hash(&bytes) != p.sha256 {
        return Err(STALE.into());
    }
    let result = action(&p.package)?;
    service::check(flag)?;
    p.folder.verify()?;
    folder::verify_regular(&p.path)?;
    Ok(result)
}
#[tauri::command]
pub(crate) async fn history_pack_list(
    window: Window,
    store: State<'_, Desktop>,
    project_id: String,
    target: recovery_read::Target,
    before: Option<i64>,
) -> Result<service::Listing, String> {
    owner(&window)?;
    store
        .run(move |s| s.active(&project_id)?.history_pack_list(&target, before))
        .await
}
#[tauri::command]
pub(crate) async fn history_pack_preview(
    window: Window,
    store: State<'_, Desktop>,
    packs: State<'_, Packs>,
    jobs: State<'_, Jobs>,
    request: Request,
    job_id: String,
) -> Result<Preview, String> {
    owner(&window)?;
    let job = jobs.start(&job_id)?;
    let packs = packs.inner().clone();
    store
        .run(move |s| {
            let p = s
                .active(&request.project_id)?
                .history_pack_build(&request, job.cancelled())?;
            let bytes = service::encode(&p, job.cancelled())?;
            let mut summary = p.summary(&bytes)?;
            summary.source_authenticated = true;
            let token = ids::new_id()?;
            packs.0.lock().map_err(|_| STALE)?.plan = Some(Planned {
                token: token.clone(),
                package: p,
                sha256: summary.sha256.clone(),
                created: Instant::now(),
            });
            Ok(Preview { token, summary })
        })
        .await
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Write {
    token: String,
    expected_sha256: String,
    confirmed: bool,
    job_id: String,
}
#[tauri::command]
pub(crate) async fn history_pack_write(
    window: Window,
    store: State<'_, Desktop>,
    packs: State<'_, Packs>,
    jobs: State<'_, Jobs>,
    input: Write,
) -> Result<Option<Published>, String> {
    owner(&window)?;
    if !input.confirmed {
        return Err("HISTORY_PACK_CONFIRMATION_REQUIRED".into());
    }
    let before = plan(&packs, &input.token, &input.expected_sha256)?;
    let project = before.package.request.project_id.clone();
    store
        .run(move |s| {
            s.active(&project)?;
            Ok(())
        })
        .await?;
    let Some(path) = choose(&window, "选择历史归档副本保存文件夹").await? else {
        return Ok(None);
    };
    if path.to_str().is_none() {
        return Err("保存路径含有无效字符，请另选文件夹。".into());
    }
    let job = jobs.start(&input.job_id)?;
    let packs = packs.inner().clone();
    store
        .run(move |s| {
            let checked = plan(&packs, &input.token, &input.expected_sha256)?;
            let folder = FolderGuard::open(&path)?;
            check_folder(&folder, s.profile.path())?;
            for ancestor in folder.path().ancestors() {
                match std::fs::symlink_metadata(ancestor.join("backup.json")) {
                    Ok(_) => return Err("请选择保全副本目录之外的位置。".into()),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(_) => return Err(STALE.into()),
                }
            }
            let p = s
                .active(&checked.package.request.project_id)?
                .history_pack_build(&checked.package.request, job.cancelled())?;
            let bytes = service::encode(&p, job.cancelled())?;
            if service::hash(&bytes) != checked.sha256 {
                return Err(STALE.into());
            }
            plan(&packs, &input.token, &input.expected_sha256)?;
            let name = format!("历史归档-{}.vsshist", checked.token);
            if let Some(existing) = crate::export::disk::existing_digest(&folder, &name)? {
                if existing != checked.sha256 {
                    return Err(STALE.into());
                }
                service::check(job.cancelled())?;
                return Ok(Some(Published {
                    path: folder.path().join(name),
                    sha256: checked.sha256,
                    bytes: bytes.len(),
                }));
            }
            let published = crate::export::disk::publish_rendered(
                &folder,
                &[name],
                None,
                None,
                job.cancelled(),
                |_| Ok(bytes.clone()),
            )?;
            Ok(Some(Published {
                path: published.path,
                sha256: checked.sha256,
                bytes: bytes.len(),
            }))
        })
        .await
}
#[tauri::command]
pub(crate) async fn history_pack_open(
    window: Window,
    packs: State<'_, Packs>,
    jobs: State<'_, Jobs>,
    job_id: String,
) -> Result<Option<Preview>, String> {
    let hwnd = owner(&window)?;
    let Some(path) = tauri::async_runtime::spawn_blocking(move || {
        picker::choose_file(hwnd, "选择只读历史归档副本（.vsshist）")
    })
    .await
    .map_err(|_| STALE)??
    else {
        return Ok(None);
    };
    let job = jobs.start(&job_id)?;
    let packs = packs.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let folder = FolderGuard::open(path.parent().ok_or(STALE)?)?;
        let mut file = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&path)
            .map_err(|_| STALE)?;
        folder::verify_regular(&path)?;
        let bytes = read_file(&mut file, job.cancelled())?;
        let p = service::decode(&bytes, job.cancelled())?;
        folder.verify()?;
        folder::verify_regular(&path)?;
        let summary = p.summary(&bytes)?;
        let token = ids::new_id()?;
        packs.0.lock().map_err(|_| STALE)?.opened = Some(Opened {
            token: token.clone(),
            folder,
            file,
            path,
            package: p,
            sha256: summary.sha256.clone(),
            created: Instant::now(),
        });
        Ok(Some(Preview { token, summary }))
    })
    .await
    .map_err(|_| STALE)?
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReadPage {
    token: String,
    version_id: String,
    unit_id: String,
    start: usize,
    job_id: String,
}
#[tauri::command]
pub(crate) async fn history_pack_read(
    window: Window,
    packs: State<'_, Packs>,
    jobs: State<'_, Jobs>,
    request: ReadPage,
) -> Result<recovery_read::TextPage, String> {
    owner(&window)?;
    let job = jobs.start(&request.job_id)?;
    let packs = packs.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        with_open(&packs, &request.token, job.cancelled(), |p| {
            p.text_page(&request.version_id, &request.unit_id, request.start)
        })
    })
    .await
    .map_err(|_| STALE)?
}
#[tauri::command]
pub(crate) async fn history_pack_compare(
    window: Window,
    store: State<'_, Desktop>,
    packs: State<'_, Packs>,
    jobs: State<'_, Jobs>,
    project_id: String,
    token: String,
    job_id: String,
) -> Result<service::Comparison, String> {
    owner(&window)?;
    let job = jobs.start(&job_id)?;
    let packs = packs.inner().clone();
    store
        .run(move |s| {
            with_open(&packs, &token, job.cancelled(), |p| {
                s.active(&project_id)?
                    .history_pack_compare(p, job.cancelled())
            })
        })
        .await
}
#[tauri::command]
pub(crate) async fn history_pack_release(
    window: Window,
    packs: State<'_, Packs>,
    token: String,
) -> Result<(), String> {
    owner(&window)?;
    let mut state = packs.0.lock().map_err(|_| STALE)?;
    if state.plan.as_ref().is_some_and(|p| p.token == token) {
        state.plan = None
    }
    if state.opened.as_ref().is_some_and(|p| p.token == token) {
        state.opened = None
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn prepared() -> (Package, Vec<u8>) {
        let (mut db, project) = crate::studio_tests::migrated_memory();
        let actor = ids::new_id().unwrap();
        let work = crate::save::create_work(
            &mut db,
            &project,
            &actor,
            "合成句柄归档",
            &ids::new_id().unwrap(),
        )
        .unwrap();
        let mark = crate::history::name_version(
            &mut db,
            &project,
            &actor,
            crate::history::Named {
                document: &work.document_id,
                chapter: &work.chapters[0].id,
                expected: work.revision,
                name: "空白检查点",
                note: "合成",
                command: &ids::new_id().unwrap(),
            },
        )
        .unwrap();
        let p = service::build(
            &db,
            &project,
            &Request {
                project_id: project.clone(),
                target: recovery_read::Target::Novel {
                    work_id: work.id,
                    document_id: work.document_id,
                },
                version_ids: vec![mark],
            },
            &AtomicBool::new(false),
        )
        .unwrap();
        let bytes = service::encode(&p, &AtomicBool::new(false)).unwrap();
        (p, bytes)
    }
    #[test]
    fn opened_archive_is_pinned_readonly_and_tokens_expire() {
        let temp = tempfile::tempdir().unwrap();
        let (p, bytes) = prepared();
        let path = temp.path().join("synthetic.vsshist");
        std::fs::write(&path, &bytes).unwrap();
        let folder = FolderGuard::open(temp.path()).unwrap();
        let file = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&path)
            .unwrap();
        folder::verify_regular(&path).unwrap();
        let token = ids::new_id().unwrap();
        let packs = Packs(Arc::new(Mutex::new(Runtime {
            plan: None,
            opened: Some(Opened {
                token: token.clone(),
                folder,
                file,
                path: path.clone(),
                package: p,
                sha256: service::hash(&bytes),
                created: Instant::now(),
            }),
        })));
        assert!(with_open(&packs, &token, &AtomicBool::new(false), |_| Ok(())).is_ok());
        assert!(OpenOptions::new().write(true).open(&path).is_err());
        assert!(std::fs::rename(&path, temp.path().join("changed")).is_err());
        assert!(
            with_open(
                &packs,
                &ids::new_id().unwrap(),
                &AtomicBool::new(false),
                |_| Ok(())
            )
            .is_err()
        );
        packs.0.lock().unwrap().opened.as_mut().unwrap().created =
            Instant::now() - Duration::from_secs(1801);
        assert!(with_open(&packs, &token, &AtomicBool::new(false), |_| Ok(())).is_err());
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }
    #[test]
    fn file_metadata_budget_is_checked_before_reading() {
        let temp = tempfile::tempdir().unwrap();
        let mut f = File::create(temp.path().join("synthetic-oversized.vsshist")).unwrap();
        f.set_len(service::MAX_FILE as u64 + 1).unwrap();
        assert_eq!(
            read_file(&mut f, &AtomicBool::new(false)).unwrap_err(),
            "HISTORY_PACK_BUDGET"
        );
    }
}
