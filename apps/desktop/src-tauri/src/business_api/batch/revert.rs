//! Review one authenticated Codex selection. A reversal appends a second,
//! all-or-nothing group. It never deletes or rewrites the original receipts.
use super::*;
const STALE: &str = "BATCH_PREVIEW_MISMATCH";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub(in crate::business_api) selection: Selection,
    pub(in crate::business_api) review_fingerprint: String,
    pub(in crate::business_api) batch_id: String,
    pub(in crate::business_api) command_ids: Vec<String>,
}

impl Request {
    pub(in crate::business_api) fn validate(&self) -> Result<(), String> {
        if self.selection.edits()?.len() != self.command_ids.len()
            || !valid_hash(&self.review_fingerprint)
        {
            return Err(INVALID.into());
        }
        let draft = &self.selection.plan.draft;
        let mut reserved: BTreeSet<_> = draft.items.iter().map(|e| &e.command_id).collect();
        reserved.insert(&draft.batch_id);
        if std::iter::once(&self.batch_id)
            .chain(self.command_ids.iter())
            .any(|id| !ids::valid_id(id) || !reserved.insert(id))
        {
            return Err(INVALID.into());
        }
        Ok(())
    }
}

fn heads(source: &Prepared<'_>) -> BTreeMap<String, i64> {
    source
        .entries
        .iter()
        .map(|entry| (entry.edit.document_id.clone(), entry.revision))
        .collect()
}

fn review_hash(source: &Prepared<'_>) -> Result<String, String> {
    fingerprint(&("vss.codex.batch.review.v1", &source.trace, heads(source)))
}

// Only a verified receipt set can supply offsets for an inverse. The post-image
// may contain many identical strings, or the user may have removed a string.
fn reverse_text(
    chapter: &manuscripts::Chapter,
    prior: &Edit,
    proof: &Snapshot,
) -> Result<String, String> {
    let from = proof.offset_bytes;
    let to = from
        .checked_add(prior.replace.len())
        .ok_or(INVALID_HISTORY)?;
    if chapter.id != prior.chapter_id
        || chapter.block_id != proof.block_id
        || chapter.block_revision != proof.block_revision + 1
        || hash_bytes(chapter.text.as_bytes()) != proof.after_sha256
        || chapter.text.get(from..to) != Some(prior.replace.as_str())
    {
        return Err(CONFLICT.into());
    }
    let mut text = chapter.text.clone();
    text.replace_range(from..to, &prior.find);
    if hash_bytes(text.as_bytes()) != proof.before_sha256 {
        return Err(INVALID_HISTORY.into());
    }
    Ok(text)
}

pub(crate) fn review(
    db: &Connection,
    project: &str,
    actor: &str,
    selection: &Selection,
) -> Result<Value, Failure> {
    let source = prepare(project, actor, selection)?;
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    let known = sealed_group(&tx, project, &source.entries, &source.trace)?.is_some();
    let mut eligible = known;
    let mut items = Vec::new();
    if known {
        let heads = heads(&source);
        for (index, entry) in source.entries.iter().enumerate() {
            let edit = entry.edit;
            let proof = entry.snapshot;
            let inspect = || -> Result<Value, String> {
                let work = target_work(&tx, project, &edit.document_id)?;
                let chapter = save::selected(&work, Some(&edit.chapter_id))?;
                let expected = heads[&edit.document_id];
                let exact = hash_bytes(chapter.text.as_bytes()) == proof.after_sha256;
                let status = if super::super::has_document_draft(&tx, project, &edit.document_id)? {
                    "pendingDraft"
                } else if !exact {
                    "contentChanged"
                } else if work.id != proof.work_id
                    || work.revision != expected
                    || chapter.block_id != proof.block_id
                    || chapter.block_revision != proof.block_revision + 1
                {
                    "revisionChanged"
                } else if expected
                    > MAX_REVISION
                        - source
                            .entries
                            .iter()
                            .filter(|i| i.edit.document_id == edit.document_id)
                            .count() as i64
                    || chapter.block_revision >= MAX_REVISION
                {
                    "revisionLimit"
                } else {
                    reverse_text(chapter, edit, proof)?;
                    "ready"
                };
                Ok(
                    json!({"commandId":edit.command_id,"documentId":edit.document_id,"chapterId":edit.chapter_id,
                    "resultRevision":entry.revision,"expectedHeadRevision":expected,"currentRevision":work.revision,
                    "matchesResult":exact,"status":status}),
                )
            };
            let item = inspect().map_err(|code| Failure::at(index, edit, code))?;
            eligible &= item["status"] == "ready";
            items.push(item)
        }
    }
    let hash = eligible.then(|| review_hash(&source)).transpose()?;
    tx.commit().map_err(save::sql_error)?;
    Ok(
        json!({"batchId":selection.plan.draft.batch_id,"selectionFingerprint":source.trace["selection_fingerprint"],
        "outcome":if known{"reviewed"}else{"notCommitted"},"canRevert":eligible,"reviewFingerprint":hash,"items":items}),
    )
}

struct Inverse {
    rows: Vec<(Edit, Snapshot, i64)>,
    trace: Value,
}

impl Inverse {
    fn new(source: &Prepared<'_>, request: &Request, actor: &str) -> Result<Self, String> {
        request.validate()?;
        if review_hash(source)? != request.review_fingerprint {
            return Err(STALE.into());
        }
        let heads = heads(source);
        let mut next = heads.clone();
        let mut rows = Vec::with_capacity(source.entries.len());
        for (item, key) in source.entries.iter().zip(&request.command_ids) {
            let doc = &item.edit.document_id;
            let revision = next.get_mut(doc).ok_or(INVALID_HISTORY)?;
            *revision += 1;
            if *revision > MAX_REVISION || item.snapshot.block_revision >= MAX_REVISION - 1 {
                return Err(CONFLICT.into());
            }
            let mut edit = item.edit.clone();
            edit.command_id = key.clone();
            edit.expected_revision = heads[doc];
            std::mem::swap(&mut edit.find, &mut edit.replace);
            let mut proof = item.snapshot.clone();
            std::mem::swap(&mut proof.before_sha256, &mut proof.after_sha256);
            proof.block_revision += 1;
            proof.difference = None;
            rows.push((edit, proof, *revision))
        }
        let trace = json!({
            "origin":"desktop_cli","actor_id":actor,"batch_id":request.batch_id,
            "plan_fingerprint":request.review_fingerprint,
            "selection_fingerprint":fingerprint(&("vss.codex.batch.revert.v1",&request.review_fingerprint,
                &request.batch_id,&request.command_ids))?,
            "reverts_batch_id":source.trace["batch_id"],
            "reverts_selection_fingerprint":source.trace["selection_fingerprint"]
        });
        Ok(Self { rows, trace })
    }

    fn prepare<'a>(&'a self, project: &'a str, actor: &str) -> Result<Prepared<'a>, String> {
        let transaction = ids::new_id()?;
        let mut entries = Vec::with_capacity(self.rows.len());
        for (edit, snapshot, revision) in &self.rows {
            let command = Command::new_cli_save(
                project,
                actor,
                &edit.command_id,
                &transaction,
                json!({"batch":self.trace,"edit":edit,"result_revision":revision}),
            )?;
            entries.push(Pending {
                edit,
                snapshot,
                revision: *revision,
                command,
            });
        }
        Ok(Prepared {
            entries,
            trace: self.trace.clone(),
            transaction,
        })
    }
}

#[derive(PartialEq, Eq)]
pub(crate) struct Confirmation {
    pub(in crate::business_api) edit: Edit,
    pub(in crate::business_api) proof: Snapshot,
    pub(in crate::business_api) details: ConsentItem,
}

fn inspect(
    tx: &Transaction<'_>,
    project: &str,
    source: &Prepared<'_>,
    inverse: &Prepared<'_>,
) -> Result<Vec<Confirmation>, Failure> {
    let mut checks = Vec::new();
    for (index, (old, item)) in source.entries.iter().zip(&inverse.entries).enumerate() {
        let edit = item.edit;
        let mut verify = || -> Result<(), String> {
            let work = target_work(tx, project, &edit.document_id)?;
            if work.id != item.snapshot.work_id || work.revision != edit.expected_revision {
                return Err(CONFLICT.into());
            }
            if super::super::has_document_draft(tx, project, &edit.document_id)? {
                return Err(DRAFT_PENDING.into());
            }
            let chapter = save::selected(&work, Some(&edit.chapter_id))?;
            reverse_text(chapter, old.edit, old.snapshot)?;
            let offset = item.snapshot.offset_bytes;
            checks.push(Confirmation {
                edit: edit.clone(),
                proof: item.snapshot.clone(),
                details: ConsentItem {
                    document: super::super::read_document(tx, project, &edit.document_id)?,
                    chapter_title: chapter.title.clone(),
                    difference: line_difference(&chapter.text, offset, edit),
                    line: line_number(&chapter.text, offset, true),
                },
            });
            Ok(())
        };
        verify().map_err(|code| Failure::at(index, edit, code))?;
    }
    Ok(checks)
}

pub(crate) struct Intent {
    purpose: Purpose,
    request: Request,
    actor: String,
    items: Option<Vec<Confirmation>>,
}
pub(crate) struct Approval {
    lease: String,
    intent: Intent,
}

pub(crate) fn intent(
    db: &Connection,
    project: &str,
    actor: &str,
    purpose: Purpose,
    request: Request,
) -> Result<Intent, Failure> {
    let source = prepare(project, actor, &request.selection)?;
    let inverse = Inverse::new(&source, &request, actor)?;
    let plan = inverse.prepare(project, actor)?;
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    sealed_group(&tx, project, &source.entries, &source.trace)?.ok_or(STALE)?;
    let known = sealed_group(&tx, project, &plan.entries, &plan.trace)?.is_some();
    let items = if known || purpose == Purpose::Recover {
        None
    } else {
        Some(inspect(&tx, project, &source, &plan)?)
    };
    tx.commit().map_err(save::sql_error)?;
    Ok(Intent {
        purpose,
        request,
        actor: actor.into(),
        items,
    })
}

// The receipt-only dialog cannot grant a write even if the database changes
// after consent. The request and its original selection stay inside the intent.
pub(crate) fn approve(
    intent: Intent,
    lease: &str,
    consent: impl FnOnce(&Request, Option<&[Confirmation]>) -> bool,
) -> Result<Approval, String> {
    if !ids::valid_id(lease)
        || !ids::valid_id(&intent.actor)
        || !consent(&intent.request, intent.items.as_deref())
    {
        return Err(DENIED.into());
    }
    Ok(Approval {
        lease: lease.into(),
        intent,
    })
}

pub(crate) fn operate(
    db: &mut Connection,
    project: &str,
    lease: &str,
    actor: &str,
    purpose: Purpose,
    approval: Approval,
) -> Result<Value, Failure> {
    let Intent {
        request,
        actor: approved,
        purpose: granted,
        items,
    } = approval.intent;
    if approval.lease != lease || approved != actor || granted != purpose {
        return Err(DENIED.into());
    }
    let source = prepare(project, actor, &request.selection)?;
    let inverse = Inverse::new(&source, &request, actor)?;
    let plan = inverse.prepare(project, actor)?;
    let writable = purpose == Purpose::Execute && items.is_some();
    let mode = if writable {
        TransactionBehavior::Immediate
    } else {
        TransactionBehavior::Deferred
    };
    let tx = db
        .transaction_with_behavior(mode)
        .map_err(save::sql_error)?;
    sealed_group(&tx, project, &source.entries, &source.trace)?.ok_or(STALE)?;
    let sealed = sealed_group(&tx, project, &plan.entries, &plan.trace)?;
    let (outcome, receipts) = match sealed {
        Some(receipts) => ("replayed", receipts),
        None if purpose == Purpose::Recover => ("notCommitted", vec![]),
        None if !writable => return Err(CONFLICT.into()),
        None => {
            // Bind even descriptive fields shown in consent, such as a work
            // title that could otherwise change without a new document head.
            if Some(inspect(&tx, project, &source, &plan)?) != items {
                return Err(CONFLICT.into());
            }
            let mut receipts = Vec::new();
            for (index, (entry, original)) in
                plan.entries.into_iter().zip(source.entries).enumerate()
            {
                let edit = entry.edit;
                let execute = || -> Result<String, String> {
                    let work = target_work(&tx, project, &edit.document_id)?;
                    if work.revision + 1 != entry.revision {
                        return Err(CONFLICT.into());
                    }
                    let chapter = save::selected(&work, Some(&edit.chapter_id))?;
                    let value = reverse_text(chapter, original.edit, original.snapshot)?;
                    // Exact byte splice, not another find-all pass. An empty or
                    // repeated replacement is legitimate in the original command.
                    let result = persist_change(
                        &tx,
                        project,
                        &work,
                        entry,
                        (&plan.trace, &plan.transaction),
                        &value,
                        None,
                    )?;
                    Ok(result.to_string())
                };
                receipts.push(execute().map_err(|code| Failure::at(index, edit, code))?);
            }
            ("committed", receipts)
        }
    };
    tx.commit().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
    Ok(
        json!({"batchId":request.batch_id,"previewFingerprint":request.review_fingerprint,
        "selectionFingerprint":plan.trace["selection_fingerprint"],"outcome":outcome,
        "receipts":receipts.into_iter().map(|result|json!({"resultSchemaVersion":1,"resultJson":result,
            "replayed":outcome=="replayed"})).collect::<Vec<_>>() }),
    )
}

#[cfg(test)]
#[path = "revert_audit.rs"]
mod audit;
