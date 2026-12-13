use super::{CONFLICT, DENIED, INVALID, MAX_REVISION, Purpose, display_control};
use crate::{
    history, ids, manuscripts,
    save::{self, Command, Effect},
};
use rusqlite::{Connection, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

const MAX_ITEMS: usize = 12;
const MAX_FRAGMENT_CHARS: usize = 160;
const EXACT_MATCH_REQUIRED: &str = "BATCH_EXACT_MATCH_REQUIRED";
const DRAFT_PENDING: &str = "BATCH_DRAFT_PENDING";
const INVALID_HISTORY: &str = "HISTORY_INVALID";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Draft {
    pub(super) project_id: String,
    pub(super) batch_id: String,
    pub(super) items: Vec<Edit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Edit {
    pub(super) command_id: String,
    pub(super) document_id: String,
    pub(super) chapter_id: String,
    pub(super) expected_revision: i64,
    pub(super) find: String,
    pub(super) replace: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Plan {
    pub(super) draft: Draft,
    pub(super) snapshots: Vec<Snapshot>,
    pub(super) fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Snapshot {
    pub(super) work_id: String,
    pub(super) work_title: String,
    pub(super) chapter_title: String,
    block_id: String,
    block_revision: i64,
    pub(super) offset_bytes: usize,
    pub(super) line: usize,
    pub(super) before_sha256: String,
    pub(super) after_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Selection {
    pub(super) plan: Plan,
    pub(super) selected_command_ids: Vec<String>,
}

impl Draft {
    fn validate(&self) -> Result<(), String> {
        if !ids::valid_id(&self.project_id)
            || !ids::valid_id(&self.batch_id)
            || self.items.is_empty()
            || self.items.len() > MAX_ITEMS
        {
            return Err(INVALID.into());
        }
        let mut keys = BTreeSet::new();
        let mut targets = BTreeSet::new();
        let mut revisions = BTreeMap::new();
        for edit in &self.items {
            if ![&edit.command_id, &edit.document_id, &edit.chapter_id]
                .into_iter()
                .all(|id| ids::valid_id(id))
                || edit.command_id == self.batch_id
                || !keys.insert(&edit.command_id)
                || !targets.insert((&edit.document_id, &edit.chapter_id))
                || !(1..MAX_REVISION).contains(&edit.expected_revision)
                || edit.find.is_empty()
                || edit.find == edit.replace
                || [&edit.find, &edit.replace].into_iter().any(|fragment| {
                    fragment.chars().count() > MAX_FRAGMENT_CHARS
                        || fragment.chars().any(display_control)
                })
                || revisions
                    .insert(&edit.document_id, edit.expected_revision)
                    .is_some_and(|revision| revision != edit.expected_revision)
            {
                return Err(INVALID.into());
            }
        }
        Ok(())
    }
}

fn hash_bytes(value: &[u8]) -> String {
    format!("{:x}", Sha256::digest(value))
}

fn fingerprint(value: &impl Serialize) -> Result<String, String> {
    let bytes = serde_jcs::to_vec(value).map_err(|_| INVALID)?;
    Ok(hash_bytes(&bytes))
}

fn plan_fingerprint(draft: &Draft, snapshots: &[Snapshot]) -> Result<String, String> {
    fingerprint(&(
        "vss.codex.batch.chapter-replace.v1",
        "development",
        draft,
        snapshots,
    ))
}

fn valid_hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

impl Selection {
    pub(super) fn edits(&self) -> Result<Vec<(&Edit, &Snapshot)>, String> {
        let Plan {
            draft,
            snapshots,
            fingerprint,
        } = &self.plan;
        draft.validate()?;
        if snapshots.len() != draft.items.len()
            || self.selected_command_ids.is_empty()
            || self.selected_command_ids.len() > draft.items.len()
            || snapshots.iter().any(|snapshot| {
                !ids::valid_id(&snapshot.work_id)
                    || !ids::valid_id(&snapshot.block_id)
                    || !valid_hash(&snapshot.before_sha256)
                    || !valid_hash(&snapshot.after_sha256)
                    || snapshot.line == 0
                    || !(1..MAX_REVISION).contains(&snapshot.block_revision)
            })
        {
            return Err(INVALID.into());
        }
        if plan_fingerprint(draft, snapshots)? != *fingerprint {
            return Err("BATCH_PREVIEW_MISMATCH".into());
        }
        let selected = self.selected_command_ids.iter().collect::<BTreeSet<_>>();
        let items = draft
            .items
            .iter()
            .zip(snapshots)
            .filter(|(item, _)| selected.contains(&item.command_id))
            .collect::<Vec<_>>();
        if items.len() != self.selected_command_ids.len() {
            return Err(INVALID.into());
        }
        Ok(items)
    }
}

fn patch(chapter: &manuscripts::Chapter, edit: &Edit) -> Result<(usize, String), String> {
    let offset = chapter.text.find(&edit.find).ok_or(EXACT_MATCH_REQUIRED)?;
    // Search past the first code point, not past the entire match. Repeated
    // overlapping occurrences also make a requested literal ambiguous.
    let next = offset + edit.find.chars().next().ok_or(INVALID)?.len_utf8();
    if chapter.text[next..].contains(&edit.find) {
        return Err(EXACT_MATCH_REQUIRED.into());
    }
    let mut result = chapter.text.clone();
    result.replace_range(offset..offset + edit.find.len(), &edit.replace);
    Ok((offset, result))
}

fn snapshot(work: &manuscripts::Work, edit: &Edit) -> Result<Snapshot, String> {
    let chapter = save::selected(work, Some(&edit.chapter_id))?;
    let (offset, result) = patch(chapter, edit)?;
    Ok(Snapshot {
        work_id: work.id.clone(),
        work_title: work.title.clone(),
        chapter_title: chapter.title.clone(),
        block_id: chapter.block_id.clone(),
        block_revision: chapter.block_revision,
        offset_bytes: offset,
        line: chapter.text.as_bytes()[..offset]
            .iter()
            .filter(|&&byte| byte == b'\n')
            .count()
            + 1,
        before_sha256: hash_bytes(chapter.text.as_bytes()),
        after_sha256: hash_bytes(result.as_bytes()),
    })
}

pub(crate) fn preview(db: &Connection, project: &str, draft: Draft) -> Result<Plan, String> {
    draft.validate()?;
    if draft.project_id != project {
        return Err(DENIED.into());
    }
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    let mut snapshots = Vec::with_capacity(draft.items.len());
    for edit in &draft.items {
        let work = target_work(&tx, project, &edit.document_id)?;
        if work.revision != edit.expected_revision {
            return Err(CONFLICT.into());
        }
        snapshots.push(snapshot(&work, edit)?);
    }
    let fingerprint = plan_fingerprint(&draft, &snapshots)?;
    tx.commit().map_err(save::sql_error)?;
    Ok(Plan {
        draft,
        snapshots,
        fingerprint,
    })
}

fn target_work(
    db: &Connection,
    project: &str,
    document: &str,
) -> Result<manuscripts::Work, String> {
    super::read_document(db, project, document)?;
    manuscripts::get(db, project, document)
}

pub(crate) fn consent_target(
    db: &Connection,
    project: &str,
    document: &str,
    chapter: &str,
) -> Result<(super::Document, String), String> {
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    let metadata = super::read_document(&tx, project, document)?;
    let work = manuscripts::get(&tx, project, document)?;
    let chapter_title = save::selected(&work, Some(chapter))?.title.clone();
    tx.commit().map_err(save::sql_error)?;
    Ok((metadata, chapter_title))
}

pub(crate) fn chapter_targets(
    db: &Connection,
    project: &str,
    document: &str,
) -> Result<Value, String> {
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    let work = target_work(&tx, project, document)?;
    let chapters = work
        .chapters
        .iter()
        .filter(|chapter| !chapter.archived)
        .take(2001)
        .map(|chapter| json!({"id":chapter.id,"title":chapter.title}))
        .collect::<Vec<_>>();
    if chapters.len() > 2000 {
        return Err("RESULT_LIMIT".into());
    }
    tx.commit().map_err(save::sql_error)?;
    Ok(json!({"documentId":work.document_id,"revision":work.revision,"chapters":chapters}))
}

pub(crate) struct Approval {
    lease: String,
    actor: String,
    purpose: Purpose,
    selection: Selection,
}

pub(super) fn approve(
    lease: &str,
    actor: &str,
    purpose: Purpose,
    selection: Selection,
    consent: impl FnOnce(&[(&Edit, &Snapshot)]) -> bool,
) -> Result<Approval, String> {
    let edits = selection.edits()?;
    if !ids::valid_id(lease) || !ids::valid_id(actor) || !consent(&edits) {
        return Err(DENIED.into());
    }
    Ok(Approval {
        lease: lease.into(),
        actor: actor.into(),
        purpose,
        selection,
    })
}

struct Pending<'a> {
    edit: &'a Edit,
    snapshot: &'a Snapshot,
    revision: i64,
    command: Command<'a>,
}

fn preflight(tx: &Transaction<'_>, project: &str, entries: &[Pending<'_>]) -> Result<(), String> {
    let mut checked = BTreeSet::new();
    for entry in entries {
        let work = manuscripts::get(tx, project, &entry.edit.document_id)?;
        if work.revision != entry.edit.expected_revision
            || snapshot(&work, entry.edit)? != *entry.snapshot
        {
            return Err(CONFLICT.into());
        }
        // Document revision is shared across its chapters. Changing any of
        // them would make pending unsaved input on another chapter stale.
        if checked.insert(&entry.edit.document_id)
            && super::has_document_draft(tx, project, &work.document_id)?
        {
            return Err(DRAFT_PENDING.into());
        }
    }
    Ok(())
}

fn apply_one(
    tx: &Transaction<'_>,
    project: &str,
    entry: Pending<'_>,
    trace: &Value,
    transaction: &str,
) -> Result<Value, String> {
    let work = target_work(tx, project, &entry.edit.document_id)?;
    let chapter = save::selected(&work, Some(&entry.edit.chapter_id))?;
    if work.revision + 1 != entry.revision || snapshot(&work, entry.edit)? != *entry.snapshot {
        return Err(CONFLICT.into());
    }
    let (_, value) = patch(chapter, entry.edit)?;
    let now = ids::now_ms().max(work.updated_at).max(chapter.updated_at);
    let revision = manuscripts::set_text(tx, &work, chapter, &value, now)?;
    let (mut forward, mut inverse) = save::changes(chapter, &value);
    forward["batch"] = trace.clone();
    inverse["batch"] = trace.clone();
    history::on_save(tx, project, &work, chapter, transaction, now, &forward)?;
    let result = sealed_result(entry.edit, entry.snapshot, revision, trace);
    entry.command.start(tx, &work, now)?;
    entry.command.record_mapped(
        tx,
        &work,
        now,
        Effect {
            result: result.clone(),
            forward,
            inverse,
            group: ids::new_id()?,
        },
        Some((&entry.edit.find, &entry.edit.replace)),
    )?;
    Ok(result)
}

fn sealed_result(edit: &Edit, snapshot: &Snapshot, revision: i64, trace: &Value) -> Value {
    json!({
        "document_id": edit.document_id,
        "chapter_id": edit.chapter_id,
        "revision": revision,
        "command_id": edit.command_id,
        "before_sha256": snapshot.before_sha256,
        "after_sha256": snapshot.after_sha256,
        "batch": trace,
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
    let selection = &approval.selection;
    let plan = &selection.plan;
    if project != plan.draft.project_id
        || lease != approval.lease
        || actor != approval.actor
        || purpose != approval.purpose
    {
        return Err(DENIED.into());
    }
    let edits = selection.edits()?;
    let selected = edits
        .iter()
        .map(|(edit, _)| &edit.command_id)
        .collect::<Vec<_>>();
    let trace = json!({
        "origin": "desktop_cli",
        "actor_id": actor,
        "batch_id": plan.draft.batch_id,
        "plan_fingerprint": plan.fingerprint,
        "selection_fingerprint": fingerprint(&("vss.codex.batch.selection.v1", &plan.fingerprint, selected))?,
    });
    let transaction = ids::new_id()?;
    let mut revisions = BTreeMap::new();
    let mut entries = Vec::with_capacity(edits.len());
    for (edit, snapshot) in edits {
        let revision = revisions
            .entry(&edit.document_id)
            .or_insert(edit.expected_revision);
        *revision += 1;
        if *revision > MAX_REVISION {
            return Err(CONFLICT.into());
        }
        let command = Command::new_cli_save(
            project,
            actor,
            &edit.command_id,
            &transaction,
            json!({"batch":trace,"edit":edit,"result_revision":*revision}),
        )?;
        entries.push(Pending {
            edit,
            snapshot,
            revision: *revision,
            command,
        });
    }
    let mode = match purpose {
        Purpose::Execute => TransactionBehavior::Immediate,
        Purpose::Recover => TransactionBehavior::Deferred,
    };
    let tx = db
        .transaction_with_behavior(mode)
        .map_err(save::sql_error)?;
    let mut receipts = Vec::new();
    let mut committed_transactions = BTreeSet::new();
    let mut committed_groups = BTreeSet::new();
    for entry in &entries {
        let work = target_work(&tx, project, &entry.edit.document_id)?;
        save::selected(&work, Some(&entry.edit.chapter_id))?;
        if let Some(receipt) = entry
            .command
            .sealed_document_receipt(&tx, &entry.edit.document_id)?
        {
            let result: Value =
                serde_json::from_str(&receipt.result_json).map_err(|_| INVALID_HISTORY)?;
            if result != sealed_result(entry.edit, entry.snapshot, entry.revision, &trace)
                || !ids::valid_id(&receipt.transaction_id)
                || !ids::valid_id(&receipt.operation_group_id)
                || !committed_groups.insert(receipt.operation_group_id)
            {
                return Err(INVALID_HISTORY.into());
            }
            committed_transactions.insert(receipt.transaction_id);
            receipts.push(receipt.result_json);
        }
    }
    let outcome = if receipts.len() == entries.len() && committed_transactions.len() == 1 {
        "replayed"
    } else if !receipts.is_empty() {
        return Err(INVALID_HISTORY.into());
    } else if purpose == Purpose::Recover {
        "notCommitted"
    } else {
        preflight(&tx, project, &entries)?;
        for entry in entries {
            let result = apply_one(&tx, project, entry, &trace, &transaction)?;
            receipts.push(result.to_string());
        }
        "committed"
    };
    tx.commit().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
    Ok(json!({
        "batchId": plan.draft.batch_id,
        "previewFingerprint": plan.fingerprint,
        "selectionFingerprint": trace["selection_fingerprint"],
        "outcome": outcome,
        "receipts": receipts.into_iter().map(|result| json!({
            "resultSchemaVersion": 1, "resultJson":result, "replayed":outcome == "replayed"
        })).collect::<Vec<_>>(),
    }))
}

#[cfg(test)]
mod tests;
