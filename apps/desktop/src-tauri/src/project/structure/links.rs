//! A reference chooses a real primary variant. The item ID is only a locator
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

pub(super) fn read(db: &Connection, project: &str, work: &Work) -> Result<Vec<Link>, String> {
    let chapters: HashMap<_, _> = work.chapters.iter().map(|c| (&c.id, c)).collect();
    // Start with every link, even a broken one. Never hide an invalid reference
    // via an inner join, or read it as permission to rewrite mixed content.
    let mut query = db
        .prepare(
            "SELECT l.id,l.node_id,l.content_variant_id,l.metadata_json,
           (l.include_node_title=0 AND l.inclusion_mode='reference' AND l.display_order>=0
            AND w.id=?2 AND w.project_id=?3 AND w.deleted_at IS NULL
            AND d.deleted_at IS NULL AND n.work_id=w.id AND n.template_id=w.structure_template_id
            AND v.node_id=n.id AND v.is_primary=1 AND v.deleted_at IS NULL
            AND v.variant_type='novel' AND v.editor_type='novel' AND v.status='draft'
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
    let mut rows = query
        .query(params![work.document_id, work.id, project])
        .map_err(sql)?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().map_err(sql)? {
        let raw: String = row.get(3).map_err(sql)?;
        if !row.get::<_, bool>(4).map_err(sql)? || !raw.trim_start().starts_with('{') {
            return Err(UNSUPPORTED.into());
        }
        let locator: Locator = serde_json::from_str(&raw).map_err(|_| UNSUPPORTED)?;
        if locator.schema != SCHEMA {
            return Err(UNSUPPORTED.into());
        }
        let chapter = chapters.get(&locator.item_id).ok_or(UNSUPPORTED)?;
        result.push(Link {
            id: row.get(0).map_err(sql)?,
            node_id: row.get(1).map_err(sql)?,
            variant_id: row.get(2).map_err(sql)?,
            document_id: work.document_id.clone(),
            chapter_id: chapter.id.clone(),
            chapter_title: chapter.title.clone(),
            chapter_archived: chapter.archived,
        });
    }
    Ok(result)
}

fn primary(
    tx: &Transaction<'_>,
    node: &Node,
    variant_id: &Option<String>,
    create: bool,
    now: i64,
) -> Result<String, String> {
    match (&node.primary_variant_id, variant_id, create) {
        (Some(current), Some(id), false) if current == id => Ok(id.clone()),
        (None, None, true) => {
            let id = ids::new_id()?;
            one(tx.execute(
                "INSERT INTO content_variants(id,node_id,name,variant_type,editor_type,status,
                    is_primary,settings_json,created_at,updated_at)
                 VALUES(?1,?2,'正文','novel','novel','draft',1,'{}',?3,?3)",
                params![id, node.id, now],
            ))?;
            Ok(id)
        }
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
            if view
                .links
                .iter()
                .any(|l| &l.node_id == node_id && &l.chapter_id == chapter_id)
            {
                return Err("该节点已经关联这个章节。".into());
            }
            let primary = primary(tx, node, variant_id, *create_variant, now)?;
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
                params![ids::new_id()?,document_id,node_id,primary,order,metadata,now],
            ))?;
            node_id.clone()
        }
        Action::Unlink { link_id } => {
            let link = view.links.iter().find(|l| &l.id == link_id).ok_or(TARGET)?;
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
