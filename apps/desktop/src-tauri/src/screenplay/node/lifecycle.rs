//! Reversible visibility of one node-owned script. Blocks, placements, links,
//! provenance and the sealed body history never change during this operation.
use super::*;
#[cfg(test)]
mod tests;
const SCHEMA: &str = "vss.node_screenplay_lifecycle.v1";
const UNAVAILABLE: &str = "NODE_SCRIPT_CONTEXT_UNAVAILABLE";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Entry {
    pub document_id: String,
    pub variant_id: String,
    pub node_id: String,
    pub title: String,
    pub node_title: String,
    pub archived: bool,
    pub document_revision: i64,
    pub variant_revision: i64,
    pub node_revision: i64,
    pub node_archived: bool,
    pub current_template: bool,
    pub pending_draft: bool,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Catalog {
    pub project_id: String,
    pub work_id: String,
    pub entries: Vec<Entry>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Action {
    Archive,
    Restore,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub project_id: String,
    pub work_id: String,
    pub document_id: String,
    pub node_id: String,
    pub variant_id: String,
    pub expected_document_revision: i64,
    pub expected_variant_revision: i64,
    pub expected_node_revision: i64,
    pub action: Action,
    pub command_id: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Receipt {
    pub document_id: String,
    pub variant_id: String,
    pub node_id: String,
    pub archived: bool,
    pub revision: i64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Outcome {
    pub receipt: Receipt,
    pub replayed: bool,
    pub catalog: Catalog,
}

fn work(db: &Connection, project: &str, work: &str) -> Result<(), String> {
    if ![project, work].iter().all(|v| ids::valid_id(v)) {
        return Err(INVALID.into());
    }
    let valid:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM works w JOIN projects p ON p.id=w.project_id WHERE w.id=?1 AND p.id=?2 AND p.deleted_at IS NULL AND w.deleted_at IS NULL AND w.archived_at IS NULL)",params![work,project],|r|r.get(0)).map_err(sql_error)?;
    if !valid {
        return Err("TARGET_NOT_FOUND".into());
    }
    Ok(())
}
fn entry(db: &Connection, project: &str, work_id: &str, document: &str) -> Result<Entry, String> {
    let owner = link_state(db, document, true)?;
    let row=db.query_row("SELECT d.title,n.title,d.status='archived',d.revision,v.revision,n.revision,n.deleted_at IS NOT NULL,(n.template_id=w.structure_template_id) IS TRUE,
      EXISTS(SELECT 1 FROM save_checkpoints c WHERE c.project_id=?2 AND c.environment_id='development' AND c.status='available'
        AND ((c.entity_type='document' AND c.entity_id=d.id) OR(c.entity_type='content_variant' AND c.entity_id=v.id)))
      FROM documents d JOIN works w ON w.id=d.work_id JOIN story_nodes n ON n.id=?3 JOIN content_variants v ON v.id=?4
      WHERE d.id=?1 AND w.project_id=?2 AND w.id=?5 AND n.work_id=w.id",
      params![document,project,owner.node_id,owner.variant_id,work_id],|r|Ok(Entry{document_id:document.into(),variant_id:owner.variant_id.clone(),node_id:owner.node_id.clone(),title:r.get(0)?,node_title:r.get(1)?,archived:r.get(2)?,document_revision:r.get(3)?,variant_revision:r.get(4)?,node_revision:r.get(5)?,node_archived:r.get(6)?,current_template:r.get(7)?,pending_draft:r.get(8)?})).optional().map_err(sql_error)?.ok_or("COMMAND_PERMISSION_DENIED")?;
    if ids::title(&row.title).is_err()
        || row.node_title.trim().is_empty()
        || row.node_title.chars().any(char::is_control)
        || [
            row.document_revision,
            row.variant_revision,
            row.node_revision,
        ]
        .iter()
        .any(|n| !(1..=MAX).contains(n))
    {
        return Err(LINKED.into());
    }
    Ok(row)
}
fn catalog(db: &Connection, project: &str, work_id: &str) -> Result<Catalog, String> {
    work(db, project, work_id)?;
    let mut q=db.prepare("SELECT id FROM documents WHERE work_id=?1 AND settings_json=?2 AND deleted_at IS NULL ORDER BY created_at,id").map_err(sql_error)?;
    let ids = q
        .query_map(params![work_id, SETTINGS], |r| r.get::<_, String>(0))
        .map_err(sql_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_error)?;
    let entries = ids
        .iter()
        .map(|id| entry(db, project, work_id, id))
        .collect::<Result<Vec<_>, _>>()?;
    let variants:i64=db.query_row("SELECT count(*) FROM content_variants v JOIN story_nodes n ON n.id=v.node_id WHERE n.work_id=?1 AND v.settings_json=?2 AND v.deleted_at IS NULL",params![work_id,SETTINGS],|r|r.get(0)).map_err(sql_error)?;
    if variants != entries.len() as i64 {
        return Err(LINKED.into());
    }
    Ok(Catalog {
        project_id: project.into(),
        work_id: work_id.into(),
        entries,
    })
}
pub(crate) fn list(db: &Connection, project: &str, work_id: &str) -> Result<Catalog, String> {
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let result = catalog(&tx, project, work_id)?;
    tx.commit().map_err(sql_error)?;
    Ok(result)
}
pub(crate) fn mutate(
    db: &mut Connection,
    project: &str,
    actor: &str,
    r: &Request,
) -> Result<Outcome, String> {
    if project != r.project_id
        || ![&r.work_id, &r.document_id, &r.node_id, &r.variant_id]
            .iter()
            .all(|id| ids::valid_id(id))
    {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    if [
        r.expected_document_revision,
        r.expected_variant_revision,
        r.expected_node_revision,
    ]
    .iter()
    .any(|n| !(1..MAX).contains(n))
    {
        return Err("COMMAND_INVALID".into());
    }
    let kind = match r.action {
        Action::Archive => "screenplay.node_archive",
        Action::Restore => "screenplay.node_restore",
    };
    let command = Command::new(project, actor, &r.command_id, kind, json!(r))?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    work(&tx, project, &r.work_id)?;
    if let Some(value) =
        command.replay_scoped(&tx, &r.document_id, "document", Some(&r.document_id))?
    {
        let receipt: Receipt = serde_json::from_value(value).map_err(|_| "HISTORY_INVALID")?;
        let current = entry(&tx, project, &r.work_id, &r.document_id)?;
        if receipt.document_id != r.document_id
            || receipt.variant_id != r.variant_id
            || receipt.node_id != r.node_id
            || receipt.archived != (r.action == Action::Archive)
            || receipt.revision != r.expected_document_revision + 1
            || current.variant_id != r.variant_id
            || current.node_id != r.node_id
            || current.document_revision < receipt.revision
            || current.variant_revision < r.expected_variant_revision + 1
            || current.node_revision < r.expected_node_revision + 1
        {
            return Err("HISTORY_INVALID".into());
        }
        let data = catalog(&tx, project, &r.work_id)?;
        tx.commit().map_err(sql_error)?;
        return Ok(Outcome {
            receipt,
            replayed: true,
            catalog: data,
        });
    }
    let before = entry(&tx, project, &r.work_id, &r.document_id)?;
    if before.variant_id != r.variant_id || before.node_id != r.node_id {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    if before.document_revision != r.expected_document_revision
        || before.variant_revision != r.expected_variant_revision
        || before.node_revision != r.expected_node_revision
        || [
            before.document_revision,
            before.variant_revision,
            before.node_revision,
        ]
        .iter()
        .any(|n| *n >= MAX)
        || before.archived != (r.action == Action::Restore)
    {
        return Err("REVISION_CONFLICT".into());
    }
    if before.pending_draft {
        return Err("RECOVERY_PENDING".into());
    }
    if before.node_archived || !before.current_template {
        return Err(UNAVAILABLE.into());
    }
    let now = ids::now_ms();
    let archived = r.action == Action::Archive;
    let status = if archived { "archived" } else { "draft" };
    let old = if archived {
        Some(get(&tx, project, &r.document_id)?)
    } else {
        None
    };
    if let Some(snapshot) = &old {
        crate::screenplay_history::list(&tx, project, &r.work_id, &r.document_id)?;
        command.start(&tx, &snapshot.work(), now)?;
    }
    require_one(tx.execute("UPDATE documents SET status=?1,revision=revision+1,updated_at=max(updated_at,?2) WHERE id=?3 AND work_id=?4 AND revision=?5 AND deleted_at IS NULL",params![status,now,r.document_id,r.work_id,before.document_revision]))?;
    require_one(tx.execute("UPDATE content_variants SET status=?1,revision=revision+1,updated_at=max(updated_at,?2) WHERE id=?3 AND node_id=?4 AND revision=?5 AND deleted_at IS NULL",params![status,now,r.variant_id,r.node_id,before.variant_revision]))?;
    require_one(tx.execute("UPDATE story_nodes SET revision=revision+1,updated_at=max(updated_at,?1) WHERE id=?2 AND work_id=?3 AND revision=?4 AND deleted_at IS NULL",params![now,r.node_id,r.work_id,before.node_revision]))?;
    let document_work = if let Some(snapshot) = old {
        snapshot.work()
    } else {
        let restored = get(&tx, project, &r.document_id)?;
        crate::screenplay_history::list(&tx, project, &r.work_id, &r.document_id)?;
        command.start(&tx, &restored.work(), now)?;
        restored.work()
    };
    let after = entry(&tx, project, &r.work_id, &r.document_id)?;
    let receipt = Receipt {
        document_id: r.document_id.clone(),
        variant_id: r.variant_id.clone(),
        node_id: r.node_id.clone(),
        archived,
        revision: after.document_revision,
    };
    let group = ids::new_id()?;
    command.record(
        &tx,
        &document_work,
        now,
        Effect {
            result: json!(receipt),
            group,
            forward: json!({"schema":SCHEMA,"state":after}),
            inverse: json!({"schema":SCHEMA,"state":before}),
        },
    )?;
    let data = catalog(&tx, project, &r.work_id)?;
    if data.entries.iter().find(|e| e.document_id == r.document_id) != Some(&after) {
        return Err("REVISION_CONFLICT".into());
    }
    tx.commit().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
    Ok(Outcome {
        receipt,
        replayed: false,
        catalog: data,
    })
}
// Called while the primary document session remains open. There is one receipt;
// the secondary variant operation records only its visibility/counter change.
pub(crate) fn record(
    tx: &Transaction<'_>,
    document: &str,
    transaction: &str,
) -> Result<(), String> {
    let (forward,inverse):(String,String)=tx.query_row("SELECT operation_data_json,inverse_data_json FROM edit_operations WHERE transaction_id=?1 AND target_type='document' AND target_id=?2 AND sequence_no=1 AND operation_type IN ('screenplay.node_archive','screenplay.node_restore')",params![transaction,document],|r|Ok((r.get(0)?,r.get(1)?))).map_err(sql_error)?;
    let f: Value = serde_json::from_str(&forward).map_err(|_| LINKED)?;
    let i: Value = serde_json::from_str(&inverse).map_err(|_| LINKED)?;
    if f["schema"] != SCHEMA || i["schema"] != SCHEMA {
        return Err(LINKED.into());
    }
    let after: Entry = serde_json::from_value(f["state"].clone()).map_err(|_| LINKED)?;
    let before: Entry = serde_json::from_value(i["state"].clone()).map_err(|_| LINKED)?;
    if after.document_id != document
        || before.document_id != document
        || after.variant_id != before.variant_id
        || after.node_id != before.node_id
        || after.archived == before.archived
        || after.document_revision != before.document_revision + 1
        || after.variant_revision != before.variant_revision + 1
        || after.node_revision != before.node_revision + 1
    {
        return Err(LINKED.into());
    }
    require_one(tx.execute("INSERT INTO edit_operations(id,environment_id,project_id,session_id,transaction_id,operation_group_id,sequence_no,target_type,target_id,operation_type,operation_data_json,inverse_data_json,source,created_at)
      SELECT ?1,o.environment_id,o.project_id,o.session_id,o.transaction_id,o.operation_group_id,(SELECT max(sequence_no)+1 FROM edit_operations WHERE session_id=o.session_id),'content_variant',?2,'screenplay.variant_lifecycle',?3,?4,o.source,o.created_at
      FROM edit_operations o JOIN documents d ON d.id=o.target_id JOIN content_variants v ON v.id=?2 JOIN document_node_links l ON l.document_id=d.id AND l.content_variant_id=v.id JOIN story_nodes n ON n.id=l.node_id
      WHERE o.transaction_id=?5 AND o.sequence_no=1 AND o.target_type='document' AND o.target_id=?6 AND d.revision=?7 AND v.revision=?8 AND (d.status='archived')=?9 AND d.status=v.status AND n.id=?10 AND n.revision=?11",
      params![ids::new_id()?,after.variant_id,json!({"schema":SCHEMA,"documentId":document,"variantId":after.variant_id,"archived":after.archived,"revision":after.variant_revision}).to_string(),json!({"schema":SCHEMA,"documentId":document,"variantId":before.variant_id,"archived":before.archived,"revision":before.variant_revision}).to_string(),transaction,document,after.document_revision,after.variant_revision,after.archived,after.node_id,after.node_revision]))
}
