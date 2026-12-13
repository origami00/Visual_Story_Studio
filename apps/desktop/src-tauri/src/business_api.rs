use crate::{
    ids,
    save::{self, Command, Effect},
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub(crate) mod batch;
pub(crate) mod chapter_structure;
pub(crate) mod inspect;
#[cfg(windows)]
mod native;
#[cfg(windows)]
pub(crate) use native::dispatch;
#[cfg(test)]
mod story_path;
#[cfg(test)]
mod tests;

const INVALID: &str = "COMMAND_INVALID";
const DENIED: &str = "COMMAND_PERMISSION_DENIED";
const CONFLICT: &str = "REVISION_CONFLICT";
const MISSING: &str = "TARGET_NOT_FOUND";
const MAX_REVISION: i64 = 9_007_199_254_740_991;
const MAX_REQUEST: usize = 64 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Envelope {
    schema_version: u8,
    environment_id: String,
    command: Call,
}

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Call {
    // Empty struct variants still enforce the schema's additionalProperties:
    // false. Internally tagged unit variants can ignore a trailing map.
    Status {},
    ListProjects {},
    ListDocuments {
        project_id: String,
    },
    ListStoryNodes {
        project_id: String,
        work_id: String,
        after_node_id: Option<String>,
    },
    InspectStoryNode {
        project_id: String,
        work_id: String,
        node_id: String,
        document_id: Option<String>,
    },
    PreviewRename {
        project_id: String,
        document_id: String,
        title: String,
    },
    Rename {
        project_id: String,
        document_id: String,
        title: String,
        expected_revision: i64,
        command_id: String,
    },
    RecoverRename {
        project_id: String,
        document_id: String,
        title: String,
        expected_revision: i64,
        command_id: String,
    },
    BatchPreview {
        draft: batch::Draft,
    },
    ListBatchChapters {
        project_id: String,
        document_id: String,
    },
    BatchApply {
        selection: batch::Selection,
    },
    BatchReview {
        selection: batch::Selection,
    },
    BatchRevert {
        request: batch::revert::Request,
    },
    BatchRecoverRevert {
        request: batch::revert::Request,
    },
    BatchRecover {
        selection: batch::Selection,
    },
    PreviewChapterStructure {
        draft: chapter_structure::Draft,
    },
    ApplyChapterStructure {
        plan: chapter_structure::Plan,
    },
    RecoverChapterStructure {
        plan: chapter_structure::Plan,
    },
}

fn parse(bytes: &[u8]) -> Result<Call, String> {
    if bytes.len() > MAX_REQUEST {
        return Err(INVALID.into());
    }
    let envelope: Envelope = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    if envelope.schema_version != 1 {
        return Err(INVALID.into());
    }
    if envelope.environment_id != "development" {
        return Err("ENVIRONMENT_MISMATCH".into());
    }
    match &envelope.command {
        Call::ListStoryNodes {
            project_id,
            work_id,
            after_node_id,
        } => inspect::validate_ids(project_id, work_id, after_node_id.as_deref(), None)?,
        Call::InspectStoryNode {
            project_id,
            work_id,
            node_id,
            document_id,
        } => inspect::validate_ids(project_id, work_id, Some(node_id), document_id.as_deref())?,
        Call::BatchReview { selection } => {
            selection.edits()?;
        }
        Call::BatchRevert { request } | Call::BatchRecoverRevert { request } => {
            request.validate()?
        }
        Call::PreviewChapterStructure { draft } => draft.validate()?,
        Call::ApplyChapterStructure { plan } | Call::RecoverChapterStructure { plan } => {
            plan.draft.validate()?;
        }
        _ => {}
    }
    Ok(envelope.command)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Document {
    id: String,
    work_id: String,
    work_title: String,
    title: String,
    revision: i64,
}

pub(crate) fn read_document(
    db: &Connection,
    project: &str,
    document: &str,
) -> Result<Document, String> {
    if !ids::valid_id(document) {
        return Err(INVALID.into());
    }
    db.query_row(
        "SELECT d.id,w.id,w.name,d.title,d.revision FROM documents d JOIN works w ON w.id=d.work_id
         JOIN projects p ON p.id=w.project_id WHERE p.id=?1 AND d.id=?2 AND p.deleted_at IS NULL
         AND w.deleted_at IS NULL AND w.archived_at IS NULL AND d.deleted_at IS NULL AND d.status<>'archived'",
        params![project, document],
        read_row,
    )
    .optional()
    .map_err(save::sql_error)?
    .ok_or_else(|| MISSING.into())
}

fn read_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Document> {
    Ok(Document {
        id: row.get(0)?,
        work_id: row.get(1)?,
        work_title: row.get(2)?,
        title: row.get(3)?,
        revision: row.get(4)?,
    })
}

pub(crate) fn documents(db: &Connection, project: &str) -> Result<Vec<Document>, String> {
    let mut stmt=db.prepare_cached(
        "SELECT d.id,w.id,w.name,d.title,d.revision FROM documents d JOIN works w ON w.id=d.work_id
         JOIN projects p ON p.id=w.project_id WHERE p.id=?1 AND p.deleted_at IS NULL
         AND w.deleted_at IS NULL AND w.archived_at IS NULL AND d.deleted_at IS NULL AND d.status<>'archived'
         ORDER BY w.name,d.title,d.id LIMIT 2001",
    ).map_err(save::sql_error)?;
    let docs = stmt
        .query_map([project], read_row)
        .map_err(save::sql_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(save::sql_error)?;
    if docs.len() > 2000 {
        return Err("RESULT_LIMIT".into());
    }
    Ok(docs)
}

fn has_document_draft(db: &Connection, project: &str, document: &str) -> Result<bool, String> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM save_checkpoints WHERE project_id=?1 AND environment_id='development'
         AND entity_type='document' AND entity_id=?2 AND status='available')",
        params![project,document], |row| row.get(0),
    ).map_err(save::sql_error)
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Rename {
    project_id: String,
    document_id: String,
    title: String,
    expected_revision: i64,
    command_id: String,
}

fn display_control(c: char) -> bool {
    c.is_control()
        || matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{2028}'|'\u{2029}')
}

fn title(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 100 || value.chars().any(display_control) {
        return Err(INVALID.into());
    }
    Ok(trimmed.into())
}

impl Rename {
    fn new(
        project_id: String,
        document_id: String,
        title_raw: String,
        expected_revision: i64,
        command_id: String,
    ) -> Result<Self, String> {
        if ![&project_id, &document_id, &command_id]
            .into_iter()
            .all(|id| ids::valid_id(id))
            || !(1..MAX_REVISION).contains(&expected_revision)
        {
            return Err(INVALID.into());
        }
        Ok(Self {
            project_id,
            document_id,
            title: title(&title_raw)?,
            expected_revision,
            command_id,
        })
    }

    fn command(&self, actor: &str) -> Result<Command<'_>, String> {
        Command::new_cli(
            &self.project_id,
            actor,
            &self.command_id,
            json!({"document_id":self.document_id,"expected_revision":self.expected_revision,"title":self.title}),
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose {
    Execute,
    Recover,
}

pub(crate) struct Approval {
    lease: String,
    actor: String,
    purpose: Purpose,
    request: Rename,
    observed: Document,
}

fn approve(
    lease: &str,
    actor: &str,
    purpose: Purpose,
    request: &Rename,
    observed: Document,
    consent: impl FnOnce(&Document) -> bool,
) -> Result<Approval, String> {
    if request.document_id != observed.id || !consent(&observed) {
        return Err(DENIED.into());
    }
    Ok(Approval {
        lease: lease.into(),
        actor: actor.into(),
        purpose,
        request: request.clone(),
        observed,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RenameReply {
    result_schema_version: u8,
    result_json: String,
    replayed: bool,
}

fn reply(value: Value, replayed: bool, request: &Rename) -> Result<RenameReply, String> {
    if value["document_id"].as_str() != Some(&request.document_id)
        || value["title"].as_str() != Some(&request.title)
        || value["revision"].as_i64() != Some(request.expected_revision + 1)
    {
        return Err("HISTORY_INVALID".into());
    }
    Ok(RenameReply {
        result_schema_version: 1,
        result_json: value.to_string(),
        replayed,
    })
}

// An unsectioned legacy draft uses one shared editing revision for the
// document and its standalone block. Advance that counter without touching
// the block's bytes, identity, or content timestamp.
fn retain_legacy_revision(
    db: &Connection,
    project: &str,
    current: &Document,
) -> Result<Option<String>, String> {
    let legacy: bool = db
        .query_row(
            "SELECT EXISTS(
        SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id
        WHERE d.id=?1 AND w.id=?2 AND w.project_id=?3 AND d.document_type IN ('notes','novel')
          AND d.editor_type='novel' AND d.format='prose' AND d.assembly_mode='custom'
          AND NOT EXISTS(SELECT 1 FROM document_sections s WHERE s.document_id=d.id))",
            params![current.id, current.work_id, project],
            |r| r.get(0),
        )
        .map_err(save::sql_error)?;
    if !legacy {
        return Ok(None);
    }
    let work = crate::manuscripts::get(db, project, &current.id)?;
    let chapter = work.chapters.first().ok_or("HISTORY_INVALID")?;
    save::require_one(db.execute(
        "UPDATE content_blocks SET revision=revision+1 WHERE id=?1 AND origin_document_id=?2
         AND owner_document_id=?2 AND deleted_at IS NULL AND revision=?3",
        params![chapter.block_id, current.id, current.revision],
    ))?;
    Ok(Some(chapter.block_id.clone()))
}

pub(crate) fn operate(
    db: &mut Connection,
    project: &str,
    lease: &str,
    actor: &str,
    purpose: Purpose,
    request: &Rename,
    approval: Approval,
) -> Result<Option<RenameReply>, String> {
    if project != request.project_id
        || lease != approval.lease
        || actor != approval.actor
        || purpose != approval.purpose
        || *request != approval.request
    {
        return Err(DENIED.into());
    }
    let command = request.command(actor)?;
    let mode = if purpose == Purpose::Execute {
        TransactionBehavior::Immediate
    } else {
        TransactionBehavior::Deferred
    };
    let tx = db
        .transaction_with_behavior(mode)
        .map_err(save::sql_error)?;
    let current = read_document(&tx, &request.project_id, &request.document_id)?;
    if current != approval.observed {
        return Err(CONFLICT.into());
    }
    if let Some(previous) = command.replay_scoped(
        &tx,
        &request.document_id,
        "document",
        Some(&request.document_id),
    )? {
        let answer = reply(previous, true, request)?;
        tx.commit().map_err(save::sql_error)?;
        return Ok(Some(answer));
    }
    if purpose == Purpose::Recover {
        tx.commit().map_err(save::sql_error)?;
        return Ok(None);
    }
    if current.revision != request.expected_revision
        || current.title == request.title
        || has_document_draft(&tx, project, &current.id)?
    {
        return Err(CONFLICT.into());
    }
    let assembly =
        crate::assembly::history::before_rename(&tx, project, &current.work_id, &current.id)?;
    let legacy_block = retain_legacy_revision(&tx, project, &current)?;
    let now = ids::now_ms();
    let next = request.expected_revision + 1;
    save::require_one(tx.execute(
        "UPDATE documents SET title=?1,revision=?2,updated_at=max(updated_at,?3)
         WHERE id=?4 AND work_id=?5 AND revision=?6 AND deleted_at IS NULL AND status<>'archived'",
        params![
            request.title,
            next,
            now,
            request.document_id,
            current.work_id,
            current.revision
        ],
    ))?;
    if let Some(before) = assembly {
        crate::assembly::history::rename(&tx, before, &request.title, command.transaction(), now)?;
    }
    let result = json!({"document_id":request.document_id,"title":request.title,"revision":next});
    let response = reply(result.clone(), false, request)?;
    command.commit_scoped(tx,&request.document_id,"document",&request.document_id,now,Effect{
        result,group:ids::new_id()?,
        forward:json!({"origin":"desktop_cli","actor_id":actor,"legacy_block_id":legacy_block,"title":request.title,"revision":next}),
        inverse:json!({"origin":"desktop_cli","actor_id":actor,"legacy_block_id":legacy_block,"title":current.title,"revision":current.revision}),
    })?;
    Ok(Some(response))
}
