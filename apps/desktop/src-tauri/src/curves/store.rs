use super::*;

pub(super) fn context(
    db: &Connection,
    project: &str,
    document: &str,
    work: &str,
) -> Result<(i64, i64, String, Option<String>), String> {
    if ![project, document, work].iter().all(|id| ids::valid_id(id)) {
        return Err(INVALID.into());
    }
    let available:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('projects') WHERE name='curve_revision')",[],|r|r.get(0)).map_err(sql)?;
    if !available {
        return Err("此项目尚未启用故事曲线格式，请先通过项目升级流程完成升级。".into());
    }
    db.query_row(
        "SELECT p.curve_revision,w.revision,w.name,w.structure_template_id FROM projects p
        JOIN works w ON w.project_id=p.id JOIN documents d ON d.work_id=w.id
        WHERE p.id=?1 AND w.id=?2 AND d.id=?3 AND p.deleted_at IS NULL AND w.deleted_at IS NULL
          AND w.archived_at IS NULL AND d.deleted_at IS NULL AND d.status<>'archived'",
        params![project, work, document],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )
    .optional()
    .map_err(sql)?
    .ok_or(MISSING.into())
}
fn template(db: &Connection, project: &str, id: &Option<String>) -> Result<(), String> {
    let Some(id) = id else {
        return Ok(());
    };
    if !ids::valid_id(id) || !db.query_row(
        "SELECT EXISTS(SELECT 1 FROM structure_templates WHERE id=?1 AND project_id=?2 AND deleted_at IS NULL)",
        params![id,project],
        |r|r.get::<_,bool>(0),
    ).map_err(sql)? {
        return Err(MISSING.into());
    }
    Ok(())
}
pub(super) fn definition_valid(data: &DefinitionData) -> bool {
    label(&data.name, 120)
        && label(&data.metric_type, 64)
        && text(&data.description)
        && data.scale_min.is_finite()
        && data.scale_max.is_finite()
        && data.scale_min < data.scale_max
        && ["mean", "weighted_mean", "min", "max"].contains(&data.aggregation_method.as_str())
        && ["higher", "lower", "neutral"].contains(&data.direction.as_str())
        && !data.applicable_level_types.is_empty()
        && data.applicable_level_types.len() <= 2
        && data
            .applicable_level_types
            .iter()
            .collect::<HashSet<_>>()
            .len()
            == data.applicable_level_types.len()
        && data
            .applicable_level_types
            .iter()
            .all(|s| ["container", "terminal"].contains(&s.as_str()))
}
pub(super) fn load(
    db: &Connection,
    project: &str,
    document: &str,
    work: &str,
) -> Result<CurveView, String> {
    let (revision, structure_revision, work_title, template_id) =
        context(db, project, document, work)?;
    template(db, project, &template_id)?;
    let mut q=db.prepare("SELECT n.id,n.parent_id,n.template_id,n.level_id,l.level_name,l.level_index,l.node_type,l.allow_children,
        n.title,n.sort_order,n.deleted_at IS NOT NULL OR n.status='archived',n.revision FROM story_nodes n LEFT JOIN structure_levels l
        ON l.id=n.level_id AND l.template_id=n.template_id WHERE n.work_id=?1 ORDER BY n.parent_id,n.sort_order,n.id").map_err(sql)?;
    let nodes = q
        .query_map([work], |r| {
            Ok(Node {
                id: r.get(0)?,
                parent_id: r.get(1)?,
                template_id: r.get(2)?,
                level_id: r.get(3)?,
                level_name: r.get(4)?,
                level_index: r.get(5)?,
                node_type: r.get(6)?,
                allow_children: r.get(7)?,
                title: r.get(8)?,
                order: r.get(9)?,
                archived: r.get(10)?,
                revision: r.get(11)?,
            })
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| CORRUPT)?;
    let mut q=db.prepare("SELECT id,revision,is_system,template_id,name,metric_type,description,scale_min,scale_max,aggregation_method,direction,applicable_level_types_json
        FROM curve_definitions WHERE project_id=?1 AND deleted_at IS NULL ORDER BY name,id").map_err(sql)?;
    let definitions = q
        .query_map([project], |r| {
            let types: String = r.get(11)?;
            Ok(Definition {
                id: r.get(0)?,
                revision: r.get(1)?,
                is_system: r.get(2)?,
                data: DefinitionData {
                    template_id: r.get(3)?,
                    name: r.get(4)?,
                    metric_type: r.get(5)?,
                    description: r.get(6)?,
                    scale_min: r.get(7)?,
                    scale_max: r.get(8)?,
                    aggregation_method: r.get(9)?,
                    direction: r.get(10)?,
                    applicable_level_types: serde_json::from_str(&types)
                        .map_err(|_| rusqlite::Error::InvalidQuery)?,
                },
            })
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| CORRUPT)?;
    let mut q=db.prepare("SELECT id,parent_node_id,curve_definition_id,name,revision,project_id=?2 FROM curve_series WHERE work_id=?1 AND deleted_at IS NULL ORDER BY created_at,id").map_err(sql)?;
    let series = q
        .query_map(params![work, project], |r| {
            if !r.get::<_, bool>(5)? {
                return Err(rusqlite::Error::InvalidQuery);
            }
            Ok(Series {
                id: r.get(0)?,
                parent_node_id: r.get(1)?,
                definition_id: r.get(2)?,
                name: r.get(3)?,
                revision: r.get(4)?,
            })
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| CORRUPT)?;
    let mut q=db.prepare("SELECT id,series_id,node_id,value,weight,source_type,locked,annotation,is_turning_point,revision,derived_value,derivation_json,work_id=?1
        FROM curve_points WHERE work_id=?1 OR series_id IN(SELECT id FROM curve_series WHERE work_id=?1) ORDER BY series_id,node_id").map_err(sql)?;
    let points = q
        .query_map([work], |r| {
            if !r.get::<_, bool>(12)? {
                return Err(rusqlite::Error::InvalidQuery);
            }
            let raw: Option<String> = r.get(11)?;
            let provenance = raw
                .map(|raw| serde_json::from_str(&raw).map_err(|_| rusqlite::Error::InvalidQuery))
                .transpose()?;
            Ok(Point {
                id: r.get(0)?,
                series_id: r.get(1)?,
                node_id: r.get(2)?,
                value: r.get(3)?,
                weight: r.get(4)?,
                source_type: r.get(5)?,
                locked: r.get(6)?,
                annotation: r.get(7)?,
                is_turning_point: r.get(8)?,
                revision: r.get(9)?,
                derived_value: r.get(10)?,
                provenance,
            })
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| CORRUPT)?;
    let mut view = CurveView {
        project_id: project.into(),
        document_id: document.into(),
        work_id: work.into(),
        work_title,
        template_id,
        revision,
        structure_revision,
        nodes,
        definitions,
        series,
        points,
        analysis: vec![],
        history: vec![],
    };
    validate(&view)?;
    for d in &view.definitions {
        template(db, project, &d.data.template_id)?;
    }
    view.analysis = analysis::all(&view)?;
    view.history = history::list(db, project, work)?;
    Ok(view)
}

pub(super) fn validate(view: &CurveView) -> Result<(), String> {
    if ![&view.project_id, &view.document_id, &view.work_id]
        .iter()
        .all(|id| ids::valid_id(id))
        || !(0..=MAX).contains(&view.revision)
        || !revision(view.structure_revision)
    {
        return Err(CORRUPT.into());
    }
    let nodes: HashMap<_, _> = view.nodes.iter().map(|n| (&n.id, n)).collect();
    let definitions: HashMap<_, _> = view.definitions.iter().map(|d| (&d.id, d)).collect();
    let series: HashMap<_, _> = view.series.iter().map(|s| (&s.id, s)).collect();
    if nodes.len() != view.nodes.len()
        || definitions.len() != view.definitions.len()
        || series.len() != view.series.len()
    {
        return Err(CORRUPT.into());
    }
    let mut ranks: HashMap<_, Vec<i64>> = HashMap::new();
    for n in &view.nodes {
        if ![&n.id, &n.template_id, &n.level_id]
            .iter()
            .all(|id| ids::valid_id(id))
            || Some(&n.template_id) != view.template_id.as_ref()
            || !revision(n.revision)
            || n.level_index < 1
            || n.order < 0
            || !label(&n.title, 10000)
            || !["container", "terminal"].contains(&n.node_type.as_str())
            || (n.node_type == "terminal" && n.allow_children)
        {
            return Err(CORRUPT.into());
        }
        if let Some(parent) = &n.parent_id {
            let p = nodes.get(parent).ok_or(CORRUPT)?;
            if !p.allow_children
                || p.level_index + 1 != n.level_index
                || (p.archived && !n.archived)
            {
                return Err(CORRUPT.into());
            }
        } else if n.level_index != 1 {
            return Err(CORRUPT.into());
        }
        if !n.archived {
            ranks.entry(&n.parent_id).or_default().push(n.order);
        }
    }
    for values in ranks.values_mut() {
        values.sort_unstable();
        if values.iter().enumerate().any(|(i, n)| *n != i as i64) {
            return Err(CORRUPT.into());
        }
    }
    for d in &view.definitions {
        if !ids::valid_id(&d.id) || !revision(d.revision) || !definition_valid(&d.data) {
            return Err(CORRUPT.into());
        }
    }
    for s in &view.series {
        let parent = nodes.get(&s.parent_node_id).ok_or(CORRUPT)?;
        let d = definitions.get(&s.definition_id).ok_or(CORRUPT)?;
        if !ids::valid_id(&s.id)
            || !revision(s.revision)
            || !label(&s.name, 120)
            || !parent.allow_children
            || d.data
                .template_id
                .as_ref()
                .is_some_and(|id| id != &parent.template_id)
        {
            return Err(CORRUPT.into());
        }
    }
    let mut ids_seen = HashSet::new();
    let mut pairs = HashSet::new();
    for p in &view.points {
        let s = series.get(&p.series_id).ok_or(CORRUPT)?;
        let d = definitions.get(&s.definition_id).ok_or(CORRUPT)?;
        let n = nodes.get(&p.node_id).ok_or(CORRUPT)?;
        if !ids::valid_id(&p.id)
            || !ids_seen.insert(&p.id)
            || !pairs.insert((&p.series_id, &p.node_id))
            || !revision(p.revision)
            || n.parent_id.as_ref() != Some(&s.parent_node_id)
            || !d.data.applicable_level_types.contains(&n.node_type)
            || !p.value.is_finite()
            || p.value < d.data.scale_min
            || p.value > d.data.scale_max
            || !p.weight.is_finite()
            || p.weight <= 0.0
            || !text(&p.annotation)
            || !["manual", "derived", "imported"].contains(&p.source_type.as_str())
            || p.derived_value.is_some() != p.provenance.is_some()
            || p.provenance.as_ref().is_some_and(|p| !p.valid())
            || p.derived_value
                .is_some_and(|v| !v.is_finite() || v < d.data.scale_min || v > d.data.scale_max)
            || (p.source_type == "derived" && (p.locked || p.derived_value != Some(p.value)))
        {
            return Err(CORRUPT.into());
        }
    }
    Ok(())
}
fn series<'a>(view: &'a CurveView, id: &str) -> Result<&'a Series, String> {
    let s = view.series.iter().find(|s| s.id == id).ok_or(MISSING)?;
    if view
        .nodes
        .iter()
        .find(|n| n.id == s.parent_node_id)
        .is_none_or(|n| n.archived)
    {
        return Err(MISSING.into());
    }
    Ok(s)
}
fn touch_series(
    tx: &Transaction<'_>,
    view: &CurveView,
    s: &Series,
    now: i64,
) -> Result<(), String> {
    if s.revision >= MAX {
        return Err(CONFLICT.into());
    }
    one(tx.execute("UPDATE curve_series SET revision=revision+1,updated_at=max(updated_at,?1) WHERE id=?2 AND work_id=?3 AND project_id=?4 AND revision=?5 AND deleted_at IS NULL",
        params![now,s.id,view.work_id,view.project_id,s.revision]))
}
pub(super) fn apply(
    tx: &Transaction<'_>,
    view: &CurveView,
    action: &Action,
    now: i64,
) -> Result<(&'static str, String), String> {
    match action {
        Action::CreateDefinition { data } | Action::EditDefinition { data, .. } => {
            if !definition_valid(data) {
                return Err(INVALID.into());
            }
            template(tx, &view.project_id, &data.template_id)?;
            let id = if let Action::EditDefinition {
                id,
                expected_revision,
                ..
            } = action
            {
                let old = view
                    .definitions
                    .iter()
                    .find(|d| &d.id == id && !d.is_system)
                    .ok_or(MISSING)?;
                if old.revision != *expected_revision || old.revision >= MAX {
                    return Err(CONFLICT.into());
                }
                let used: bool = tx
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM curve_series WHERE curve_definition_id=?1)",
                        [id],
                        |r| r.get(0),
                    )
                    .map_err(sql)?;
                if used && old.data.metric_type != data.metric_type {
                    return Err("已有采样的指标不能改为另一种度量，请创建新指标。".into());
                }
                one(tx.execute("UPDATE curve_definitions SET template_id=?1,name=?2,metric_type=?3,description=?4,scale_min=?5,scale_max=?6,aggregation_method=?7,direction=?8,
                    applicable_level_types_json=?9,revision=revision+1,updated_at=max(updated_at,?10) WHERE id=?11 AND project_id=?12 AND revision=?13 AND deleted_at IS NULL",
                    params![data.template_id,data.name,data.metric_type,data.description,data.scale_min,data.scale_max,data.aggregation_method,data.direction,json!(data.applicable_level_types).to_string(),now,id,view.project_id,old.revision]))?;
                id.clone()
            } else {
                let id = ids::new_id()?;
                one(tx.execute("INSERT INTO curve_definitions(id,project_id,template_id,name,metric_type,description,scale_min,scale_max,aggregation_method,direction,applicable_level_types_json,created_at,updated_at)
                    VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?12)",params![id,view.project_id,data.template_id,data.name,data.metric_type,data.description,data.scale_min,data.scale_max,data.aggregation_method,data.direction,json!(data.applicable_level_types).to_string(),now]))?;
                id
            };
            Ok(("curve_definition", id))
        }
        Action::CreateSeries {
            parent_node_id,
            definition_id,
            name,
        } => {
            if !label(name, 120) {
                return Err(INVALID.into());
            }
            let parent = view
                .nodes
                .iter()
                .find(|n| &n.id == parent_node_id && !n.archived && n.allow_children)
                .ok_or(MISSING)?;
            let d = view
                .definitions
                .iter()
                .find(|d| &d.id == definition_id)
                .ok_or(MISSING)?;
            if d.data
                .template_id
                .as_ref()
                .is_some_and(|id| id != &parent.template_id)
                || view.nodes.iter().any(|n| {
                    n.parent_id.as_ref() == Some(parent_node_id)
                        && !d.data.applicable_level_types.contains(&n.node_type)
                })
            {
                return Err(INVALID.into());
            }
            let id = ids::new_id()?;
            one(tx.execute("INSERT INTO curve_series(id,project_id,work_id,parent_node_id,curve_definition_id,name,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?7)",params![id,view.project_id,view.work_id,parent_node_id,definition_id,name,now]))?;
            Ok(("curve_series", id))
        }
        Action::SetPoints { series_id, points } => {
            let s = series(view, series_id)?;
            let d = view
                .definitions
                .iter()
                .find(|d| d.id == s.definition_id)
                .ok_or(CORRUPT)?;
            let mut seen = HashSet::new();
            if points.is_empty() || points.len() > 10000 {
                return Err(INVALID.into());
            }
            for p in points {
                let node = view
                    .nodes
                    .iter()
                    .find(|n| {
                        n.id == p.node_id
                            && !n.archived
                            && n.parent_id.as_ref() == Some(&s.parent_node_id)
                    })
                    .ok_or(MISSING)?;
                if !seen.insert(&p.node_id)
                    || !p.value.is_finite()
                    || p.value < d.data.scale_min
                    || p.value > d.data.scale_max
                    || !p.weight.is_finite()
                    || p.weight <= 0.0
                    || !text(&p.annotation)
                    || !d.data.applicable_level_types.contains(&node.node_type)
                {
                    return Err(INVALID.into());
                }
                one(tx.execute("INSERT INTO curve_points(id,series_id,work_id,node_id,value,weight,source_type,locked,annotation,is_turning_point,created_at,updated_at)
                    VALUES(?1,?2,?3,?4,?5,?6,'manual',?7,?8,?9,?10,?10) ON CONFLICT(series_id,node_id) DO UPDATE SET
                    value=excluded.value,weight=excluded.weight,source_type='manual',locked=excluded.locked,annotation=excluded.annotation,is_turning_point=excluded.is_turning_point,revision=revision+1,updated_at=max(updated_at,excluded.updated_at)
                    WHERE work_id=excluded.work_id AND revision<9007199254740991",params![ids::new_id()?,s.id,view.work_id,p.node_id,p.value,p.weight,p.locked,p.annotation,p.is_turning_point,now]))?;
            }
            touch_series(tx, view, s, now)?;
            Ok(("curve_series", s.id.clone()))
        }
        Action::RemovePoint { series_id, node_id } => {
            let s = series(view, series_id)?;
            let p = view
                .points
                .iter()
                .find(|p| &p.series_id == series_id && &p.node_id == node_id)
                .ok_or(MISSING)?;
            one(tx.execute("DELETE FROM curve_points WHERE id=?1 AND series_id=?2 AND work_id=?3 AND revision=?4",params![p.id,s.id,view.work_id,p.revision]))?;
            touch_series(tx, view, s, now)?;
            Ok(("curve_series", s.id.clone()))
        }
        Action::Aggregate {
            series_id,
            source_series_ids,
        } => {
            let s = series(view, series_id)?;
            let plan = analysis::aggregate(view, s, source_series_ids)?;
            for (node_id, value, provenance) in plan {
                one(tx.execute("INSERT INTO curve_points(id,series_id,work_id,node_id,value,weight,source_type,locked,derived_value,derivation_json,created_at,updated_at)
                    VALUES(?1,?2,?3,?4,?5,1,'derived',0,?5,?6,?7,?7) ON CONFLICT(series_id,node_id) DO UPDATE SET
                    value=CASE WHEN curve_points.source_type='derived' AND curve_points.locked=0 THEN excluded.value ELSE curve_points.value END,
                    derived_value=excluded.derived_value,derivation_json=excluded.derivation_json,revision=revision+1,updated_at=max(updated_at,excluded.updated_at)
                    WHERE work_id=excluded.work_id AND revision<9007199254740991",params![ids::new_id()?,s.id,view.work_id,node_id,value,serde_json::to_string(&provenance).map_err(|_|INVALID)?,now]))?;
            }
            touch_series(tx, view, s, now)?;
            Ok(("curve_series", s.id.clone()))
        }
    }
}
