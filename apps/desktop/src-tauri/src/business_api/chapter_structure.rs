//! A native-approved chapter operation. The proposal contains metadata and
//! hashes; the chapter service owns materialization, bodies, undo and D10.
use super::{CONFLICT, DENIED, INVALID, MAX_REVISION, MISSING, Purpose, has_document_draft};
use crate::{
    chapter_cut,
    chapters::{self, ChapterAction},
    ids,
    manuscripts::{self, Chapter, Work},
    save::{self, Command},
};
use rusqlite::{Connection, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Action {
    Create { title: String },
    Move { index: usize },
    Split { title: String, offset: usize },
    Merge { previous_chapter_id: String },
}

impl Action {
    fn native(&self) -> ChapterAction {
        match self {
            Self::Create { title } => ChapterAction::Create {
                title: title.clone(),
            },
            Self::Move { index } => ChapterAction::Move { index: *index },
            Self::Split { title, offset } => ChapterAction::Split {
                title: title.clone(),
                offset: *offset,
            },
            Self::Merge { .. } => ChapterAction::Merge,
        }
    }

    fn validate(&self) -> Result<(), String> {
        match self {
            Self::Split { offset: 0, .. } => return Err(INVALID.into()),
            Self::Move { index } | Self::Split { offset: index, .. }
                if *index > MAX_REVISION as usize =>
            {
                return Err(INVALID.into());
            }
            Self::Create { title: name } | Self::Split { title: name, .. } => {
                if super::title(name)? != *name {
                    return Err(INVALID.into());
                }
            }
            Self::Merge {
                previous_chapter_id,
            } if !ids::valid_id(previous_chapter_id) => {
                return Err(INVALID.into());
            }
            _ => {}
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Draft {
    pub(super) project_id: String,
    pub(super) work_id: String,
    pub(super) document_id: String,
    pub(super) chapter_id: String,
    pub(super) expected_revision: i64,
    command_id: String,
    action: Action,
}

impl Draft {
    pub(super) fn validate(&self) -> Result<(), String> {
        if ![
            &self.project_id,
            &self.work_id,
            &self.document_id,
            &self.chapter_id,
            &self.command_id,
        ]
        .into_iter()
        .all(|key| ids::valid_id(key))
            || !(1..MAX_REVISION).contains(&self.expected_revision)
        {
            return Err(INVALID.into());
        }
        self.action.validate()
    }

    fn command(&self, actor: &str, plan_fingerprint: &str) -> Result<Command<'_>, String> {
        Command::new_cli_chapter(
            &self.project_id,
            actor,
            &self.command_id,
            &self.action.native(),
            json!({"document_id":self.document_id,"draft":self,"plan_fingerprint":plan_fingerprint}),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Plan {
    pub(super) draft: Draft,
    pub(super) evidence: Value,
    pub(super) fingerprint: String,
}

impl Plan {
    pub(super) fn confirmation(&self, safe_label: impl Fn(&str) -> String) -> String {
        let evidence = &self.evidence;
        let title = |value: &Value| safe_label(value.as_str().unwrap_or_default());
        let result = &evidence["result"];
        let change = match &self.draft.action {
            Action::Create { title: name } => format!(
                "在所选章节后新建空白章节「{}」。\n新章节位置（从 0 起）：{}",
                safe_label(name),
                result["insertAt"],
            ),
            Action::Move { index } => format!(
                "移动章节。\n原位置（从 0 起）：{}\n新位置：{index}\n该位置原有章节：{}\n该位置原有章节 ID：{}",
                evidence["sourceIndex"],
                title(&result["target"]["title"]),
                result["target"]["id"],
            ),
            Action::Split {
                title: name,
                offset,
            } => format!(
                "拆分章节，新章节命名为「{}」。\nUTF-16 光标位置：{offset}\n原始 UTF-8 字节位置：{}\n左段摘要：{}\n右段摘要：{}",
                safe_label(name),
                result["offsetBytes"],
                result["left"],
                result["right"],
            ),
            Action::Merge {
                previous_chapter_id,
            } => format!(
                "把所选章节的正文接到活动前章「{}」末尾。原章归档。\n前章 ID：{previous_chapter_id}\n前章原正文摘要：{}\n拼接后正文摘要：{}",
                title(&result["previous"]["title"]),
                result["previous"]["body"],
                result["merged"],
            ),
        };
        format!(
            "作品：{}\n文档：{}\n源章节：{}\n源正文摘要：{}\n布局 SHA-256：{}\n\n{change}",
            title(&evidence["workTitle"]),
            title(&evidence["documentTitle"]),
            title(&evidence["source"]["title"]),
            evidence["source"]["body"],
            evidence["layoutSha256"],
        )
    }
}

fn digest(value: &[u8]) -> String {
    format!("{:x}", Sha256::digest(value))
}

fn body(text: &str) -> Value {
    json!({"bytes":text.len(),"sha256":digest(text.as_bytes())})
}

fn item(chapter: &Chapter) -> Value {
    json!({
        "id":chapter.id,"title":chapter.title,"blockId":chapter.block_id,
        "blockRevision":chapter.block_revision,"body":body(&chapter.text),
    })
}

fn plan_signature(draft: &Draft, evidence: &Value) -> Result<String, String> {
    let bytes = serde_jcs::to_vec(&("vss.cli.chapterStructure.v1", draft, evidence))
        .map_err(|_| INVALID)?;
    Ok(digest(&bytes))
}

fn evidence(db: &Connection, project: &str, draft: &Draft, work: &Work) -> Result<Value, String> {
    if work.id != draft.work_id || work.document_id != draft.document_id {
        return Err(MISSING.into());
    }
    if work.revision != draft.expected_revision {
        return Err(CONFLICT.into());
    }
    let metadata = super::read_document(db, project, &draft.document_id)?;
    let active = work
        .chapters
        .iter()
        .filter(|chapter| !chapter.archived)
        .collect::<Vec<_>>();
    let index = active
        .iter()
        .position(|chapter| chapter.id == draft.chapter_id)
        .ok_or(MISSING)?;
    let chapter = active[index];
    let result = match &draft.action {
        Action::Create { title } => json!({"insertAt":index+1,"title":title,"body":body("")}),
        Action::Move { index: target } if *target < active.len() && *target != index => {
            json!({"moveTo":target,"target":item(active[*target])})
        }
        Action::Move { .. } => return Err(INVALID.into()),
        Action::Split { title, offset } => {
            let (left, right) = chapter_cut::split_text(&chapter.text, *offset).ok_or(INVALID)?;
            json!({"offsetUtf16":offset,"offsetBytes":left.len(),"insertAt":index+1,"title":title,
                   "left":body(left),"right":body(right)})
        }
        Action::Merge {
            previous_chapter_id,
        } => {
            let previous = index
                .checked_sub(1)
                .and_then(|slot| active.get(slot))
                .ok_or(INVALID)?;
            if previous.id != *previous_chapter_id {
                return Err(CONFLICT.into());
            }
            let merged = [previous.text.as_str(), chapter.text.as_str()].concat();
            json!({"previous":item(previous),"merged":body(&merged)})
        }
    };
    let layout = serde_jcs::to_vec(&chapters::placement_state(work)).map_err(|_| INVALID)?;
    Ok(json!({
        "workTitle":metadata.work_title,"documentTitle":metadata.title,"source":item(chapter),
        "sourceIndex":index,"activeCount":active.len(),"layoutSha256":digest(&layout),"result":result,
    }))
}

pub(crate) fn preview(db: &Connection, project: &str, draft: Draft) -> Result<Plan, String> {
    draft.validate()?;
    if draft.project_id != project {
        return Err(DENIED.into());
    }
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    let work = manuscripts::get(&tx, project, &draft.document_id)?;
    let evidence = evidence(&tx, project, &draft, &work)?;
    if serde_json::to_vec(&evidence).map_err(|_| INVALID)?.len() > 16 * 1024 {
        return Err("RESULT_LIMIT".into());
    }
    let fingerprint = plan_signature(&draft, &evidence)?;
    tx.commit().map_err(save::sql_error)?;
    Ok(Plan {
        draft,
        evidence,
        fingerprint,
    })
}

pub(crate) struct Approval {
    lease: String,
    actor: String,
    purpose: Purpose,
    plan: Plan,
}

fn verify_plan(project: &str, plan: &Plan) -> Result<(), String> {
    plan.draft.validate()?;
    if plan.draft.project_id != project {
        return Err(DENIED.into());
    }
    if plan_signature(&plan.draft, &plan.evidence)? != plan.fingerprint {
        return Err("CHAPTER_PREVIEW_MISMATCH".into());
    }
    Ok(())
}

fn trace(plan: &Plan, actor: &str) -> Value {
    json!({"origin":"desktop_cli","actor_id":actor,"plan_fingerprint":plan.fingerprint})
}

fn lookup(
    tx: &Transaction<'_>,
    project: &str,
    actor: &str,
    plan: &Plan,
) -> Result<Option<String>, String> {
    let draft = &plan.draft;
    let scope = super::read_document(tx, project, &draft.document_id)?;
    if scope.work_id != draft.work_id {
        return Err(MISSING.into());
    }
    let receipt = draft
        .command(actor, &plan.fingerprint)?
        .sealed_document_receipt(tx, &draft.document_id)?;
    let Some(receipt) = receipt else {
        return Ok(None);
    };
    let result: Value =
        serde_json::from_str(&receipt.result_json).map_err(|_| "HISTORY_INVALID")?;
    if result["document_id"] != draft.document_id
        || result["revision"] != draft.expected_revision + 1
        || result["selected_id"]
            .as_str()
            .is_none_or(|id| !ids::valid_id(id))
        || result["cli"] != trace(plan, actor)
    {
        return Err("HISTORY_INVALID".into());
    }
    Ok(Some(receipt.result_json))
}

fn guard(tx: &Transaction<'_>, project: &str, plan: &Plan, work: &Work) -> Result<(), String> {
    if evidence(tx, project, &plan.draft, work)? != plan.evidence {
        return Err(CONFLICT.into());
    }
    if has_document_draft(tx, project, &plan.draft.document_id)? {
        return Err("CHAPTER_DRAFT_PENDING".into());
    }
    Ok(())
}

pub(crate) fn preflight(
    db: &Connection,
    project: &str,
    actor: &str,
    purpose: Purpose,
    plan: &Plan,
) -> Result<bool, String> {
    verify_plan(project, plan)?;
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    let exists = lookup(&tx, project, actor, plan)?.is_some();
    if !exists && purpose == Purpose::Execute {
        let work = manuscripts::get(&tx, project, &plan.draft.document_id)?;
        guard(&tx, project, plan, &work)?;
    }
    tx.commit().map_err(save::sql_error)?;
    Ok(exists)
}

pub(super) fn approve(
    lease: &str,
    actor: &str,
    purpose: Purpose,
    plan: Plan,
    consent: impl FnOnce() -> bool,
) -> Result<Approval, String> {
    if !ids::valid_id(lease) || !ids::valid_id(actor) || !consent() {
        return Err(DENIED.into());
    }
    Ok(Approval {
        lease: lease.into(),
        actor: actor.into(),
        purpose,
        plan,
    })
}

pub(crate) fn operate(
    db: &mut Connection,
    project: &str,
    lease: &str,
    actor: &str,
    purpose: Purpose,
    approval: Approval,
) -> Result<Value, String> {
    if lease != approval.lease || actor != approval.actor || purpose != approval.purpose {
        return Err(DENIED.into());
    }
    let plan = approval.plan;
    let draft = &plan.draft;
    verify_plan(project, &plan)?;
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    let receipt = lookup(&tx, project, actor, &plan)?;
    tx.commit().map_err(save::sql_error)?;
    if let Some(receipt) = receipt {
        return Ok(reply(&plan, "replayed", Some(receipt)));
    }
    if purpose == Purpose::Recover {
        return Ok(reply(&plan, "notCommitted", None));
    }
    let action = draft.action.native();
    let request = chapters::Request {
        document: &draft.document_id,
        expected: draft.expected_revision,
        id: &draft.chapter_id,
        action: &action,
        command: &draft.command_id,
    };
    chapters::edit_guarded(
        db,
        project,
        request,
        draft.command(actor, &plan.fingerprint)?,
        Some(trace(&plan, actor)),
        |tx, work| guard(tx, project, &plan, work),
    )?;
    let committed = (|| {
        let tx = db.unchecked_transaction().map_err(save::sql_error)?;
        let receipt = lookup(&tx, project, actor, &plan)?;
        tx.commit().map_err(save::sql_error)?;
        receipt.ok_or_else(|| "HISTORY_INVALID".to_owned())
    })()
    .map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
    Ok(reply(&plan, "committed", Some(committed)))
}

fn reply(plan: &Plan, outcome: &str, receipt: Option<String>) -> Value {
    json!({
        "fingerprint":plan.fingerprint,"outcome":outcome,
        "receipt":receipt.map(|result|json!({"resultSchemaVersion":1,"resultJson":result})),
    })
}

#[cfg(test)]
mod tests;
