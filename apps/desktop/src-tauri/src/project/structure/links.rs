//! A reference pins an exact novel variant. The item ID is only a locator
//! for an existing standalone placement. No variant owns that placement.
use super::*;

const SCHEMA: &str = "vss.structure_reference.v1";
const UNSUPPORTED: &str = "正文关联已失效或包含无法识别的内容，已停止操作。";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Locator {
    schema: String,
    item_id: String,
}

struct Stored {
    id: String,
    node_id: String,
    variant_id: String,
    chapter_id: String,
}

impl Stored {
    fn link(self, document: &str, title: String, archived: bool) -> Link {
        Link {
            id: self.id,
            node_id: self.node_id,
            variant_id: self.variant_id,
            document_id: document.into(),
            chapter_id: self.chapter_id,
            chapter_title: title,
            chapter_archived: archived,
        }
    }
}

fn stored(
    db: &Connection,
    project: &str,
    work: &str,
    document: &str,
) -> Result<Vec<Stored>, String> {
    // Start with every link, even a broken one. Source ownership and a
    // document's soft deletion are independent of this pinned reference.
    let mut query = db
        .prepare(
            "SELECT l.id,l.node_id,l.content_variant_id,l.metadata_json,
           (l.include_node_title=0 AND l.inclusion_mode='reference' AND l.display_order>=0
            AND w.id=?2 AND w.project_id=?3 AND w.deleted_at IS NULL
            AND d.document_type IN ('notes','novel') AND d.editor_type='novel'
            AND d.format='prose' AND d.assembly_mode='custom'
            AND n.work_id=w.id AND n.template_id=w.structure_template_id
            AND v.node_id=n.id AND v.deleted_at IS NULL
            AND v.variant_type='novel' AND v.editor_type='novel' AND v.status IN ('draft','active')
            AND NOT EXISTS(SELECT 1 FROM document_items WHERE document_node_link_id=l.id)
           ) IS TRUE
         FROM document_node_links l
         LEFT JOIN documents d ON d.id=l.document_id
         LEFT JOIN works w ON w.id=d.work_id
         LEFT JOIN story_nodes n ON n.id=l.node_id
         LEFT JOIN content_variants v ON v.id=l.content_variant_id
         WHERE l.document_id=?1 ORDER BY l.display_order,l.id",
        )
        .map_err(sql)?;
    let mut rows = query.query(params![document, work, project]).map_err(sql)?;
    let mut links = Vec::new();
    while let Some(row) = rows.next().map_err(sql)? {
        let raw: String = row.get(3).map_err(sql)?;
        if !row.get::<_, bool>(4).map_err(sql)? || !raw.trim_start().starts_with('{') {
            return Err(UNSUPPORTED.into());
        }
        let locator: Locator = serde_json::from_str(&raw).map_err(|_| UNSUPPORTED)?;
        if locator.schema != SCHEMA || !ids::valid_id(&locator.item_id) {
            return Err(UNSUPPORTED.into());
        }
        links.push(Stored {
            id: row.get(0).map_err(sql)?,
            node_id: row.get(1).map_err(sql)?,
            variant_id: row.get(2).map_err(sql)?,
            chapter_id: locator.item_id,
        });
    }
    Ok(links)
}

pub(super) fn read(db: &Connection, project: &str, work: &Work) -> Result<Vec<Link>, String> {
    let chapters: HashMap<_, _> = work.chapters.iter().map(|c| (&c.id, c)).collect();
    stored(db, project, &work.id, &work.document_id)?
        .into_iter()
        .map(|reference| {
            let chapter = chapters.get(&reference.chapter_id).ok_or(UNSUPPORTED)?;
            Ok(reference.link(&work.document_id, chapter.title.clone(), chapter.archived))
        })
        .collect()
}

fn archived(
    db: &Connection,
    project: &str,
    work: &str,
    document: &str,
) -> Result<Vec<Link>, String> {
    let mut title = db
        .prepare_cached(
            "SELECT coalesce(s.title,'第一章') FROM document_items i
         JOIN content_blocks b ON b.id=i.standalone_content_block_id
         LEFT JOIN document_sections s ON s.id=i.section_id AND s.document_id=i.document_id
         WHERE i.id=?1 AND i.document_id=?2 AND i.item_type='standalone_content'
           AND b.origin_document_id=?2 AND b.owner_document_id=?2
           AND (i.section_id IS NULL OR s.id IS NOT NULL)",
        )
        .map_err(sql)?;
    stored(db, project, work, document)?
        .into_iter()
        .map(|reference| {
            let label = title
                .query_row(params![reference.chapter_id, document], |r| r.get(0))
                .optional()
                .map_err(sql)?
                .ok_or(UNSUPPORTED)?;
            Ok(reference.link(document, label, true))
        })
        .collect()
}

pub(super) fn aggregate(
    db: &Connection,
    project: &str,
    current: &Work,
) -> Result<Vec<Link>, String> {
    let mut query = db
        .prepare(
        "SELECT DISTINCT d.id,(d.deleted_at IS NOT NULL OR d.status='archived') FROM documents d
         JOIN document_node_links l ON l.document_id=d.id
         WHERE d.work_id=?1 AND d.editor_type='novel' ORDER BY d.id",
        )
        .map_err(sql)?;
    let mut result = Vec::new();
    let documents = query
        .query_map([&current.id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?))
        })
        .map_err(sql)?;
    for entry in documents {
        let (id, removed) = entry.map_err(sql)?;
        if id == current.document_id {
            result.extend(read(db, project, current)?);
        } else if removed {
            result.extend(archived(db, project, &current.id, &id)?);
        } else {
            let sibling = manuscripts::get(db, project, &id)?;
            if sibling.id != current.id {
                return Err(UNSUPPORTED.into());
            }
            result.extend(read(db, project, &sibling)?);
        }
    }
    Ok(result)
}

pub(super) fn choices(db: &Connection, work: &str) -> Result<Vec<LinkVariant>, String> {
    let mut query = db
        .prepare(
            "SELECT v.id,v.node_id,v.name,v.is_primary FROM content_variants v
         JOIN story_nodes n ON n.id=v.node_id WHERE n.work_id=?1 AND n.deleted_at IS NULL
           AND v.deleted_at IS NULL AND v.variant_type='novel' AND v.editor_type='novel'
           AND v.status IN ('draft','active') ORDER BY v.node_id,v.is_primary DESC,v.name,v.id",
        )
        .map_err(sql)?;
    query
        .query_map([work], |row| {
            Ok(LinkVariant {
                id: row.get(0)?,
                node_id: row.get(1)?,
                name: row.get(2)?,
                primary: row.get(3)?,
            })
        })
        .map_err(sql)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql)
}

fn variant(
    tx: &Transaction<'_>,
    node: &Node,
    variant_id: &Option<String>,
    create: bool,
    now: i64,
) -> Result<String, String> {
    match (&node.primary_variant_id, variant_id, create) {
        (_, Some(id), false) if ids::valid_id(id) => {
            let valid: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM content_variants WHERE id=?1 AND node_id=?2
                  AND deleted_at IS NULL AND variant_type='novel' AND editor_type='novel'
                  AND status IN ('draft','active'))",
                    params![id, node.id],
                    |row| row.get(0),
                )
                .map_err(sql)?;
            valid.then(|| id.clone()).ok_or_else(|| TARGET.into())
        }
        (None, None, true) => crate::variants::insert_linked_primary(tx, &node.id, now),
        (None, None, false) => Err("请先确认给这个节点新建主正文版本。".into()),
        _ => Err(CONFLICT.into()),
    }
}

pub(super) fn edit(
    tx: &Transaction<'_>,
    work: &Work,
    view: &StructureView,
    action: &Action,
    now: i64,
) -> Result<String, String> {
    let selected = match action {
        Action::Link {
            node_id,
            document_id,
            chapter_id,
            expected_document_revision,
            variant_id,
            create_variant,
        } => {
            if document_id != &work.document_id || *expected_document_revision != work.revision {
                return Err(CONFLICT.into());
            }
            let node = view
                .nodes
                .iter()
                .find(|n| &n.id == node_id && !n.archived)
                .ok_or(TARGET)?;
            if !work
                .chapters
                .iter()
                .any(|c| &c.id == chapter_id && !c.archived)
            {
                return Err("请选择本作品中未归档的章节。".into());
            }
            if view.links.iter().any(|l| {
                &l.node_id == node_id
                    && &l.chapter_id == chapter_id
                    && &l.document_id == document_id
            }) {
                return Err("该节点已经关联这个章节。".into());
            }
            let variant = variant(tx, node, variant_id, *create_variant, now)?;
            let metadata = serde_json::to_string(&Locator {
                schema: SCHEMA.into(),
                item_id: chapter_id.clone(),
            })
            .map_err(|_| INVALID)?;
            let order: i64 = tx.query_row(
                "SELECT coalesce(max(display_order),-1)+1 FROM document_node_links WHERE document_id=?1",
                [document_id], |r| r.get(0),
            ).map_err(sql)?;
            one(tx.execute(
                "INSERT INTO document_node_links(id,document_id,node_id,content_variant_id,
                    display_order,include_node_title,inclusion_mode,metadata_json,created_at,updated_at)
                 VALUES(?1,?2,?3,?4,?5,0,'reference',?6,?7,?7)",
                params![ids::new_id()?,document_id,node_id,variant,order,metadata,now],
            ))?;
            node_id.clone()
        }
        Action::Unlink { link_id } => {
            let link = view
                .links
                .iter()
                .find(|l| &l.id == link_id && l.document_id == work.document_id)
                .ok_or(TARGET)?;
            one(tx.execute(
                "DELETE FROM document_node_links WHERE id=?1 AND document_id=?2
                 AND node_id=?3 AND content_variant_id=?4
                 AND NOT EXISTS(SELECT 1 FROM document_items WHERE document_node_link_id=?1)",
                params![link_id, work.document_id, link.node_id, link.variant_id],
            ))?;
            link.node_id.clone()
        }
        _ => return Err(INVALID.into()),
    };
    let node = view.nodes.iter().find(|n| n.id == selected).ok_or(TARGET)?;
    one(tx.execute(
        "UPDATE story_nodes SET revision=revision+1,updated_at=max(updated_at,?1)
         WHERE id=?2 AND work_id=?3 AND template_id=?4 AND revision=?5 AND revision<?6",
        params![now, selected, work.id, view.template_id, node.revision, MAX],
    ))?;
    Ok(selected)
}
