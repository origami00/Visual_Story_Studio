use super::*;

pub(super) fn read(
    db: &Connection,
    project: &str,
    work: &str,
    doc: &str,
) -> Result<Layout, String> {
    let (title,revision,items):(String,i64,i64)=db.query_row(
        "SELECT d.title,d.revision,(SELECT count(*) FROM document_items WHERE document_id=d.id)
         FROM documents d JOIN works w ON w.id=d.work_id JOIN projects p ON p.id=w.project_id
         WHERE d.id=?1 AND w.id=?2 AND p.id=?3 AND d.deleted_at IS NULL AND w.deleted_at IS NULL
           AND p.deleted_at IS NULL AND w.archived_at IS NULL AND d.status='draft'
           AND d.document_type='novel' AND d.format='prose' AND d.editor_type='assembly'
           AND d.assembly_mode='custom' AND d.settings_json=?4
           AND NOT EXISTS (SELECT 1 FROM document_sections WHERE document_id=d.id)
           AND NOT EXISTS (SELECT 1 FROM content_blocks WHERE owner_document_id=d.id OR origin_document_id=d.id)",
           params![doc,work,project,SETTINGS],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))
        .optional().map_err(sql_error)?.ok_or(INVALID)?;
    if !ids::valid_id(doc) || ids::title(&title)? != title || !(1..=MAX).contains(&revision) {
        return Err(INVALID.into());
    }
    // Start at links, verify all items including possible orphans via count and
    // exact contiguous sort order. A bad sibling must not vanish behind a JOIN.
    let mut query=db.prepare_cached(
        "SELECT l.id,l.node_id,l.content_variant_id,l.display_order,l.include_node_title,
                b.id,b.content_variant_item_id,b.sort_order,h.id,h.sort_order,
                (l.inclusion_mode='reference' AND l.metadata_json='{}'
                 AND b.variant_id=l.content_variant_id AND b.document_id=l.document_id
                 AND b.display_settings_json='{}' AND b.section_id IS NULL
                 AND b.standalone_content_block_id IS NULL
                 AND (h.id IS NULL OR (h.variant_id=l.content_variant_id AND h.document_id=l.document_id
                      AND h.section_id IS NULL AND h.display_settings_json='{}'
                      AND h.content_variant_item_id IS NULL AND h.standalone_content_block_id IS NULL))
                 AND EXISTS(SELECT 1 FROM story_nodes n JOIN content_variants v ON v.node_id=n.id
                       JOIN content_variant_items i ON i.variant_id=v.id
                       WHERE n.work_id=?2 AND n.id=l.node_id AND v.id=l.content_variant_id
                       AND n.deleted_at IS NULL AND v.deleted_at IS NULL AND i.id=b.content_variant_item_id)) IS TRUE
         FROM document_node_links l
         LEFT JOIN document_items b ON b.document_node_link_id=l.id AND b.item_type='variant_content'
         LEFT JOIN document_items h ON h.document_node_link_id=l.id AND h.item_type='node_title'
         WHERE l.document_id=?1 ORDER BY l.display_order,l.id"
    ).map_err(sql_error)?;
    let mut rows = query.query(params![doc, work]).map_err(sql_error)?;
    let mut placements = Vec::new();
    let mut next = 0i64;
    while let Some(row) = rows.next().map_err(sql_error)? {
        if !row.get::<_, bool>(10).map_err(sql_error)?
            || row.get::<_, i64>(3).map_err(sql_error)? != placements.len() as i64
        {
            return Err(INVALID.into());
        }
        let p = Placement {
            link_id: row.get(0).map_err(sql_error)?,
            node_id: row.get(1).map_err(sql_error)?,
            variant_id: row.get(2).map_err(sql_error)?,
            body_item_id: row.get(5).map_err(sql_error)?,
            source_item_id: row.get(6).map_err(sql_error)?,
            title_item_id: row.get(8).map_err(sql_error)?,
        };
        if ![
            &p.link_id,
            &p.node_id,
            &p.variant_id,
            &p.body_item_id,
            &p.source_item_id,
        ]
        .iter()
        .all(|s| ids::valid_id(s))
            || p.title_item_id.is_some() != row.get::<_, bool>(4).map_err(sql_error)?
        {
            return Err(INVALID.into());
        }
        if let Some(id) = &p.title_item_id {
            if !ids::valid_id(id) || row.get::<_, i64>(9).map_err(sql_error)? != next {
                return Err(INVALID.into());
            }
            next += 1;
        }
        if row.get::<_, i64>(7).map_err(sql_error)? != next {
            return Err(INVALID.into());
        }
        next += 1;
        placements.push(p);
    }
    if next != items {
        return Err(INVALID.into());
    }
    Ok(Layout {
        project_id: project.into(),
        work_id: work.into(),
        document_id: doc.into(),
        title,
        revision,
        placements,
    })
}

pub(super) fn write(
    tx: &Transaction<'_>,
    old: Option<&Layout>,
    after: &Layout,
    now: i64,
) -> Result<(), String> {
    let doc = &after.document_id;
    let mut existing = HashMap::new();
    if let Some(before) = old {
        require_one(tx.execute(
            "UPDATE documents SET title=?1,revision=revision+1,updated_at=max(updated_at,?2)
             WHERE id=?3 AND work_id=?4 AND revision=?5 AND deleted_at IS NULL AND editor_type='assembly'",
             params![after.title,now,doc,after.work_id,before.revision]))?;
        existing.extend(before.placements.iter().map(|p| (p.link_id.as_str(), p)));
        // A disjoint temporary order allows arbitrary swaps with both unique
        // indexes active. All orders have been verified to start at zero.
        tx.execute(
            "UPDATE document_items SET sort_order=-1-sort_order WHERE document_id=?1",
            [doc],
        )
        .map_err(sql_error)?;
        tx.execute(
            "UPDATE document_node_links SET display_order=-1-display_order WHERE document_id=?1",
            [doc],
        )
        .map_err(sql_error)?;
    } else {
        require_one(tx.execute(
            "INSERT INTO documents(id,work_id,title,document_type,format,editor_type,assembly_mode,settings_json,created_at,updated_at)
             VALUES(?1,?2,?3,'novel','prose','assembly','custom',?4,?5,?5)",
             params![doc,after.work_id,after.title,SETTINGS,now]))?;
    }
    let mut next = 0i64;
    for (pos, p) in after.placements.iter().enumerate() {
        let previous = existing.remove(p.link_id.as_str());
        if let Some(prior) = previous {
            require_one(tx.execute(
                "UPDATE document_node_links SET display_order=?1,include_node_title=?2,updated_at=max(updated_at,?3)
                 WHERE id=?4 AND document_id=?5 AND node_id=?6 AND content_variant_id=?7",
                 params![pos as i64,p.title_item_id.is_some(),now,p.link_id,doc,p.node_id,p.variant_id]))?;
            if let Some(id) = &prior.title_item_id
                && p.title_item_id.is_none()
            {
                remove(tx, doc, id)?;
            }
        } else {
            require_one(tx.execute(
                "INSERT INTO document_node_links(id,document_id,node_id,content_variant_id,display_order,include_node_title,inclusion_mode,created_at,updated_at)
                 VALUES(?1,?2,?3,?4,?5,?6,'reference',?7,?7)",
                 params![p.link_id,doc,p.node_id,p.variant_id,pos as i64,p.title_item_id.is_some(),now]))?;
        }
        for (id, source, retained) in p
            .title_item_id
            .iter()
            .map(|id| {
                (
                    id,
                    None,
                    previous.is_some_and(|q| q.title_item_id.is_some()),
                )
            })
            .chain(std::iter::once((
                &p.body_item_id,
                Some(&p.source_item_id),
                previous.is_some(),
            )))
        {
            if retained {
                require_one(tx.execute(
                    "UPDATE document_items SET sort_order=?1,updated_at=max(updated_at,?2)
                  WHERE id=?3 AND document_id=?4 AND document_node_link_id=?5",
                    params![next, now, id, doc, p.link_id],
                ))?;
            } else {
                let kind = if source.is_some() {
                    "variant_content"
                } else {
                    "node_title"
                };
                require_one(tx.execute(
                    "INSERT INTO document_items(id,document_id,item_type,variant_id,content_variant_item_id,document_node_link_id,sort_order,created_at,updated_at)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?8)",
                     params![id,doc,kind,p.variant_id,source,p.link_id,next,now]))?;
            }
            next += 1;
        }
    }
    for p in existing.into_values() {
        remove(tx, doc, &p.body_item_id)?;
        if let Some(id) = &p.title_item_id {
            remove(tx, doc, id)?;
        }
        require_one(tx.execute(
            "DELETE FROM document_node_links WHERE id=?1 AND document_id=?2",
            params![p.link_id, doc],
        ))?;
    }
    Ok(())
}
fn remove(tx: &Transaction<'_>, doc: &str, id: &str) -> Result<(), String> {
    require_one(tx.execute("DELETE FROM document_items WHERE id=?1 AND document_id=?2 AND standalone_content_block_id IS NULL",params![id,doc]))
}
