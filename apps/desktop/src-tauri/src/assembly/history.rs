//! D10 stores each arrangement independently from the live text. Each entry
//! serializes a link, its optional title item and its body item, in display
//! order. There is no duplicate text store and no second ordering table.
use super::*;
const HISTORY: &str = "HISTORY_INVALID";
const SCHEMA: &str = "vss.assembly_snapshot.v1";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Version {
    id: String,
    created_at: i64,
    layout: Layout,
}
pub(super) fn capture(
    tx: &Transaction<'_>,
    layout: &Layout,
    transaction: &str,
    now: i64,
) -> Result<(), String> {
    let previous:Option<(String,i64)>=tx.query_row(
        "SELECT id,revision_number FROM revisions WHERE subject_type='document' AND subject_id=?1
         ORDER BY revision_number DESC LIMIT 1",[&layout.document_id],|r|Ok((r.get(0)?,r.get(1)?)))
        .optional().map_err(sql_error)?;
    if previous.as_ref().map_or(0, |p| p.1) != layout.revision - 1 {
        return Err(HISTORY.into());
    }
    let raw =
        json!({"schema":SCHEMA,"document":layout,"sections":[],"standaloneItems":[]}).to_string();
    let kind = if layout.revision == 1 {
        "initial"
    } else {
        "manual"
    };
    require_one(tx.execute(
        "INSERT INTO revisions(id,environment_id,project_id,subject_type,subject_id,revision_number,
          parent_revision_id,transaction_id,revision_kind,operation_summary,snapshot_scope,snapshot_json,snapshot_hash,created_at)
         VALUES(?1,'development',?2,'document',?3,?4,?5,?6,?7,'文稿编排','aggregate',?8,?9,?10)",
        params![ids::new_id()?,layout.project_id,layout.document_id,layout.revision,previous.map(|p|p.0),
            transaction,kind,raw,format!("{:x}",Sha256::digest(raw.as_bytes())),now]))
}
fn versions(db: &Connection, doc: &Layout, head_only: bool) -> Result<Vec<Version>, String> {
    let mut q=db.prepare_cached(
        "SELECT id,revision_number,snapshot_json,snapshot_hash,transaction_id,created_at,parent_revision_id,revision_kind
         FROM revisions WHERE subject_type='document' AND environment_id='development' AND project_id=?1
           AND subject_id=?2 AND snapshot_scope='aggregate' ORDER BY revision_number DESC LIMIT ?3"
    ).map_err(sql_error)?;
    let mut rows = q
        .query(params![
            doc.project_id,
            doc.document_id,
            if head_only { 1 } else { -1 }
        ])
        .map_err(sql_error)?;
    let mut result = Vec::new();
    let mut expected = doc.revision;
    let mut parent = None;
    while let Some(r) = rows.next().map_err(sql_error)? {
        let id: String = r.get(0).map_err(sql_error)?;
        let number: i64 = r.get(1).map_err(sql_error)?;
        let raw: String = r.get(2).map_err(sql_error)?;
        let transaction: String = r.get(4).map_err(sql_error)?;
        let kind: String = r.get(7).map_err(sql_error)?;
        if !ids::valid_id(&id)
            || number != expected
            || parent.as_ref().is_some_and(|p| p != &id)
            || kind != if number == 1 { "initial" } else { "manual" }
            || r.get::<_, String>(3).map_err(sql_error)?
                != format!("{:x}", Sha256::digest(raw.as_bytes()))
            || !crate::save::linked_history_transaction(
                db,
                &doc.project_id,
                "document",
                &doc.document_id,
                &transaction,
            )?
        {
            return Err(HISTORY.into());
        }
        parent = r.get::<_, Option<String>>(6).map_err(sql_error)?;
        if (number == 1) != parent.is_none() {
            return Err(HISTORY.into());
        }
        let value: serde_json::Value = serde_json::from_str(&raw).map_err(|_| HISTORY)?;
        let layout: Layout =
            serde_json::from_value(value["document"].clone()).map_err(|_| HISTORY)?;
        if value["schema"] != SCHEMA
            || value["sections"] != json!([])
            || value["standaloneItems"] != json!([])
            || layout.revision != number
            || layout.document_id != doc.document_id
            || layout.project_id != doc.project_id
            || layout.work_id != doc.work_id
            || ids::title(&layout.title)? != layout.title
            || (result.is_empty() && layout != *doc)
        {
            return Err(HISTORY.into());
        }
        let mut used = HashSet::new();
        for p in &layout.placements {
            if [&p.node_id, &p.source_item_id, &p.variant_id]
                .iter()
                .any(|s| !ids::valid_id(s))
                || [&p.link_id, &p.body_item_id]
                    .into_iter()
                    .chain(p.title_item_id.iter())
                    .any(|id| !ids::valid_id(id) || !used.insert(id))
            {
                return Err(HISTORY.into());
            }
        }
        result.push(Version {
            id,
            layout,
            created_at: r.get(5).map_err(sql_error)?,
        });
        expected -= 1;
    }
    if result.is_empty() || (!head_only && expected != 0) {
        return Err(HISTORY.into());
    }
    Ok(result)
}
pub(super) fn verify_head(db: &Connection, doc: &Layout) -> Result<(), String> {
    versions(db, doc, true).map(drop)
}
pub(crate) fn list(
    db: &Connection,
    project: &str,
    work: &str,
    document: &str,
) -> Result<Vec<Version>, String> {
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let doc = store::read(&tx, project, work, document)?;
    let result = versions(&tx, &doc, false)?;
    tx.commit().map_err(sql_error)?;
    Ok(result)
}
pub(crate) fn before_rename(
    db: &Connection,
    project: &str,
    work: &str,
    document: &str,
) -> Result<Option<Layout>, String> {
    let assembled: bool = db
        .query_row(
            "SELECT editor_type='assembly' FROM documents WHERE id=?1",
            [document],
            |r| r.get(0),
        )
        .map_err(sql_error)?;
    if !assembled {
        return Ok(None);
    }
    let doc = store::read(db, project, work, document)?;
    verify_head(db, &doc)?;
    Ok(Some(doc))
}
pub(crate) fn rename(
    tx: &Transaction<'_>,
    mut before: Layout,
    title: &str,
    transaction: &str,
    now: i64,
) -> Result<(), String> {
    before.revision += 1;
    before.title = title.into();
    if before != store::read(tx, &before.project_id, &before.work_id, &before.document_id)? {
        return Err(HISTORY.into());
    }
    capture(tx, &before, transaction, now)
}

/// Archive only the arrangement. Historical source text was never captured.
pub(crate) fn archive_current(
    db: &Connection,
    project: &str,
    work: &str,
    document: &str,
) -> Result<Layout, String> {
    let doc = store::read(db, project, work, document)?;
    verify_head(db, &doc)?;
    Ok(doc)
}
pub(crate) fn archive_version(
    db: &Connection,
    project: &str,
    work: &str,
    document: &str,
    id: &str,
) -> Result<Layout, String> {
    let doc = store::read(db, project, work, document)?;
    versions(db, &doc, false)?
        .into_iter()
        .find(|v| v.id == id)
        .map(|v| v.layout)
        .ok_or_else(|| HISTORY.into())
}
pub(crate) fn validate_archive_layout(layout: &Layout) -> Result<(), String> {
    if ![&layout.project_id, &layout.work_id, &layout.document_id]
        .iter()
        .all(|id| ids::valid_id(id))
        || ids::title(&layout.title)? != layout.title
        || !(1..=MAX).contains(&layout.revision)
    {
        return Err(HISTORY.into());
    }
    let mut used = HashSet::new();
    for p in &layout.placements {
        if [&p.node_id, &p.source_item_id, &p.variant_id]
            .iter()
            .any(|id| !ids::valid_id(id))
            || [&p.link_id, &p.body_item_id]
                .into_iter()
                .chain(p.title_item_id.iter())
                .any(|id| !ids::valid_id(id) || !used.insert(id))
        {
            return Err(HISTORY.into());
        }
    }
    Ok(())
}
