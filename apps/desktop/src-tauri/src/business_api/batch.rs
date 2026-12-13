pub(crate) mod revert;
mod span;
use super::{CONFLICT, DENIED, INVALID, MAX_REVISION, Purpose, display_control};
use crate::{
    history, ids, manuscripts,
    save::{self, Command, Effect},
};
use rusqlite::{Connection, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
pub(crate) use span::{AppliedBatch, EditSpan, present_span};
use std::collections::{BTreeMap, BTreeSet};

const MAX_ITEMS: usize = 12;
const MAX_FRAGMENT_CHARS: usize = 160;
const CONTEXT_CHARS: usize = 24;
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) difference: Option<LineDifference>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LineDifference {
    pub(super) before: String,
    pub(super) after: String,
    pub(super) omitted_prefix: bool,
    pub(super) omitted_suffix: bool,
    pub(super) original_line_ending: LineEnding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum LineEnding {
    CrLf,
    Lf,
    Cr,
    Eof,
}

impl LineEnding {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::CrLf => "CRLF",
            Self::Lf => "LF",
            Self::Cr => "CR",
            Self::Eof => "文件末尾",
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FailedItem {
    index: usize,
    command_id: String,
    document_id: String,
    chapter_id: String,
}

#[derive(Debug)]
pub(crate) struct Failure {
    pub(super) code: String,
    pub(super) item: Option<FailedItem>,
}

impl From<String> for Failure {
    fn from(code: String) -> Self {
        Self { code, item: None }
    }
}

impl From<&str> for Failure {
    fn from(code: &str) -> Self {
        code.to_owned().into()
    }
}

impl Failure {
    fn at(index: usize, edit: &Edit, code: String) -> Self {
        Self {
            code,
            item: Some(FailedItem {
                index,
                command_id: edit.command_id.clone(),
                document_id: edit.document_id.clone(),
                chapter_id: edit.chapter_id.clone(),
            }),
        }
    }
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

fn line_difference(text: &str, offset: usize, edit: &Edit) -> LineDifference {
    let start = text[..offset].rfind(['\n', '\r']).map_or(0, |at| at + 1);
    let tail = offset + edit.find.len();
    let end = text[tail..]
        .find(['\n', '\r'])
        .map_or(text.len(), |at| tail + at);
    let prefix = &text[start..offset];
    let suffix = &text[tail..end];
    let prefix_start = prefix
        .char_indices()
        .rev()
        .nth(CONTEXT_CHARS)
        .map_or(0, |(at, ch)| at + ch.len_utf8());
    let suffix_end = suffix
        .char_indices()
        .nth(CONTEXT_CHARS)
        .map_or(suffix.len(), |(at, _)| at);
    let original_line_ending = match &text.as_bytes()[end..] {
        [b'\r', b'\n', ..] => LineEnding::CrLf,
        [b'\r', ..] => LineEnding::Cr,
        [b'\n', ..] => LineEnding::Lf,
        _ => LineEnding::Eof,
    };
    let before = [&prefix[prefix_start..], &edit.find, &suffix[..suffix_end]].concat();
    let after = [
        &prefix[prefix_start..],
        &edit.replace,
        &suffix[..suffix_end],
    ]
    .concat();
    LineDifference {
        before,
        after,
        original_line_ending,
        omitted_prefix: prefix_start > 0,
        omitted_suffix: suffix_end < suffix.len(),
    }
}

fn line_number(text: &str, offset: usize, detailed: bool) -> usize {
    let before = &text.as_bytes()[..offset];
    before
        .iter()
        .enumerate()
        .filter(|&(at, &byte)| {
            byte == b'\n' || (detailed && byte == b'\r' && before.get(at + 1) != Some(&b'\n'))
        })
        .count()
        + 1
}

fn snapshot(work: &manuscripts::Work, edit: &Edit, detailed: bool) -> Result<Snapshot, String> {
    let chapter = save::selected(work, Some(&edit.chapter_id))?;
    let (offset, result) = patch(chapter, edit)?;
    Ok(Snapshot {
        work_id: work.id.clone(),
        work_title: work.title.clone(),
        chapter_title: chapter.title.clone(),
        block_id: chapter.block_id.clone(),
        block_revision: chapter.block_revision,
        offset_bytes: offset,
        line: line_number(&chapter.text, offset, detailed),
        before_sha256: hash_bytes(chapter.text.as_bytes()),
        after_sha256: hash_bytes(result.as_bytes()),
        difference: detailed.then(|| line_difference(&chapter.text, offset, edit)),
    })
}

#[cfg(test)]
pub(crate) fn preview(db: &Connection, project: &str, draft: Draft) -> Result<Plan, String> {
    preview_diagnostic(db, project, draft).map_err(|failure| failure.code)
}

pub(crate) fn preview_diagnostic(
    db: &Connection,
    project: &str,
    draft: Draft,
) -> Result<Plan, Failure> {
    draft.validate()?;
    if draft.project_id != project {
        return Err(DENIED.to_owned().into());
    }
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    let mut snapshots = Vec::with_capacity(draft.items.len());
    for (index, edit) in draft.items.iter().enumerate() {
        let summarize = || {
            let work = target_work(&tx, project, &edit.document_id)?;
            if work.revision != edit.expected_revision {
                return Err(CONFLICT.into());
            }
            snapshot(&work, edit, true)
        };
        snapshots.push(summarize().map_err(|code| Failure::at(index, edit, code))?);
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

#[cfg(test)]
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
    presented: Intent,
}

#[cfg(test)]
pub(super) fn approve(
    db: &Connection,
    lease: &str,
    actor: &str,
    purpose: Purpose,
    selection: Selection,
    consent: impl FnOnce(&[(&Edit, &Snapshot)]) -> bool,
) -> Result<Approval, String> {
    let presented = intent(
        db,
        &selection.plan.draft.project_id,
        actor,
        purpose,
        &selection,
    )
    .map_err(|e| e.code)?;
    approve_presented(lease, actor, purpose, selection, presented, |items, _| {
        consent(items)
    })
}

pub(super) fn approve_presented(
    lease: &str,
    actor: &str,
    purpose: Purpose,
    selection: Selection,
    presented: Intent,
    consent: impl FnOnce(&[(&Edit, &Snapshot)], &Intent) -> bool,
) -> Result<Approval, String> {
    let edits = selection.edits()?;
    if !ids::valid_id(lease) || !ids::valid_id(actor) || !consent(&edits, &presented) {
        return Err(DENIED.into());
    }
    Ok(Approval {
        lease: lease.into(),
        actor: actor.into(),
        purpose,
        selection,
        presented,
    })
}

struct Pending<'a> {
    edit: &'a Edit,
    snapshot: &'a Snapshot,
    revision: i64,
    command: Command<'a>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LineBoundary {
    Join,
    Split,
}

#[derive(PartialEq, Eq)]
pub(crate) struct ConsentItem {
    pub(super) document: super::Document,
    pub(super) chapter_title: String,
    pub(super) difference: LineDifference,
    pub(super) line: usize,
    pub(super) boundary: Option<LineBoundary>,
}

impl ConsentItem {
    fn new(
        document: super::Document,
        chapter: &manuscripts::Chapter,
        offset: usize,
        edit: &Edit,
    ) -> Self {
        let text = &chapter.text;
        let adjacent =
            text[..offset].ends_with('\r') && text[offset + edit.find.len()..].starts_with('\n');
        let boundary = if adjacent && edit.find.is_empty() {
            Some(LineBoundary::Split)
        } else if adjacent && edit.replace.is_empty() {
            Some(LineBoundary::Join)
        } else {
            None
        };
        // The original preview is part of the request fingerprint. Only the
        // live, verified consent view needs the CRLF boundary interpretation.
        let line = line_number(
            text,
            offset - usize::from(boundary == Some(LineBoundary::Split)),
            true,
        );
        Self {
            document,
            chapter_title: chapter.title.clone(),
            difference: line_difference(text, offset, edit),
            line,
            boundary,
        }
    }
}

pub(crate) enum Intent {
    Change(Vec<ConsentItem>),
    Receipt,
}

fn preflight(
    tx: &Transaction<'_>,
    project: &str,
    entries: &[Pending<'_>],
) -> Result<Vec<ConsentItem>, Failure> {
    let mut checked = BTreeSet::new();
    let mut descriptions = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let mut validate = || {
            let work = target_work(tx, project, &entry.edit.document_id)?;
            if work.revision != entry.edit.expected_revision
                || snapshot(&work, entry.edit, entry.snapshot.difference.is_some())?
                    != *entry.snapshot
            {
                return Err(CONFLICT.into());
            }
            // A sibling chapter's recovery draft shares the document revision.
            if checked.insert(&entry.edit.document_id)
                && super::has_document_draft(tx, project, &work.document_id)?
            {
                return Err(DRAFT_PENDING.into());
            }
            {
                let document = super::read_document(tx, project, &entry.edit.document_id)?;
                let chapter = save::selected(&work, Some(&entry.edit.chapter_id))?;
                let offset = entry.snapshot.offset_bytes;
                descriptions.push(ConsentItem::new(document, chapter, offset, entry.edit));
            }
            Ok(())
        };
        validate().map_err(|code| Failure::at(index, entry.edit, code))?;
    }
    Ok(descriptions)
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
    if work.revision + 1 != entry.revision
        || snapshot(&work, entry.edit, entry.snapshot.difference.is_some())? != *entry.snapshot
    {
        return Err(CONFLICT.into());
    }
    let (_, value) = patch(chapter, entry.edit)?;
    persist_change(tx, project, &work, entry, (trace, transaction), &value)
}

fn persist_change(
    tx: &Transaction<'_>,
    project: &str,
    work: &manuscripts::Work,
    entry: Pending<'_>,
    (trace, transaction): (&Value, &str),
    value: &str,
) -> Result<Value, String> {
    let chapter = save::selected(work, Some(&entry.edit.chapter_id))?;
    let mapping = crate::annotations::Mapping::exact(
        &chapter.text,
        value,
        entry.snapshot.offset_bytes,
        &entry.edit.find,
        &entry.edit.replace,
    )?;
    let now = ids::now_ms().max(work.updated_at).max(chapter.updated_at);
    let revision = manuscripts::set_text(tx, work, chapter, value, now)?;
    let (mut forward, mut inverse) = save::changes(chapter, value);
    forward["batch"] = trace.clone();
    inverse["batch"] = trace.clone();
    let span = EditSpan::approved(entry.edit, entry.snapshot);
    forward["editSpan"] = json!(span);
    inverse["editSpan"] = json!(span.inverse());
    history::on_save(tx, project, work, chapter, transaction, now, &forward)?;
    let result = sealed_result(entry.edit, entry.snapshot, revision, trace);
    entry.command.start(tx, work, now)?;
    entry.command.record_mapped(
        tx,
        work,
        now,
        Effect {
            result: result.clone(),
            forward,
            inverse,
            group: ids::new_id()?,
        },
        Some(mapping),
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
        "editSpan": EditSpan::approved(edit,snapshot),
    })
}

struct Prepared<'a> {
    trace: Value,
    transaction: String,
    entries: Vec<Pending<'a>>,
}

fn prepare<'a>(
    project: &'a str,
    actor: &str,
    selection: &'a Selection,
) -> Result<Prepared<'a>, String> {
    let plan = &selection.plan;
    if plan.draft.project_id != project {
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
    Ok(Prepared {
        trace,
        transaction,
        entries,
    })
}

fn sealed_group(
    tx: &Transaction<'_>,
    project: &str,
    entries: &[Pending<'_>],
    trace: &Value,
) -> Result<Option<Vec<String>>, Failure> {
    let mut receipts = Vec::new();
    let mut transactions = BTreeSet::new();
    let mut groups = BTreeSet::new();
    for (index, entry) in entries.iter().enumerate() {
        let mut check = || {
            let work = target_work(tx, project, &entry.edit.document_id)?;
            save::selected(&work, Some(&entry.edit.chapter_id))?;
            if let Some(receipt) = entry
                .command
                .sealed_document_receipt(tx, &entry.edit.document_id)?
            {
                let result: Value =
                    serde_json::from_str(&receipt.result_json).map_err(|_| INVALID_HISTORY)?;
                let mut expected = sealed_result(entry.edit, entry.snapshot, entry.revision, trace);
                span::verify_operations(tx, project, entry, &result, trace)?;
                if result.get("editSpan").is_none() {
                    expected
                        .as_object_mut()
                        .ok_or(INVALID_HISTORY)?
                        .remove("editSpan");
                }
                if result != expected
                    || !ids::valid_id(&receipt.transaction_id)
                    || !ids::valid_id(&receipt.operation_group_id)
                    || !groups.insert(receipt.operation_group_id)
                {
                    return Err(INVALID_HISTORY.into());
                }
                transactions.insert(receipt.transaction_id);
                receipts.push(receipt.result_json);
            }
            Ok(())
        };
        check().map_err(|code| Failure::at(index, entry.edit, code))?;
    }
    if receipts.is_empty() {
        Ok(None)
    } else if receipts.len() == entries.len() && transactions.len() == 1 {
        Ok(Some(receipts))
    } else {
        Err(INVALID_HISTORY.to_owned().into())
    }
}

pub(crate) fn intent(
    db: &Connection,
    project: &str,
    actor: &str,
    purpose: Purpose,
    selection: &Selection,
) -> Result<Intent, Failure> {
    let prepared = prepare(project, actor, selection)?;
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    let known = sealed_group(&tx, project, &prepared.entries, &prepared.trace)?.is_some();
    let intent = if known || purpose == Purpose::Recover {
        Intent::Receipt
    } else {
        Intent::Change(preflight(&tx, project, &prepared.entries)?)
    };
    tx.commit().map_err(save::sql_error)?;
    Ok(intent)
}

#[cfg(test)]
pub(crate) fn operate(
    db: &mut Connection,
    project: &str,
    lease: &str,
    actor: &str,
    purpose: Purpose,
    approval: Approval,
) -> Result<Value, String> {
    operate_diagnostic(db, project, lease, actor, purpose, approval).map_err(|failure| failure.code)
}

pub(crate) fn operate_diagnostic(
    db: &mut Connection,
    project: &str,
    lease: &str,
    actor: &str,
    purpose: Purpose,
    approval: Approval,
) -> Result<Value, Failure> {
    let selection = &approval.selection;
    let plan = &selection.plan;
    if project != plan.draft.project_id
        || lease != approval.lease
        || actor != approval.actor
        || purpose != approval.purpose
    {
        return Err(DENIED.into());
    }
    let Prepared {
        trace,
        transaction,
        entries,
    } = prepare(project, actor, selection)?;
    let mode = match purpose {
        Purpose::Execute => TransactionBehavior::Immediate,
        Purpose::Recover => TransactionBehavior::Deferred,
    };
    let tx = db
        .transaction_with_behavior(mode)
        .map_err(save::sql_error)?;
    let sealed = sealed_group(&tx, project, &entries, &trace)?;
    let (outcome, receipts) = match sealed {
        Some(receipts) => ("replayed", receipts),
        None if purpose == Purpose::Recover => ("notCommitted", Vec::new()),
        None => {
            let Intent::Change(confirmed) = approval.presented else {
                // A receipt lookup must never become a mutation if the
                // observed group disappears before this transaction.
                return Err(DENIED.into());
            };
            if preflight(&tx, project, &entries)? != confirmed {
                return Err(CONFLICT.into());
            }
            let mut receipts = Vec::with_capacity(entries.len());
            for (index, entry) in entries.into_iter().enumerate() {
                let edit = entry.edit;
                let result = apply_one(&tx, project, entry, &trace, &transaction)
                    .map_err(|code| Failure::at(index, edit, code))?;
                receipts.push(result.to_string());
            }
            ("committed", receipts)
        }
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
