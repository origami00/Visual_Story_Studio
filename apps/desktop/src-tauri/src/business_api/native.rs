use super::*;
use crate::{APP_ID, binding::Binding, folder::FolderGuard, project::Project};
use std::{
    ffi::{OsString, c_void},
    io::{self, Read, Write},
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        System::Com::CoTaskMemFree,
        UI::{
            Shell::{FOLDERID_LocalAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
            WindowsAndMessaging::{
                GetForegroundWindow, IDOK, MB_DEFBUTTON2, MB_ICONQUESTION, MB_OKCANCEL,
                MB_SETFOREGROUND, MessageBoxW,
            },
        },
    },
    core::HSTRING,
};

#[link(name = "Kernel32")]
unsafe extern "system" {
    fn AttachConsole(process_id: u32) -> i32;
    fn GetStdHandle(handle: u32) -> *mut c_void;
}

const PROFILE: &str = "PROFILE_UNAVAILABLE";

fn local_data() -> Result<PathBuf, String> {
    // SAFETY: Known Folder API returns a task allocator string for this user.
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_LocalAppData, KF_FLAG_DEFAULT, None)
            .map_err(|_| PROFILE)?;
        if path.is_null() {
            return Err(PROFILE.into());
        }
        let value = PathBuf::from(OsString::from_wide(path.as_wide()));
        CoTaskMemFree(Some(path.as_ptr().cast()));
        Ok(value)
    }
}

fn profile(exercise: Option<&str>) -> Result<FolderGuard, String> {
    let base = FolderGuard::open(&local_data()?).map_err(|_| PROFILE)?;
    let mut path = base.path().join(APP_ID).join("writer-v1");
    if let Some(exercise) = exercise {
        if !ids::valid_id(exercise) {
            return Err(INVALID.into());
        }
        path = path.join("exercises").join(exercise);
    }
    FolderGuard::open(&path.join("bindings")).map_err(|_| PROFILE.into())
}

fn safe_label(value: &str) -> String {
    value
        .chars()
        .take(300)
        .map(|ch| if display_control(ch) { '�' } else { ch })
        .collect()
}

fn consent(message: &str) -> bool {
    // A request without a visible interactive desktop grants no capability.
    // Default focus is cancel. Input JSON, redirection, and CLI options cannot
    // approve this prompt.
    unsafe {
        if GetForegroundWindow().0.is_null() {
            return false;
        }
        MessageBoxW(
            None,
            &HSTRING::from(message),
            &HSTRING::from("vss 开发版 · 终端业务请求"),
            MB_OKCANCEL | MB_DEFBUTTON2 | MB_ICONQUESTION | MB_SETFOREGROUND,
        ) == IDOK
    }
}

fn open(profile: &Path, id: &str) -> Result<(Project, Binding), String> {
    if !ids::valid_id(id) {
        return Err(INVALID.into());
    }
    let binding = Binding::read(profile, id).map_err(|_| DENIED)?;
    let folder = FolderGuard::open(&binding.path).map_err(|_| DENIED)?;
    let project = Project::open(profile, folder, Some(id)).map_err(|error| {
        if error.starts_with("VSS_UPGRADE_REQUIRED:") {
            "UPGRADE_REQUIRED"
        } else if error.contains("正在另一个窗口") || error == "PROJECT_BUSY" {
            "PROJECT_BUSY"
        } else {
            DENIED
        }
    })?;
    let approved_scope = project.cli_binding(profile).map_err(|_| DENIED)?;
    Ok((project, approved_scope))
}

fn label(binding: &Binding) -> String {
    format!(
        "项目：{}\n登记 ID：{}\n位置：{}",
        safe_label(&binding.title),
        binding.id,
        safe_label(&binding.path.to_string_lossy())
    )
}

fn permit_read(binding: &Binding, operation: &str, document: Option<&str>) -> Result<(), String> {
    let target = document
        .map(|id| format!("\n文档 ID：{id}"))
        .unwrap_or_default();
    if consent(&format!(
        "{operation}\n{}{}\n\n允许本次将项目信息输出到调用方？",
        label(binding),
        target
    )) {
        Ok(())
    } else {
        Err(DENIED.into())
    }
}

fn run(
    call: Call,
    exercise: Option<&str>,
    failed_item: &mut Option<batch::FailedItem>,
) -> Result<Value, String> {
    if matches!(call, Call::Status {}) {
        return Ok(
            json!({"environment":"development","schemaVersion":1,"authorization":"interactive-native-per-request"}),
        );
    }
    let profile = profile(exercise)?;
    match call {
        Call::Status {} => unreachable!(),
        Call::ListProjects {} => {
            if !consent("允许本次向终端列出最近的本机开发项目名称和登记 ID？")
            {
                return Err(DENIED.into());
            }
            profile.verify().map_err(|_| PROFILE)?;
            let registrations = Binding::list(profile.path()).map_err(|_| PROFILE)?;
            profile.verify().map_err(|_| PROFILE)?;
            Ok(
                json!({"projects":registrations.iter().map(|item| json!({"id":item.id,"title":item.title})).collect::<Vec<_>>(),
                "limit":20}),
            )
        }
        Call::ListDocuments { project_id } => {
            let (project, binding) = open(profile.path(), &project_id)?;
            permit_read(&binding, "读取文档标题和修订。", None)?;
            let values = project.cli_documents(profile.path()).map_err(safe_error)?;
            Ok(json!({"documents":values}))
        }
        Call::ListStoryNodes {
            project_id,
            work_id,
            after_node_id,
        } => {
            let (project, binding) = open(profile.path(), &project_id)?;
            if !consent(&format!(
                "读取指定作品的节点名称、树位置与修订。\n{}\n作品 ID：{work_id}\n\n允许本次输出到终端？",
                label(&binding)
            )) {
                return Err(DENIED.into());
            }
            profile.verify().map_err(|_| PROFILE)?;
            let result = project
                .cli_story_nodes(profile.path(), &work_id, after_node_id.as_deref())
                .map_err(safe_error)?;
            profile.verify().map_err(|_| PROFILE)?;
            Ok(result)
        }
        Call::InspectStoryNode {
            project_id,
            work_id,
            node_id,
            document_id,
        } => {
            let (project, binding) = open(profile.path(), &project_id)?;
            let document = document_id.as_ref().map_or_else(
                || "本作品中明确关联的文稿。".to_owned(),
                |id| format!("文档 ID：{id}"),
            );
            if !consent(&format!(
                "核对指定节点的正文修订、事件、人物、时间和制作关联。\n{}\n作品 ID：{work_id}\n节点 ID：{node_id}\n{document}\n\n允许本次将关联条目的有限元数据输出到终端？",
                label(&binding)
            )) {
                return Err(DENIED.into());
            }
            profile.verify().map_err(|_| PROFILE)?;
            let result = project
                .cli_story_node(profile.path(), &work_id, &node_id, document_id.as_deref())
                .map_err(safe_error)?;
            profile.verify().map_err(|_| PROFILE)?;
            Ok(result)
        }
        Call::PreviewRename {
            project_id,
            document_id,
            title: raw,
        } => {
            let proposal = title(&raw)?;
            if !ids::valid_id(&document_id) {
                return Err(INVALID.into());
            }
            let (project, binding) = open(profile.path(), &project_id)?;
            permit_read(
                &binding,
                "预览文档改名，读取当前标题和修订。",
                Some(&document_id),
            )?;
            let current = project
                .cli_document(profile.path(), &document_id)
                .map_err(safe_error)?;
            Ok(json!({"document":current,"proposedTitle":proposal}))
        }
        Call::Rename {
            project_id,
            document_id,
            title,
            expected_revision,
            command_id,
        } => {
            let request = Rename::new(
                project_id,
                document_id,
                title,
                expected_revision,
                command_id,
            )?;
            rename(&profile, Purpose::Execute, &request)
        }
        Call::RecoverRename {
            project_id,
            document_id,
            title,
            expected_revision,
            command_id,
        } => {
            let request = Rename::new(
                project_id,
                document_id,
                title,
                expected_revision,
                command_id,
            )?;
            rename(&profile, Purpose::Recover, &request)
        }
        Call::BatchPreview { draft } => {
            let (project, binding) = open(profile.path(), &draft.project_id)?;
            permit_read(
                &binding,
                "生成章节批量替换预览，读取位置、校验指纹和命中处两侧各最多 24 个字符。",
                None,
            )?;
            let plan = project
                .cli_batch_preview(profile.path(), draft)
                .map_err(|failure| batch_error(failure, failed_item))?;
            serde_json::to_value(plan).map_err(|_| "INTERNAL_ERROR".into())
        }
        Call::ListBatchChapters {
            project_id,
            document_id,
        } => {
            if !ids::valid_id(&document_id) {
                return Err(INVALID.into());
            }
            let (project, binding) = open(profile.path(), &project_id)?;
            permit_read(
                &binding,
                "读取可批量审阅的章节名称、ID 和文档修订。",
                Some(&document_id),
            )?;
            project
                .cli_batch_chapters(profile.path(), &document_id)
                .map_err(safe_error)
        }
        Call::BatchReview { selection } => {
            let draft = &selection.plan.draft;
            let (project, binding) = open(profile.path(), &draft.project_id)?;
            let targets = selection
                .edits()?
                .iter()
                .map(|(edit, _)| format!("文档 {} · 章节 {}", edit.document_id, edit.chapter_id))
                .collect::<Vec<_>>()
                .join("\n");
            permit_read(
                &binding,
                &format!(
                    "核对 Codex 批次 {} 的已选章节，输出当前修订、结果是否一致、是否有未处理草稿和能否整批撤销。不会输出正文。\n{targets}",
                    draft.batch_id
                ),
                None,
            )?;
            profile.verify().map_err(|_| PROFILE)?;
            project
                .cli_batch_review(profile.path(), &selection)
                .map_err(|failure| batch_error(failure, failed_item))
        }
        Call::BatchRevert { request } => {
            run_revert(&profile, Purpose::Execute, request, failed_item)
        }
        Call::BatchRecoverRevert { request } => {
            run_revert(&profile, Purpose::Recover, request, failed_item)
        }
        Call::BatchApply { selection } => {
            run_batch(&profile, Purpose::Execute, selection, failed_item)
        }
        Call::BatchRecover { selection } => {
            run_batch(&profile, Purpose::Recover, selection, failed_item)
        }
        Call::PreviewChapterStructure { draft } => {
            let (project, binding) = open(profile.path(), &draft.project_id)?;
            let scope = format!(
                "作品 ID：{}\n文档 ID：{}\n章节 ID：{}",
                draft.work_id, draft.document_id, draft.chapter_id,
            );
            if !consent(&format!(
                "生成章节结构预览，输出位置和摘要。\n{}\n{scope}\n\n允许本次读取？",
                label(&binding),
            )) {
                return Err(DENIED.into());
            }
            profile.verify().map_err(|_| PROFILE)?;
            let plan = project
                .cli_chapter_structure_preview(profile.path(), draft)
                .map_err(safe_error)?;
            profile.verify().map_err(|_| PROFILE)?;
            serde_json::to_value(plan).map_err(|_| "INTERNAL_ERROR".into())
        }
        Call::ApplyChapterStructure { plan } => {
            run_chapter_structure(&profile, Purpose::Execute, plan)
        }
        Call::RecoverChapterStructure { plan } => {
            run_chapter_structure(&profile, Purpose::Recover, plan)
        }
    }
}

fn run_chapter_structure(
    profile: &FolderGuard,
    purpose: Purpose,
    plan: chapter_structure::Plan,
) -> Result<Value, String> {
    let (mut project, binding) = open(profile.path(), &plan.draft.project_id)?;
    profile.verify().map_err(|_| PROFILE)?;
    let replayed = project
        .cli_chapter_structure_preflight(profile.path(), purpose, &plan)
        .map_err(safe_error)?;
    let scope = format!(
        "{}\n作品 ID：{}\n文档 ID：{}\n章节 ID：{}\n基准修订：{}\n预览指纹：{}",
        label(&binding),
        plan.draft.work_id,
        plan.draft.document_id,
        plan.draft.chapter_id,
        plan.draft.expected_revision,
        plan.fingerprint,
    );
    let message = if replayed || purpose == Purpose::Recover {
        format!("允许本次核对章节结构操作的封存收据？\n{scope}")
    } else {
        format!(
            "允许本次提交章节结构修改？\n{scope}\n\n{}",
            plan.confirmation(safe_label)
        )
    };
    let lease = ids::new_id().map_err(|_| DENIED)?;
    let approval = chapter_structure::approve(&lease, project.cli_actor(), purpose, plan, || {
        consent(&message)
    })?;
    profile.verify().map_err(|_| PROFILE)?;
    project
        .cli_chapter_structure_operate(profile.path(), &lease, purpose, approval)
        .map_err(safe_error)
}

fn run_revert(
    profile: &FolderGuard,
    purpose: Purpose,
    request: batch::revert::Request,
    failed_item: &mut Option<batch::FailedItem>,
) -> Result<Value, String> {
    let (mut project, binding) = open(profile.path(), &request.selection.plan.draft.project_id)?;
    let intent = project
        .cli_revert_intent(profile.path(), purpose, request)
        .map_err(|failure| batch_error(failure, failed_item))?;
    let lease = ids::new_id().map_err(|_| DENIED)?;
    let approval = batch::revert::approve(intent, &lease, |request, items| {
        let record = format!(
            "{}\n原批次：{}\n撤销批次：{}\n核对指纹：{}",
            label(&binding),
            request.selection.plan.draft.batch_id,
            request.batch_id,
            request.review_fingerprint
        );
        match items {
            None=>consent(&format!("仅允许回读这次撤销的封存收据？\n{record}\n命令 ID：{}",request.command_ids.join("\n"))),
            Some(rows)=>rows.iter().enumerate().all(|(index,item)|{
                if profile.verify().is_err()||project.cli_binding(profile.path()).is_err(){return false}
                let details=&item.details;
                let document=&details.document;
                let proof=&item.proof;
                let edit=&item.edit;
                consent(&format!(
                    "确认撤销第 {} / {} 项。全部确认后才追加新修订，原历史保留。\n{record}\n作品：{}\n作品 ID：{}\n文档：{}\n文档 ID：{}\n章节：{}\n章节 ID：{}\n当前修订：{}\n行号：{}（UTF-8 偏移 {}）\n\n{}\n\n当前片段：{:?}\n恢复为：{:?}\n当前正文 SHA-256：{}\n恢复后 SHA-256：{}\n撤销命令：{}",
                    index+1,rows.len(),safe_label(&document.work_title),document.work_id,
                    safe_label(&document.title),document.id,safe_label(&details.chapter_title),edit.chapter_id,
                    edit.expected_revision,details.line,proof.offset_bytes,render_difference(details),
                    edit.find,edit.replace,proof.before_sha256,proof.after_sha256,edit.command_id
                ))
            })
        }
    })?;
    profile.verify().map_err(|_| PROFILE)?;
    project
        .cli_revert_operate(profile.path(), &lease, purpose, approval)
        .map_err(|failure| batch_error(failure, failed_item))
}

fn run_batch(
    profile: &FolderGuard,
    purpose: Purpose,
    selection: batch::Selection,
    failed_item: &mut Option<batch::FailedItem>,
) -> Result<Value, String> {
    let (mut project, binding) = open(profile.path(), &selection.plan.draft.project_id)?;
    let intent = project
        .cli_batch_intent(profile.path(), purpose, &selection)
        .map_err(|failure| batch_error(failure, failed_item))?;
    let lease = ids::new_id().map_err(|_| DENIED)?;
    let plan_id = selection.plan.draft.batch_id.clone();
    let preview_fingerprint = selection.plan.fingerprint.clone();
    let approval = batch::approve_presented(
        &lease,
        project.cli_actor(),
        purpose,
        selection,
        intent,
        |items, intent| {
            match intent {
            batch::Intent::Receipt => consent(&format!(
                "允许读取这批已选章节改写的封存收据？\n{}\n批次：{}\n预览指纹：{}\n选中命令：{}\n\n这里只读取收据。",
                label(&binding), plan_id, preview_fingerprint,
                items.iter().map(|(edit, _)| edit.command_id.as_str()).collect::<Vec<_>>().join("\n")
            )),
            batch::Intent::Change(details) => items.len() == details.len()
                && items.iter().zip(details).enumerate().all(|(index, ((edit, snapshot), detail))| {
                if project.cli_binding(profile.path()).is_err() {
                    return false;
                }
                let document = &detail.document;
                consent(&format!(
                    "确认批次中的第 {} / {} 项。取消任一项将取消本次全部提交。\n{}\n作品：{}\n作品 ID：{}\n文档：{}\n章节：{}\n文档 ID：{}\n章节 ID：{}\n基准修订：{}\n行号：{}（UTF-8 偏移 {}）\n\n{}\n\n原文片段：{:?}\n替换为：{:?}\n\n源正文 SHA-256：{}\n修改后正文 SHA-256：{}\n\n批次：{}\n命令：{}\n预览指纹：{}",
                    index + 1, items.len(), label(&binding), safe_label(&document.work_title),
                    document.work_id, safe_label(&document.title), safe_label(&detail.chapter_title),
                    document.id, edit.chapter_id, edit.expected_revision, detail.line,
                    snapshot.offset_bytes, render_difference(detail),
                    edit.find, edit.replace, snapshot.before_sha256,
                    snapshot.after_sha256, plan_id, edit.command_id, preview_fingerprint
                ))
            }),
        }
        },
    )?;
    profile.verify().map_err(|_| PROFILE)?;
    project
        .cli_batch_operate(profile.path(), &lease, purpose, approval)
        .map_err(|failure| batch_error(failure, failed_item))
}

fn render_difference(detail: &batch::ConsentItem) -> String {
    let difference = &detail.difference;
    fn visible(text: &str) -> String {
        let mut result = String::new();
        for ch in text.chars() {
            match ch {
                ' ' => result.push('␠'),
                '\t' => result.push('⇥'),
                '\u{a0}' => result.push_str("\\u{a0}"),
                '\u{3000}' => result.push_str("\\u{3000}"),
                _ => result.extend(ch.escape_debug()),
            }
        }
        result
    }
    match detail.boundary {
        Some(batch::LineBoundary::Join) => {
            return format!(
                "换行变化：删除片段会合并两个换行，减少一行。\n− CR [ {} ] LF\n+ CRLF",
                visible(&difference.before)
            );
        }
        Some(batch::LineBoundary::Split) => {
            return format!(
                "换行变化：在 CRLF 中间恢复片段，增加一行。\n− CRLF\n+ CR [ {} ] LF",
                visible(&difference.after)
            );
        }
        None => (),
    }
    let start = if difference.omitted_prefix { "…" } else { "" };
    let end = if difference.omitted_suffix { "…" } else { "" };
    format!(
        "变更行预览（␠ 表示空格，⇥ 表示制表符，… 表示省略的上下文）\n− {start}{}{end}\n+ {start}{}{end}\n原行尾：{}",
        visible(&difference.before),
        visible(&difference.after),
        difference.original_line_ending.label(),
    )
}

fn batch_error(failure: batch::Failure, failed_item: &mut Option<batch::FailedItem>) -> String {
    let code = safe_error(failure.code);
    if matches!(
        code.as_str(),
        CONFLICT | MISSING | "BATCH_EXACT_MATCH_REQUIRED" | "BATCH_DRAFT_PENDING"
    ) {
        *failed_item = failure.item;
    }
    code
}

fn rename(profile: &FolderGuard, purpose: Purpose, request: &Rename) -> Result<Value, String> {
    let (mut project, binding) = open(profile.path(), &request.project_id)?;
    let snapshot = project
        .cli_document(profile.path(), &request.document_id)
        .map_err(|_| DENIED)?;
    let lease = ids::new_id().map_err(|_| DENIED)?;
    let approval = approve(
        &lease,
        project.cli_actor(),
        purpose,
        request,
        snapshot,
        |document| {
            let action = if purpose == Purpose::Execute {
                "允许本次改名请求或读取同一请求的封存结果？"
            } else {
                "允许本次核对改名收据？表单不会提交修改。"
            };
            consent(&format!(
                "{action}\n{}\n作品：{}\n文档 ID：{}\n当前修订：{}\n请求基准修订：{}\n原名：{}\n请求标题：{}\n命令 ID：{}",
                label(&binding),
                safe_label(&document.work_title),
                document.id,
                document.revision,
                request.expected_revision,
                safe_label(&document.title),
                request.title,
                request.command_id
            ))
        },
    )?;
    profile.verify().map_err(|_| PROFILE)?;
    let result = project
        .cli_rename(profile.path(), &lease, purpose, request, approval)
        .map_err(safe_error)?;
    serde_json::to_value(result).map_err(|_| "INTERNAL_ERROR".into())
}

fn safe_error(error: String) -> String {
    match error.as_str() {
        INVALID
        | DENIED
        | CONFLICT
        | MISSING
        | "PROJECT_BUSY"
        | "MIGRATION_COMMIT_UNKNOWN"
        | "MIGRATION_SQL_FAILED"
        | "HISTORY_INVALID"
        | "IDEMPOTENCY_KEY_REUSED"
        | "BATCH_EXACT_MATCH_REQUIRED"
        | "BATCH_DRAFT_PENDING"
        | "BATCH_PREVIEW_MISMATCH"
        | "CHAPTER_DRAFT_PENDING"
        | "CHAPTER_PREVIEW_MISMATCH"
        | "RESULT_LIMIT" => error,
        _ => DENIED.into(),
    }
}

fn execute(
    args: &mut impl Iterator<Item = OsString>,
    failed_item: &mut Option<batch::FailedItem>,
) -> Result<Value, String> {
    let exercise = args.next();
    let exercise = match exercise.as_ref() {
        None => None,
        Some(value) => Some(
            value
                .to_str()
                .and_then(|arg| arg.strip_prefix("--exercise="))
                .filter(|id| ids::valid_id(id))
                .ok_or(INVALID)?,
        ),
    };
    if args.next().is_some() {
        return Err(INVALID.into());
    }
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take((MAX_REQUEST + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    run(parse(&bytes)?, exercise, failed_item)
}

pub(crate) fn dispatch() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != "--cli" {
        return None;
    }
    // A GUI-subsystem binary can inherit a redirected stdout. Attach to a
    // parent console only when it has no output handle, leaving pipes intact.
    unsafe {
        if GetStdHandle((-11i32) as u32).is_null() {
            AttachConsole(u32::MAX);
        }
    }
    let mut failed_item = None;
    let (code, body) = match execute(&mut args, &mut failed_item) {
        Ok(result) => (0, json!({"ok":true,"result":result})),
        Err(error) => {
            let code = match error.as_str() {
                INVALID | "ENVIRONMENT_MISMATCH" => 2,
                DENIED => 3,
                CONFLICT
                | "IDEMPOTENCY_KEY_REUSED"
                | "BATCH_EXACT_MATCH_REQUIRED"
                | "BATCH_PREVIEW_MISMATCH"
                | "BATCH_DRAFT_PENDING"
                | "CHAPTER_DRAFT_PENDING"
                | "CHAPTER_PREVIEW_MISMATCH" => 5,
                _ => 4,
            };
            let mut body = json!({"ok":false,"code":error});
            if let Some(item) = failed_item {
                body["failedItem"] = json!(item);
            }
            (code, body)
        }
    };
    let mut out = io::stdout().lock();
    if serde_json::to_writer(&mut out, &body).is_err() || out.write_all(b"\n").is_err() {
        return Some(70);
    }
    Some(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn an_active_batch_cannot_commit_after_its_project_registration_is_replaced() {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("bindings");
        let root = temp.path().join("批量合成");
        fs::create_dir(&profile).unwrap();
        fs::create_dir(&root).unwrap();
        let mut project =
            Project::create(&profile, FolderGuard::open(&root).unwrap(), "批量合成").unwrap();
        let work = project
            .create_work("当前作品", &ids::new_id().unwrap())
            .unwrap();
        let revision = project
            .save_chapter(
                &work.document_id,
                &work.chapters[0].id,
                1,
                "旧风景。",
                &ids::new_id().unwrap(),
            )
            .unwrap();
        let command_id = ids::new_id().unwrap();
        let draft = batch::Draft {
            project_id: project.id().into(),
            batch_id: ids::new_id().unwrap(),
            items: vec![batch::Edit {
                command_id: command_id.clone(),
                document_id: work.document_id.clone(),
                chapter_id: work.chapters[0].id.clone(),
                expected_revision: revision,
                find: "旧风景".into(),
                replace: "新风景".into(),
            }],
        };
        let plan = project.cli_batch_preview(&profile, draft).unwrap();
        let selection = batch::Selection {
            plan,
            selected_command_ids: vec![command_id],
        };
        let lease = ids::new_id().unwrap();
        let presented = project
            .cli_batch_intent(&profile, Purpose::Execute, &selection)
            .unwrap();
        let approval = batch::approve_presented(
            &lease,
            project.cli_actor(),
            Purpose::Execute,
            selection.clone(),
            presented,
            |_, _| true,
        )
        .unwrap();
        let registration = profile.join(format!("{}.dev-project.json", project.id()));
        let original = fs::read(&registration).unwrap();
        let mut changed: Value = serde_json::from_slice(&original).unwrap();
        changed["actor"] = json!(ids::new_id().unwrap());
        fs::write(&registration, serde_json::to_vec(&changed).unwrap()).unwrap();
        assert!(
            project
                .cli_batch_operate(&profile, &lease, Purpose::Execute, approval)
                .is_err()
        );
        fs::write(&registration, original).unwrap();
        fs::File::options()
            .write(true)
            .open(&registration)
            .unwrap()
            .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(2))
            .unwrap();
        assert_eq!(
            project.current_work(&work.document_id).unwrap().chapters[0].text,
            "旧风景。"
        );
        assert!(project.cli_document(&profile, &work.document_id).is_err());
        let project_id = project.id().to_owned();
        drop(project);
        let mut project = Project::open(
            &profile,
            FolderGuard::open(&root).unwrap(),
            Some(&project_id),
        )
        .unwrap();
        let presented = project
            .cli_batch_intent(&profile, Purpose::Recover, &selection)
            .unwrap();
        let recover = batch::approve_presented(
            &lease,
            project.cli_actor(),
            Purpose::Recover,
            selection,
            presented,
            |_, _| true,
        )
        .unwrap();
        assert_eq!(
            project
                .cli_batch_operate(&profile, &lease, Purpose::Recover, recover)
                .unwrap()["outcome"],
            "notCommitted"
        );
    }

    #[test]
    fn changing_the_native_registration_revokes_a_prepared_request() {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("bindings");
        let root = temp.path().join("合成");
        fs::create_dir(&profile).unwrap();
        fs::create_dir(&root).unwrap();
        let mut project =
            Project::create(&profile, FolderGuard::open(&root).unwrap(), "CLI 合成").unwrap();
        let work = project
            .create_work("原始作品", &ids::new_id().unwrap())
            .unwrap();
        let request = Rename::new(
            project.id().into(),
            work.document_id.clone(),
            "改名确认".into(),
            1,
            ids::new_id().unwrap(),
        )
        .unwrap();
        let prior = project.cli_document(&profile, &work.document_id).unwrap();
        let lease = ids::new_id().unwrap();
        let approval = approve(
            &lease,
            project.cli_actor(),
            Purpose::Execute,
            &request,
            prior.clone(),
            |_| true,
        )
        .unwrap();
        let registration = profile.join(format!("{}.dev-project.json", project.id()));
        let old_bytes = fs::read(&registration).unwrap();
        let mut changed: Value = serde_json::from_slice(&old_bytes).unwrap();
        changed["actor"] = json!(ids::new_id().unwrap());
        fs::write(&registration, serde_json::to_vec(&changed).unwrap()).unwrap();
        assert!(
            project
                .cli_rename(&profile, &lease, Purpose::Execute, &request, approval)
                .is_err()
        );
        fs::write(&registration, old_bytes).unwrap();
        fs::File::options()
            .write(true)
            .open(&registration)
            .unwrap()
            .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(2))
            .unwrap();
        assert!(project.cli_document(&profile, &work.document_id).is_err());
        let project_id = project.id().to_owned();
        drop(project);
        let mut project = Project::open(
            &profile,
            FolderGuard::open(&root).unwrap(),
            Some(&project_id),
        )
        .unwrap();
        assert_eq!(
            project.cli_document(&profile, &work.document_id).unwrap(),
            prior
        );
        let recovery = approve(
            &lease,
            project.cli_actor(),
            Purpose::Recover,
            &request,
            prior,
            |_| true,
        )
        .unwrap();
        assert!(
            project
                .cli_rename(&profile, &lease, Purpose::Recover, &request, recovery)
                .unwrap()
                .is_none()
        );
    }
}
