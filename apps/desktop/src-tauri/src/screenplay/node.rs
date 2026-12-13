//! One screenplay variant in a node, edited through one typed Document.
//! The variant owns each line. DocumentItem only presents a VariantItem.
use super::*;
mod history;
pub(crate) mod lifecycle;
mod service;
#[cfg(test)]
mod tests;
pub(super) use history::capture;
pub(crate) use history::record_change;
pub(crate) use history::verify_snapshot;
pub(crate) use service::{Create, create};
pub(super) use service::{insert, prepare, sources};
#[cfg(test)]
pub(crate) use tests::cli_fixture;

pub(crate) const SETTINGS: &str = r#"{"vss_node_screenplay":1}"#;
const LINKED: &str = "SCRIPT_LINK_INVALID";

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Link {
    pub link_id: String,
    pub document_id: String,
    pub node_id: String,
    pub variant_id: String,
    pub source_variant_id: String,
    pub source_block_id: String,
    pub source_revision: i64,
    pub source_block_revision: i64,
    pub relation_type: String,
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Origin {
    source_variant_id: String,
    source_block_id: String,
    source_revision: i64,
    source_block_revision: i64,
    relation_type: String,
}
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Choice {
    pub document_id: String,
    pub title: String,
    pub variant_id: String,
    pub source_variant_id: String,
    pub revision: i64,
}

// Start with the owning document. A dangling link or an unknown child is not
// equivalent to an empty screenplay and must not be rewritten as one.
fn link(db: &Connection, document: &str) -> Result<Link, String> {
    link_state(db, document, false)
}
// Retained records are visible only to lifecycle inspection. Normal editing
// still requires the original draft document, active node and current template.
fn link_state(db: &Connection, document: &str, retained: bool) -> Result<Link, String> {
    let mut q=db.prepare_cached(
        "SELECT l.id,l.node_id,l.content_variant_id,l.metadata_json,
          (l.inclusion_mode='reference' AND l.display_order=0 AND l.include_node_title=0
          AND d.settings_json=?2 AND d.document_type='screenplay' AND d.editor_type='screenplay'
          AND d.format='screenplay' AND d.assembly_mode='custom' AND d.deleted_at IS NULL
          AND (d.status='draft' OR (?4 AND d.status='archived'))
          AND n.work_id=d.work_id AND (n.deleted_at IS NULL OR (?4 AND d.status='archived'))
          AND (n.template_id=w.structure_template_id OR (?4 AND d.status='archived'))
          AND w.archived_at IS NULL AND w.deleted_at IS NULL AND p.deleted_at IS NULL
          AND lvl.allow_text=1 AND v.node_id=l.node_id AND v.variant_type='screenplay'
          AND v.editor_type='screenplay' AND v.deleted_at IS NULL AND v.status=d.status
          AND v.settings_json=?2 AND v.is_primary=0 AND v.revision BETWEEN 1 AND ?3
          AND NOT EXISTS(SELECT 1 FROM document_node_links other WHERE other.content_variant_id=v.id AND other.id<>l.id)
          AND NOT EXISTS(SELECT 1 FROM content_blocks b WHERE b.owner_document_id=d.id OR b.origin_document_id=d.id)
          AND NOT EXISTS(SELECT 1 FROM document_sections s WHERE s.document_id=d.id)) IS TRUE
         FROM document_node_links l
         LEFT JOIN documents d ON d.id=l.document_id
         LEFT JOIN works w ON w.id=d.work_id LEFT JOIN projects p ON p.id=w.project_id
         LEFT JOIN story_nodes n ON n.id=l.node_id
         LEFT JOIN structure_levels lvl ON lvl.id=n.level_id AND lvl.template_id=n.template_id
         LEFT JOIN content_variants v ON v.id=l.content_variant_id WHERE l.document_id=?1"
    ).map_err(sql_error)?;
    let mut rows = q
        .query(params![document, SETTINGS, MAX, retained])
        .map_err(sql_error)?;
    let row = rows.next().map_err(sql_error)?.ok_or(LINKED)?;
    if !row.get::<_, bool>(4).map_err(sql_error)? {
        return Err(LINKED.into());
    }
    let origin: Origin =
        serde_json::from_str(&row.get::<_, String>(3).map_err(sql_error)?).map_err(|_| LINKED)?;
    let result = Link {
        link_id: row.get(0).map_err(sql_error)?,
        document_id: document.into(),
        node_id: row.get(1).map_err(sql_error)?,
        variant_id: row.get(2).map_err(sql_error)?,
        source_variant_id: origin.source_variant_id,
        source_block_id: origin.source_block_id,
        source_revision: origin.source_revision,
        source_block_revision: origin.source_block_revision,
        relation_type: origin.relation_type,
    };
    if rows.next().map_err(sql_error)?.is_some()
        || ![
            &result.link_id,
            &result.document_id,
            &result.node_id,
            &result.variant_id,
            &result.source_variant_id,
            &result.source_block_id,
        ]
        .iter()
        .all(|id| ids::valid_id(id))
        || !(1..=MAX).contains(&result.source_revision)
        || !(1..=MAX).contains(&result.source_block_revision)
        || !matches!(
            result.relation_type.as_str(),
            "derived_from" | "alternative_to"
        )
    {
        return Err(LINKED.into());
    }
    let has_origin: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM variant_relations r
         JOIN content_variants v ON v.id=r.source_variant_id
         JOIN content_blocks b ON b.id=?6 JOIN content_variants o ON o.id=b.owner_variant_id
         JOIN story_nodes n ON n.id=o.node_id JOIN story_nodes source ON source.id=v.node_id
         WHERE v.id=?1 AND v.node_id=?2 AND v.variant_type='novel' AND v.editor_type='novel'
         AND r.target_variant_id=?3 AND r.relation_type=?4 AND v.revision>=?5 AND b.revision>=?7
         AND b.block_type='vss.plain_text.v1' AND n.work_id=source.work_id AND b.deleted_at IS NULL
         AND o.variant_type='novel' AND o.editor_type='novel'
         AND EXISTS(SELECT 1 FROM content_variant_items i
           WHERE i.variant_id=v.id AND (i.content_block_id=b.id OR
             (i.inclusion_mode='owned' AND EXISTS(
               SELECT 1 FROM content_block_relations c JOIN content_blocks fork ON fork.id=c.target_block_id
               WHERE c.relation_type='copy_on_write_from' AND c.source_block_id=b.id
                 AND c.target_block_id=i.content_block_id AND fork.owner_variant_id=v.id
                 AND fork.origin_variant_id=v.id AND fork.block_type='vss.plain_text.v1')))))",
            params![
                result.source_variant_id,
                result.node_id,
                result.variant_id,
                result.relation_type,
                result.source_revision,
                result.source_block_id,
                result.source_block_revision
            ],
            |r| r.get(0),
        )
        .map_err(sql_error)?;
    if !has_origin {
        return Err(LINKED.into());
    }
    Ok(result)
}
pub(crate) fn binding(db: &Connection, document: &str) -> Result<Option<Link>, String> {
    let linked: bool = db
        .query_row(
            "SELECT settings_json=?1 FROM documents WHERE id=?2",
            params![SETTINGS, document],
            |r| r.get(0),
        )
        .map_err(sql_error)?;
    if linked {
        link(db, document).map(Some)
    } else {
        Ok(None)
    }
}
pub(crate) fn choice(db: &Connection, variant: &str, node: &str) -> Result<Choice, String> {
    let (document_id,title,revision):(String,String,i64)=db.query_row(
        "SELECT d.id,d.title,d.revision FROM document_node_links l JOIN documents d ON d.id=l.document_id
          WHERE l.content_variant_id=?1 AND l.node_id=?2",params![variant,node],
        |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(sql_error)?.ok_or(LINKED)?;
    let owner = link(db, &document_id)?;
    if owner.node_id != node
        || owner.variant_id != variant
        || ids::title(&title).is_err()
        || !(1..=MAX).contains(&revision)
    {
        return Err(LINKED.into());
    }
    Ok(Choice {
        document_id,
        title,
        variant_id: variant.into(),
        source_variant_id: owner.source_variant_id,
        revision,
    })
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Item {
    document_item_id: String,
    variant_item_id: String,
    block_id: String,
    sort_order: i64,
}
fn placements(db: &Connection, owner: &Link) -> Result<(Vec<Line>, Vec<Item>), String> {
    let mut q=db.prepare_cached(
        "SELECT i.id,c.id,b.id,i.sort_order,b.content_json,
          (i.variant_id=?2 AND i.document_node_link_id=?3 AND i.item_type='variant_content'
           AND i.section_id IS NULL AND i.standalone_content_block_id IS NULL AND i.display_settings_json='{}'
           AND c.variant_id=?2 AND c.inclusion_mode='owned' AND c.parent_item_id IS NULL
           AND c.display_settings_json='{}' AND c.sort_order=i.sort_order AND c.revision=1
           AND b.owner_variant_id=?2 AND b.origin_variant_id=?2 AND b.deleted_at IS NULL
           AND b.revision=1 AND b.metadata_json=?4 AND t.category='text' AND t.schema_version=1
           AND t.is_container=0 AND t.schema_json IS NULL) IS TRUE,b.block_type
          FROM document_items i LEFT JOIN content_variant_items c ON c.id=i.content_variant_item_id
          LEFT JOIN content_blocks b ON b.id=c.content_block_id
          LEFT JOIN content_block_types t ON t.type_key=b.block_type
          WHERE i.document_id=?1 ORDER BY i.sort_order").map_err(sql_error)?;
    let mut rows = q
        .query(params![
            owner.document_id,
            owner.variant_id,
            owner.link_id,
            SETTINGS
        ])
        .map_err(sql_error)?;
    let mut items = Vec::new();
    let mut lines = Vec::new();
    while let Some(r) = rows.next().map_err(sql_error)? {
        if !r.get::<_, bool>(5).map_err(sql_error)?
            || r.get::<_, i64>(3).map_err(sql_error)? != items.len() as i64
        {
            return Err(LINKED.into());
        }
        let item = Item {
            document_item_id: r.get(0).map_err(sql_error)?,
            variant_item_id: r.get(1).map_err(sql_error)?,
            block_id: r.get(2).map_err(sql_error)?,
            sort_order: r.get(3).map_err(sql_error)?,
        };
        let raw: String = r.get(4).map_err(sql_error)?;
        let line: Line = serde_json::from_str(&raw).map_err(|_| LINKED)?;
        if ![
            &item.document_item_id,
            &item.variant_item_id,
            &item.block_id,
        ]
        .iter()
        .all(|s| ids::valid_id(s))
            || r.get::<_, String>(6).map_err(sql_error)? != block_type(&line.kind)
        {
            return Err(LINKED.into());
        }
        items.push(item);
        lines.push(line);
    }
    let count: i64 = db
        .query_row(
            "SELECT count(*) FROM content_variant_items WHERE variant_id=?1",
            [&owner.variant_id],
            |r| r.get(0),
        )
        .map_err(sql_error)?;
    if count != items.len() as i64 {
        return Err(LINKED.into());
    }
    validate(&lines)?;
    Ok((lines, items))
}
pub(super) fn read(
    db: &Connection,
    project: &str,
    entry: &documents::Entry,
    revision: i64,
) -> Result<Snapshot, String> {
    let owner = link(db, &entry.document_id)?;
    let (lines, _) = placements(db, &owner)?;
    validate_cast(db, project, &lines, &lines)?;
    Ok(Snapshot {
        kind: "screenplay".into(),
        project_id: project.into(),
        work_id: entry.work_id.clone(),
        document_id: entry.document_id.clone(),
        title: entry.title.clone(),
        revision,
        lines,
    })
}
