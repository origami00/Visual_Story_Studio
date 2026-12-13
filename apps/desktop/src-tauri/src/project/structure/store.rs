use super::*;

const NODE_SCHEMA: &str = "vss.story_node.v1";

fn rank(value: usize) -> Result<i64, String> {
    i64::try_from(value)
        .ok()
        .filter(|n| *n <= MAX)
        .ok_or_else(|| INVALID.into())
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    schema: String,
    attributes: BTreeMap<String, String>,
    archive_root_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scene: Option<scenes::Details>,
    #[serde(flatten)]
    extensions: BTreeMap<String, Value>,
}

pub(super) fn metadata(node: &Node) -> Result<String, String> {
    serde_json::to_string(&Metadata {
        schema: NODE_SCHEMA.into(),
        attributes: node.data.attributes.clone(),
        archive_root_id: node.archive_root_id.clone(),
        scene: node.scene.clone(),
        extensions: node.metadata_extensions.clone(),
    })
    .map_err(|_| INVALID.into())
}

fn templates(db: &Connection, project: &str) -> Result<Vec<Template>, String> {
    let mut query = db
        .prepare(
            "SELECT t.id,t.name,coalesce(t.description,''),t.version,
                l.id,l.level_name,l.level_index,l.node_type,l.allow_children
         FROM structure_templates t LEFT JOIN structure_levels l ON l.template_id=t.id
         WHERE t.project_id=?1 AND t.deleted_at IS NULL AND t.status='active'
         ORDER BY t.name,t.version DESC,t.id,l.level_index",
        )
        .map_err(sql)?;
    let mut rows = query.query([project]).map_err(sql)?;
    let mut result: Vec<Template> = Vec::new();
    while let Some(row) = rows.next().map_err(sql)? {
        let id: String = row.get(0).map_err(sql)?;
        if result.last().is_none_or(|t| t.id != id) {
            result.push(Template {
                id,
                name: row.get(1).map_err(sql)?,
                description: row.get(2).map_err(sql)?,
                version: row.get(3).map_err(sql)?,
                levels: vec![],
            });
        }
        result.last_mut().ok_or(INVALID)?.levels.push(Level {
            id: row.get(4).map_err(|_| INVALID)?,
            name: row.get(5).map_err(sql)?,
            index: row.get(6).map_err(sql)?,
            kind: row.get(7).map_err(sql)?,
            allow_children: row.get(8).map_err(sql)?,
        });
    }
    for template in &result {
        tree::validate_template(template)?;
    }
    Ok(result)
}

fn nodes(db: &Connection, work_id: &str, template: &Option<String>) -> Result<Vec<Node>, String> {
    let mut query = db.prepare(
        "SELECT n.id,n.level_id,n.parent_id,n.title,coalesce(n.summary,''),coalesce(n.description,''),
                n.sort_order,n.deleted_at IS NOT NULL,n.revision,n.metadata_json,v.id,
                n.template_id IS ?2,n.status
         FROM story_nodes n LEFT JOIN content_variants v ON v.node_id=n.id
            AND v.is_primary=1 AND v.deleted_at IS NULL
         WHERE n.work_id=?1 ORDER BY n.parent_id,n.sort_order,n.id"
    ).map_err(sql)?;
    let mut rows = query.query(params![work_id, template]).map_err(sql)?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().map_err(sql)? {
        let raw: String = row.get(9).map_err(sql)?;
        if !raw.trim_start().starts_with('{') || !row.get::<_, bool>(11).map_err(sql)? {
            return Err(INVALID.into());
        }
        let meta: Metadata = if raw.trim() == "{}" {
            Metadata {
                schema: NODE_SCHEMA.into(),
                attributes: BTreeMap::new(),
                archive_root_id: None,
                scene: None,
                extensions: BTreeMap::new(),
            }
        } else {
            serde_json::from_str(&raw).map_err(|_| INVALID)?
        };
        if meta.schema != NODE_SCHEMA {
            return Err(INVALID.into());
        }
        result.push(Node {
            id: row.get(0).map_err(sql)?,
            level_id: row.get(1).map_err(sql)?,
            parent_id: row.get(2).map_err(sql)?,
            order: usize::try_from(row.get::<_, i64>(6).map_err(sql)?).map_err(|_| INVALID)?,
            archived: row.get(7).map_err(sql)?,
            revision: row.get(8).map_err(sql)?,
            archive_root_id: meta.archive_root_id,
            primary_variant_id: row.get(10).map_err(sql)?,
            status: row.get(12).map_err(sql)?,
            scene: meta.scene,
            metadata_extensions: meta.extensions,
            data: NodeData {
                title: row.get(3).map_err(sql)?,
                summary: row.get(4).map_err(sql)?,
                notes: row.get(5).map_err(sql)?,
                attributes: meta.attributes,
            },
        });
    }
    Ok(result)
}

fn scope(
    db: &Connection,
    project: &str,
    work_id: &str,
    document: &str,
    document_revision: i64,
) -> Result<(Option<String>, i64), String> {
    db.query_row(
        "SELECT w.structure_template_id,w.revision FROM works w
         JOIN projects p ON p.id=w.project_id AND p.deleted_at IS NULL
         JOIN documents d ON d.work_id=w.id AND d.deleted_at IS NULL
         JOIN revision_subjects s ON s.subject_type='work' AND s.subject_id=w.id
            AND s.project_id=p.id AND s.lifecycle_state=CASE WHEN w.archived_at IS NULL
                THEN 'active' ELSE 'archived' END
         WHERE p.id=?1 AND w.id=?2 AND w.deleted_at IS NULL AND d.id=?3 AND d.revision=?4",
        params![project, work_id, document, document_revision],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map_err(sql)?
    .ok_or(TARGET.into())
}

pub(super) fn view(
    db: &Connection,
    project: &str,
    work: &Work,
    aggregate: bool,
) -> Result<StructureView, String> {
    let (template_id, revision) = scope(db, project, &work.id, &work.document_id, work.revision)?;
    let scene_available = scenes::available(db)?;
    let view = StructureView {
        work_id: work.id.clone(),
        revision,
        document_id: work.document_id.clone(),
        document_revision: work.revision,
        nodes: nodes(db, &work.id, &template_id)?,
        template_id,
        templates: templates(db, project)?,
        links: if aggregate {
            links::aggregate(db, project, work)?
        } else {
            links::read(db, project, work)?
        },
        history: vec![],
        selected_id: None,
        link_variants: if aggregate {
            links::choices(db, &work.id)?
        } else {
            vec![]
        },
        scene_available,
        relations: if scene_available {
            scenes::relations(db, &work.id)?
        } else {
            vec![]
        },
    };
    tree::validate(&view)?;
    Ok(view)
}

fn create_template(
    tx: &Transaction<'_>,
    project: &str,
    name: &str,
    description: &str,
    levels: &[String],
    now: i64,
) -> Result<String, String> {
    let name = tree::name(name)?;
    let levels: Vec<_> = levels
        .iter()
        .map(|level| tree::name(level))
        .collect::<Result<_, _>>()?;
    if levels.is_empty() || levels.iter().collect::<HashSet<_>>().len() != levels.len() {
        return Err("请提供至少一个层级，层级名称不能重复。".into());
    }
    let version:i64 = tx.query_row(
        "SELECT coalesce(max(version),0)+1 FROM structure_templates WHERE project_id=?1 AND name=?2",
        params![project,name], |row|row.get(0),
    ).map_err(sql)?;
    let id = ids::new_id()?;
    one(tx.execute(
        "INSERT INTO structure_templates(id,project_id,name,description,version,created_at,updated_at)
         VALUES(?1,?2,?3,?4,?5,?6,?6)", params![id,project,name,description,version,now]
    ))?;
    for (i, level) in levels.iter().enumerate() {
        let last = i + 1 == levels.len();
        let kind = if last { "terminal" } else { "container" };
        one(tx.execute(
            "INSERT INTO structure_levels(id,template_id,level_index,level_name,node_type,
                allow_children,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?7)",
            params![ids::new_id()?, id, rank(i + 1)?, level, kind, !last, now],
        ))?;
    }
    Ok(id)
}

fn persist_nodes(
    tx: &Transaction<'_>,
    view: &StructureView,
    nodes: &[Node],
    now: i64,
) -> Result<(), String> {
    let template = view.template()?;
    let levels: HashMap<_, _> = template.levels.iter().map(|l| (&l.id, l.index)).collect();
    let mut changes = Vec::new();
    for (i, node) in nodes.iter().enumerate() {
        let old = view.nodes.get(i);
        if old == Some(node) {
            continue;
        }
        if node.archived && old.is_some_and(|n| !n.archived) {
            let dependency:Option<String>=tx.query_row(
                "SELECT d.editor_type FROM document_node_links l JOIN documents d ON d.id=l.document_id
                 WHERE l.node_id=?1 AND d.editor_type IN ('assembly','screenplay')
                   AND d.deleted_at IS NULL AND d.status<>'archived'
                 ORDER BY CASE d.editor_type WHEN 'screenplay' THEN 0 ELSE 1 END LIMIT 1",
                [&node.id],|r|r.get(0)).optional().map_err(sql)?;
            match dependency.as_deref() {
                Some("screenplay")=>return Err("此节点或子节点仍有活动节点剧本。请先在“文稿 → 正文变体 → 节点剧本管理”归档相关剧本，再归档节点。".into()),
                Some(_)=>return Err("此节点或子节点仍用于组稿，请先从相应的组稿文档移除引用。".into()),
                None=>{}
            }
        }
        let depth = *levels.get(&node.level_id).ok_or(INVALID)?;
        // Retire descendants before parents. Restore or insert parents first.
        changes.push((if node.archived { -depth } else { depth }, i));
        if let Some(previous) = old
            && !previous.archived
            && (previous.order != node.order || previous.parent_id != node.parent_id)
        {
            // A temporary range above every final live rank permits swaps
            // without disabling either of the partial unique indexes.
            one(tx.execute(
                "UPDATE story_nodes SET sort_order=?1 WHERE id=?2 AND work_id=?3
                 AND template_id=?4 AND revision=?5 AND deleted_at IS NULL AND sort_order=?6",
                params![
                    rank(nodes.len().checked_add(i).ok_or(INVALID)?)?,
                    node.id,
                    view.work_id,
                    template.id,
                    previous.revision,
                    rank(previous.order)?
                ],
            ))?;
        }
    }
    changes.sort_unstable();
    for (_, i) in changes {
        let node = &nodes[i];
        let metadata = metadata(node)?;
        if let Some(old) = view.nodes.get(i) {
            one(tx.execute(
                "UPDATE story_nodes SET title=?1,summary=?2,description=?3,sort_order=?4,
                    parent_id=?5,metadata_json=?6,updated_at=max(updated_at,?7),deleted_at=?8,
                    revision=revision+1,status=?15
                 WHERE id=?9 AND work_id=?10 AND template_id=?11 AND level_id=?12
                   AND revision=?13 AND (deleted_at IS NOT NULL)=?14",
                params![
                    node.data.title,
                    node.data.summary,
                    node.data.notes,
                    rank(node.order)?,
                    node.parent_id,
                    metadata,
                    now,
                    node.archived.then_some(now),
                    node.id,
                    view.work_id,
                    template.id,
                    node.level_id,
                    old.revision,
                    old.archived,
                    node.status
                ],
            ))?;
        } else {
            one(tx.execute(
                "INSERT INTO story_nodes(id,work_id,template_id,level_id,parent_id,title,summary,
                    description,sort_order,metadata_json,created_at,updated_at,status)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11,?12)",
                params![
                    node.id,
                    view.work_id,
                    template.id,
                    node.level_id,
                    node.parent_id,
                    node.data.title,
                    node.data.summary,
                    node.data.notes,
                    rank(node.order)?,
                    metadata,
                    now,
                    node.status
                ],
            ))?;
        }
    }
    Ok(())
}

pub(super) fn apply(
    tx: &Transaction<'_>,
    project: &str,
    work: &Work,
    view: &StructureView,
    action: &Action,
    now: i64,
) -> Result<StructureView, String> {
    let mut template = view.template_id.clone();
    let mut planned_nodes = None;
    let selected = match action {
        Action::Scene {
            scene_level_id,
            change,
        } => Some(scenes::apply(tx, work, view, scene_level_id, change, now)?),
        Action::CreateTemplate { .. } | Action::SelectTemplate { .. } if !view.nodes.is_empty() => {
            return Err("作品已有节点，不能直接改用其他层级模板。".into());
        }
        Action::CreateTemplate {
            name,
            description,
            levels,
        } => {
            template = Some(create_template(
                tx,
                project,
                name,
                description,
                levels,
                now,
            )?);
            None
        }
        Action::SelectTemplate { template_id } => {
            if template.as_ref() == Some(template_id)
                || !view.templates.iter().any(|t| &t.id == template_id)
            {
                return Err("请选择当前项目中其他可用的模板。".into());
            }
            template = Some(template_id.clone());
            None
        }
        Action::Link { .. } | Action::Unlink { .. } => {
            Some(links::edit(tx, work, view, action, now)?)
        }
        _ => {
            let (nodes, selected) = tree::edit(view, action)?;
            persist_nodes(tx, view, &nodes, now)?;
            planned_nodes = Some(nodes);
            Some(selected)
        }
    };
    one(tx.execute(
        "UPDATE works SET structure_template_id=?1,revision=revision+1,updated_at=max(updated_at,?2)
         WHERE project_id=?3 AND id=?4 AND revision=?5 AND archived_at IS NULL
           AND structure_template_id IS ?6 AND deleted_at IS NULL",
        params![template,now,project,work.id,view.revision,view.template_id],
    ))?;
    let mut result = self::view(tx, project, work, true)?;
    if result.revision != view.revision + 1 || result.template_id != template {
        return Err(CONFLICT.into());
    }
    if let Some(nodes) = planned_nodes {
        let expected: HashMap<_, _> = nodes.iter().map(|n| (&n.id, n)).collect();
        if result.links != view.links
            || result.templates != view.templates
            || expected.len() != result.nodes.len()
            || result.nodes.iter().any(|n| expected.get(&n.id) != Some(&n))
        {
            return Err(CONFLICT.into());
        }
    }
    match action {
        Action::Link {
            node_id,
            document_id,
            chapter_id,
            ..
        } => {
            let before: HashSet<_> = view.links.iter().map(|link| &link.id).collect();
            let mut inserted = result
                .links
                .iter()
                .filter(|link| !before.contains(&link.id));
            let new = inserted.next().ok_or(CONFLICT)?;
            if inserted.next().is_some()
                || result
                    .links
                    .iter()
                    .filter(|link| link.id != new.id)
                    .ne(view.links.iter())
                || &new.node_id != node_id
                || &new.document_id != document_id
                || &new.chapter_id != chapter_id
            {
                return Err(CONFLICT.into());
            }
        }
        Action::Unlink { link_id }
            if result
                .links
                .iter()
                .ne(view.links.iter().filter(|l| &l.id != link_id)) =>
        {
            return Err(CONFLICT.into());
        }
        _ => {}
    }
    result.selected_id = selected;
    Ok(result)
}

/// D02 facts do not need a unique prose document. Keep the existing node,
/// template, clue-edge and tree validators, without reading D03 placements.
pub(super) fn diagnostic_view(
    db: &Connection,
    project: &str,
    document: &str,
    work: &str,
) -> Result<Value, String> {
    let document_revision:i64=db.query_row("SELECT revision FROM documents WHERE id=?1 AND work_id=?2 AND deleted_at IS NULL AND status<>'archived'",params![document,work],|r|r.get(0)).map_err(sql)?;
    let (template_id, revision) = scope(db, project, work, document, document_revision)?;
    let scene_available = scenes::available(db)?;
    let view = StructureView {
        work_id: work.into(),
        revision,
        document_id: document.into(),
        document_revision,
        template_id: template_id.clone(),
        templates: templates(db, project)?,
        nodes: nodes(db, work, &template_id)?,
        links: vec![],
        link_variants: vec![],
        history: vec![],
        selected_id: None,
        scene_available,
        relations: if scene_available {
            scenes::relations(db, work)?
        } else {
            vec![]
        },
    };
    tree::validate(&view)?;
    Ok(
        json!({"revision":view.revision,"templateId":view.template_id,"templates":view.templates,"nodes":view.nodes,"sceneAvailable":view.scene_available,"relations":view.relations}),
    )
}
