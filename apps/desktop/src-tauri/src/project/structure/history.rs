//! Immutable D10 Work snapshots are separate from the document delta chain.
//! A historical view is read-only and carries no body text or edit authority.
use super::*;
use sha2::{Digest, Sha256};

const LEGACY: &str = "vss.structure_history.v1";
const SCHEMA: &str = "vss.structure_history.v2";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Summary {
    schema: String,
    project_id: String,
    work_id: String,
    document_id: String,
    transaction_id: String,
    number: i64,
    parent_id: Option<String>,
    entry: Entry,
    before: String,
    after: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous_v1_after: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    summary: Summary,
    initial: Option<StructureView>,
    view: StructureView,
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

// Chapter labels and their archive flags are live projections. Renaming,
// splitting, merging, moving or archiving text does not change a reference.
// Work metadata commands also advance works.revision independently.
fn legacy_seal(view: &StructureView) -> Result<String, String> {
    let template = view
        .template_id
        .as_ref()
        .map(|_| view.template())
        .transpose()?;
    let links: Vec<_> = view
        .links
        .iter()
        .map(|l| {
            (
                &l.id,
                &l.node_id,
                &l.document_id,
                &l.chapter_id,
                &l.variant_id,
            )
        })
        .collect();
    let base = (
        &view.work_id,
        &view.document_id,
        template,
        &view.nodes,
        links,
    );
    // Keep pre-scene snapshots verifiable. Relationships become part of the
    // aggregate seal as soon as this work has any relationship history.
    let raw = if view.relations.is_empty() {
        serde_jcs::to_vec(&base)
    } else {
        serde_jcs::to_vec(&(base, &view.relations))
    }
    .map_err(|_| HISTORY)?;
    Ok(digest(&raw))
}

// Structural state is owned by Work. The described document routes the
// session and individual links, while variant promotion and node revisions
// produced by the separate branch editor are live projections.
fn seal(view: &StructureView, legacy_document: Option<&str>) -> Result<String, String> {
    let template = view
        .template_id
        .as_ref()
        .map(|_| view.template())
        .transpose()?;
    let nodes = view
        .nodes
        .iter()
        .map(|node| {
            (
                &node.id,
                &node.parent_id,
                &node.level_id,
                node.order,
                node.archived,
                &node.archive_root_id,
                &node.status,
                &node.scene,
                &node.metadata_extensions,
                &node.data,
            )
        })
        .collect::<Vec<_>>();
    let links = view
        .links
        .iter()
        .filter(|link| legacy_document.is_none_or(|id| id == link.document_id))
        .map(|link| {
            (
                &link.id,
                &link.node_id,
                &link.document_id,
                &link.chapter_id,
                &link.variant_id,
            )
        })
        .collect::<Vec<_>>();
    let raw = serde_jcs::to_vec(&(
        SCHEMA,
        &view.work_id,
        template,
        nodes,
        links,
        &view.relations,
    ))
    .map_err(|_| HISTORY)?;
    Ok(digest(&raw))
}

impl Summary {
    fn payloads(&self, snapshot_hash: &str) -> (Value, Value, Value) {
        let result = json!({
            "work_id":self.work_id,"structure_revision":self.entry.revision,
            "snapshot_id":self.entry.id,"snapshot_sha256":snapshot_hash,
            "before":self.before,"after":self.after,
        });
        let forward = json!({"snapshot_id":self.entry.id,"sha256":self.after});
        let inverse = json!({"parent_id":self.parent_id,"sha256":self.before});
        (result, forward, inverse)
    }
}

fn scoped(view: &StructureView) -> StructureView {
    let mut snapshot = view.clone();
    snapshot.history.clear();
    snapshot.link_variants.clear();
    snapshot
        .templates
        .retain(|t| Some(&t.id) == view.template_id.as_ref());
    snapshot
}

pub(super) fn append(
    tx: &Transaction<'_>,
    project: &str,
    before: &StructureView,
    after: &StructureView,
    command: &Command<'_>,
    name: &str,
    now: i64,
) -> Result<Effect, String> {
    let previous: Option<(String, i64, String, String)> = tx
        .query_row(
            "SELECT id,revision_number,project_id,environment_id FROM revisions
         WHERE subject_type='work' AND subject_id=?1 ORDER BY revision_number DESC LIMIT 1",
            [&before.work_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(sql)?;
    let (number, parent_id) = match previous {
        Some((id, n, p, e)) if p == project && e == "development" && (1..MAX).contains(&n) => {
            (n + 1, Some(id))
        }
        Some(_) => return Err(HISTORY.into()),
        None => (1, None),
    };
    let entry = Entry {
        id: ids::new_id()?,
        revision: after.revision,
        name: name.to_owned(),
        node_id: after.selected_id.clone(),
        created_at: now,
    };
    let previous_v1_after = if let Some(prior) = before.history.first() {
        let raw: String = tx
            .query_row(
                "SELECT operation_summary FROM revisions WHERE id=?1",
                [&prior.id],
                |row| row.get(0),
            )
            .map_err(sql)?;
        let prior: Summary = serde_json::from_str(&raw).map_err(|_| HISTORY)?;
        (prior.schema == LEGACY).then_some(prior.after)
    } else {
        None
    };
    let snapshot = Snapshot {
        summary: Summary {
            schema: SCHEMA.into(),
            project_id: project.into(),
            work_id: after.work_id.clone(),
            document_id: after.document_id.clone(),
            transaction_id: command.transaction().into(),
            number,
            parent_id,
            entry,
            before: seal(before, None)?,
            after: seal(after, None)?,
            previous_v1_after,
        },
        initial: before.history.is_empty().then(|| scoped(before)),
        view: scoped(after),
    };
    persist(tx, &snapshot, 2)
}

fn persist(tx: &Transaction<'_>, snapshot: &Snapshot, version: i64) -> Result<Effect, String> {
    let s = &snapshot.summary;
    let summary = serde_json::to_string(s).map_err(|_| HISTORY)?;
    let raw = serde_json::to_string(snapshot).map_err(|_| HISTORY)?;
    let hash = digest(raw.as_bytes());
    one(tx.execute(
        "INSERT INTO revisions(id,environment_id,project_id,subject_type,subject_id,
            revision_number,parent_revision_id,transaction_id,revision_kind,operation_summary,
            snapshot_scope,snapshot_schema_version,snapshot_json,snapshot_hash,integrity_status,
            source,created_at)
         VALUES(?1,'development',?2,'work',?3,?4,?5,?6,'milestone',?7,'aggregate',?11,
                ?8,?9,'verified','user',?10)",
        params![
            s.entry.id,
            s.project_id,
            s.work_id,
            s.number,
            s.parent_id,
            s.transaction_id,
            summary,
            raw,
            hash,
            s.entry.created_at,
            version,
        ],
    ))?;
    let (result, forward, inverse) = s.payloads(&hash);
    Ok(Effect {
        group: ids::new_id()?,
        result,
        forward,
        inverse,
    })
}

#[cfg(test)]
pub(super) fn write_legacy_fixture(
    tx: &Transaction<'_>,
    project: &str,
    before: &StructureView,
    after: &StructureView,
    command: &Command<'_>,
    now: i64,
) -> Result<Effect, String> {
    assert!(before.history.is_empty());
    let snapshot = Snapshot {
        summary: Summary {
            schema: LEGACY.into(),
            project_id: project.into(),
            work_id: after.work_id.clone(),
            document_id: after.document_id.clone(),
            transaction_id: command.transaction().into(),
            number: 1,
            parent_id: None,
            previous_v1_after: None,
            entry: Entry {
                id: ids::new_id()?,
                revision: after.revision,
                name: "旧版骨架".into(),
                node_id: after.selected_id.clone(),
                created_at: now,
            },
            before: legacy_seal(before)?,
            after: legacy_seal(after)?,
        },
        initial: Some(scoped(before)),
        view: scoped(after),
    };
    persist(tx, &snapshot, 1)
}

// Query compact summary metadata. Do not deserialize the entire tree for
// every entry when opening the history list. The work may have other history.
const ENTRIES:&str = "
    SELECT v.operation_summary,v.id,v.revision_number,v.parent_revision_id,v.transaction_id,
           v.snapshot_hash,v.created_at,r.result_json,e.operation_data_json,e.inverse_data_json,
           (v.environment_id='development' AND v.project_id=?1 AND v.source='user'
            AND v.integrity_status='verified' AND v.revision_kind='milestone'
            AND v.snapshot_scope='aggregate' AND v.snapshot_schema_version IN (1,2)
            AND v.snapshot_ref IS NULL AND r.result_schema_version=1
            AND r.completed_at=v.created_at AND e.created_at=r.completed_at AND e.source='user'
            AND s.status='closed' AND s.document_id=d.id AND s.variant_id IS NULL AND s.editor_type='novel'
            AND e.target_type='work' AND e.target_id=?2 AND e.sequence_no=1
            AND e.command_id=r.command_id AND e.operation_type=r.command_type
            AND e.operation_group_id=r.operation_group_id AND e.session_id=s.id
            AND e.transaction_id=v.transaction_id
            AND ((v.revision_number=1 AND v.parent_revision_id IS NULL) OR EXISTS(
                SELECT 1 FROM revisions prev WHERE prev.id=v.parent_revision_id AND prev.project_id=?1
                  AND prev.environment_id=v.environment_id AND prev.subject_type='work'
                  AND prev.subject_id=?2 AND prev.revision_number=v.revision_number-1))) IS TRUE,
           s.document_id, v.snapshot_schema_version
    FROM revisions v
    LEFT JOIN command_receipts r ON r.project_id=?1 AND r.environment_id=v.environment_id
      AND r.transaction_id=v.transaction_id AND r.command_type='structure.edit'
    LEFT JOIN edit_operations e ON e.id=r.operation_id AND e.project_id=?1 AND e.environment_id=v.environment_id
    LEFT JOIN edit_sessions s ON s.id=r.session_id AND s.project_id=?1 AND s.environment_id=v.environment_id
    LEFT JOIN documents d ON d.id=s.document_id AND d.work_id=v.subject_id
    WHERE v.subject_type='work' AND v.subject_id=?2
      AND (r.command_id IS NOT NULL OR CASE WHEN json_valid(v.operation_summary)
          THEN json_extract(v.operation_summary,'$.schema') IN (?3,?4) END)
    ORDER BY v.revision_number DESC";

pub(super) fn populate(
    db: &Connection,
    project: &str,
    view: &mut StructureView,
) -> Result<(), String> {
    let mut statement = db.prepare_cached(ENTRIES).map_err(sql)?;
    let mut rows = statement
        .query(params![project, view.work_id, LEGACY, SCHEMA])
        .map_err(sql)?;
    let mut expected_revision = view.revision;
    let mut latest: Option<(String, &str)> = None;
    while let Some(row) = rows.next().map_err(sql)? {
        if !row.get::<_, bool>(10).map_err(sql)? {
            return Err(HISTORY.into());
        }
        let raw: String = row.get(0).map_err(sql)?;
        let summary: Summary = serde_json::from_str(&raw).map_err(|_| HISTORY)?;
        let hash: String = row.get(5).map_err(sql)?;
        let (result, forward, inverse) = summary.payloads(&hash);
        let version: i64 = row.get(12).map_err(sql)?;
        let schema = match (summary.schema.as_str(), version) {
            (LEGACY, 1) if summary.previous_v1_after.is_none() => LEGACY,
            (SCHEMA, 2) => SCHEMA,
            _ => return Err(HISTORY.into()),
        };
        if summary
            .previous_v1_after
            .as_ref()
            .is_some_and(|hash| hash.len() != 64)
            || summary.project_id != project
            || summary.work_id != view.work_id
            || summary.document_id != row.get::<_, String>(11).map_err(sql)?
            || !ids::valid_id(&summary.entry.id)
            || !ids::valid_id(&summary.transaction_id)
            || summary.entry.id != row.get::<_, String>(1).map_err(sql)?
            || summary.number != row.get::<_, i64>(2).map_err(sql)?
            || summary.parent_id != row.get::<_, Option<String>>(3).map_err(sql)?
            || summary.transaction_id != row.get::<_, String>(4).map_err(sql)?
            || summary.entry.created_at != row.get::<_, i64>(6).map_err(sql)?
            || serde_json::to_string(&result).map_err(|_| HISTORY)?
                != row.get::<_, String>(7).map_err(sql)?
            || serde_json::to_string(&forward).map_err(|_| HISTORY)?
                != row.get::<_, String>(8).map_err(sql)?
            || serde_json::to_string(&inverse).map_err(|_| HISTORY)?
                != row.get::<_, String>(9).map_err(sql)?
            || !(2..=expected_revision).contains(&summary.entry.revision)
        {
            return Err(HISTORY.into());
        }
        match latest.take() {
            Some((hash, expected_schema)) if hash == summary.after && expected_schema == schema => {
            }
            Some(_) => return Err(HISTORY.into()),
            None if schema == SCHEMA && seal(view, None)? == summary.after => (),
            None if schema == LEGACY => {
                let document = Some(summary.document_id.as_str());
                let old = preview(db, project, view, &summary.entry)?;
                if seal(&old, document)? != seal(view, document)? {
                    return Err(HISTORY.into());
                }
            }
            None => return Err(HISTORY.into()),
        }
        latest = Some(match summary.previous_v1_after {
            Some(anchor) => (anchor, LEGACY),
            None => (summary.before, schema),
        });
        expected_revision = summary.entry.revision - 1;
        view.history.push(summary.entry);
    }
    Ok(())
}

pub(super) fn preview(
    db: &Connection,
    project: &str,
    live: &StructureView,
    entry: &Entry,
) -> Result<StructureView, String> {
    let (raw, hash, summary, version): (String, String, String, i64) = db
        .query_row(
            "SELECT snapshot_json,snapshot_hash,operation_summary,snapshot_schema_version FROM revisions
         WHERE id=?1 AND subject_type='work' AND subject_id=?2 AND project_id=?3
           AND environment_id='development' AND integrity_status='verified'",
            params![entry.id, live.work_id, project],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(sql)?
        .ok_or(HISTORY)?;
    if hash != digest(raw.as_bytes()) || !raw.starts_with('{') {
        return Err(HISTORY.into());
    }
    let snapshot: Snapshot = serde_json::from_str(&raw).map_err(|_| HISTORY)?;
    let old = snapshot.view;
    tree::validate(&old)?;
    if serde_json::to_string(&snapshot.summary).map_err(|_| HISTORY)? != summary
        || &snapshot.summary.entry != entry
        || old.work_id != live.work_id
        || old.document_id != snapshot.summary.document_id
        || old.revision != entry.revision
        || old.selected_id != entry.node_id
        || !old.history.is_empty()
        || match (snapshot.summary.schema.as_str(), version) {
            (LEGACY, 1) => legacy_seal(&old)? != snapshot.summary.after,
            (SCHEMA, 2) => seal(&old, None)? != snapshot.summary.after,
            _ => true,
        }
    {
        return Err(HISTORY.into());
    }
    Ok(old)
}
