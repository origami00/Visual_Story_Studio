use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Provenance {
    schema: String,
    source_series_id: String,
    source_revision: i64,
    definition_revision: i64,
    structure_revision: i64,
    method: String,
    input_hash: String,
}
impl Provenance {
    pub(super) fn valid(&self) -> bool {
        self.schema == "vss.curve_derivation.v1"
            && ids::valid_id(&self.source_series_id)
            && revision(self.source_revision)
            && revision(self.definition_revision)
            && revision(self.structure_revision)
            && ["mean", "weighted_mean", "min", "max"].contains(&self.method.as_str())
            && self.input_hash.len() == 64
            && self
                .input_hash
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    }
}
struct Index<'a> {
    nodes: HashMap<&'a str, &'a Node>,
    series: HashMap<&'a str, &'a Series>,
    definitions: HashMap<&'a str, &'a Definition>,
    children: HashMap<&'a str, Vec<&'a Node>>,
    points: HashMap<&'a str, HashMap<&'a str, &'a Point>>,
}
impl<'a> Index<'a> {
    fn new(view: &'a CurveView) -> Self {
        let mut result = Self {
            nodes: view.nodes.iter().map(|n| (n.id.as_str(), n)).collect(),
            series: view.series.iter().map(|s| (s.id.as_str(), s)).collect(),
            definitions: view
                .definitions
                .iter()
                .map(|d| (d.id.as_str(), d))
                .collect(),
            children: HashMap::new(),
            points: HashMap::new(),
        };
        for n in &view.nodes {
            if !n.archived {
                if let Some(parent) = &n.parent_id {
                    result.children.entry(parent).or_default().push(n)
                }
            }
        }
        for nodes in result.children.values_mut() {
            nodes.sort_by_key(|n| n.order)
        }
        for p in &view.points {
            result
                .points
                .entry(&p.series_id)
                .or_default()
                .insert(&p.node_id, p);
        }
        result
    }
    fn inputs(&self, series: &Series) -> Option<Vec<(&Node, &Point)>> {
        if self.nodes.get(series.parent_node_id.as_str())?.archived {
            return None;
        }
        let nodes = self.children.get(series.parent_node_id.as_str())?;
        if nodes.is_empty() {
            return None;
        }
        let points = self.points.get(series.id.as_str())?;
        nodes
            .iter()
            .map(|n| Some((*n, *points.get(n.id.as_str())?)))
            .collect()
    }
    fn fingerprint(&self, series: &Series) -> Result<Option<String>, String> {
        let Some(inputs) = self.inputs(series) else {
            return Ok(None);
        };
        let payload: Vec<_> = inputs
            .iter()
            .map(|(n, p)| {
                (
                    &n.id,
                    n.order,
                    n.revision,
                    &p.id,
                    p.revision,
                    p.value,
                    p.weight,
                    &p.source_type,
                    p.locked,
                    &p.annotation,
                    p.is_turning_point,
                )
            })
            .collect();
        let bytes =
            serde_jcs::to_vec(&(&series.id, series.revision, payload)).map_err(|_| CORRUPT)?;
        Ok(Some(digest(&bytes)))
    }
}

fn calculate(points: &[&Point], method: &str) -> Result<f64, String> {
    if points.is_empty() {
        return Err("下级曲线没有完整采样，未计算自动值。".into());
    }
    let low = points.iter().map(|p| p.value).fold(f64::INFINITY, f64::min);
    let high = points
        .iter()
        .map(|p| p.value)
        .fold(f64::NEG_INFINITY, f64::max);
    if method == "min" {
        return Ok(low);
    }
    if method == "max" {
        return Ok(high);
    }
    let magnitude = points.iter().map(|p| p.value.abs()).fold(0.0, f64::max);
    if magnitude == 0.0 {
        return Ok(0.0);
    }
    let max_weight = if method == "weighted_mean" {
        points.iter().map(|p| p.weight).fold(0.0, f64::max)
    } else {
        1.0
    };
    let mut weight = 0.0;
    let mut sum = 0.0;
    for p in points {
        let w = if method == "weighted_mean" {
            p.weight / max_weight
        } else {
            1.0
        };
        sum += (p.value / magnitude) * w;
        weight += w;
    }
    let value = (sum / weight) * magnitude;
    if !value.is_finite() {
        return Err("曲线计算超过有限数值范围，未写入结果。".into());
    }
    // A positive-weight average is mathematically inside these bounds. Clamp
    // only floating-point rounding at that proven boundary, never missing data.
    Ok(value.clamp(low, high))
}

// Deeper direct-child samples are evaluated first, so provenance validation is
// iterative even for a template with thousands of levels.
fn trust(view: &CurveView, index: &Index<'_>) -> Result<HashMap<String, (bool, bool)>, String> {
    let mut sorted: Vec<_> = view.points.iter().collect();
    sorted.sort_by_key(|p| {
        std::cmp::Reverse(
            index
                .nodes
                .get(p.node_id.as_str())
                .map_or(0, |n| n.level_index),
        )
    });
    let mut result: HashMap<String, (bool, bool)> = HashMap::new();
    for p in sorted {
        let mut candidate = false;
        if let (Some(provenance), Some(candidate_value)) = (&p.provenance, p.derived_value) {
            if let (Some(source), Some(target)) = (
                index.series.get(provenance.source_series_id.as_str()),
                index.series.get(p.series_id.as_str()),
            ) {
                if let Some(definition) = index.definitions.get(target.definition_id.as_str()) {
                    if source.parent_node_id == p.node_id
                        && source.definition_id == target.definition_id
                        && provenance.valid()
                        && provenance.structure_revision == view.structure_revision
                        && provenance.source_revision == source.revision
                        && provenance.definition_revision == definition.revision
                        && provenance.method == definition.data.aggregation_method
                        && index.fingerprint(source)?.as_ref() == Some(&provenance.input_hash)
                    {
                        if let Some(inputs) = index.inputs(source) {
                            if inputs.iter().all(|(_, point)| {
                                result
                                    .get(&point.id)
                                    .is_some_and(|(effective, _)| *effective)
                            }) {
                                let points: Vec<_> = inputs.iter().map(|(_, p)| *p).collect();
                                candidate =
                                    calculate(&points, &provenance.method)? == candidate_value;
                            }
                        }
                    }
                }
            }
        }
        result.insert(
            p.id.clone(),
            (p.source_type != "derived" || candidate, candidate),
        );
    }
    Ok(result)
}

pub(super) fn all(view: &CurveView) -> Result<Vec<Analysis>, String> {
    let index = Index::new(view);
    let trusted = trust(view, &index)?;
    let mut result = vec![];
    for series in &view.series {
        let samples: Vec<_> = index
            .children
            .get(series.parent_node_id.as_str())
            .into_iter()
            .flatten()
            .map(|node| {
                let point = index
                    .points
                    .get(series.id.as_str())
                    .and_then(|points| points.get(node.id.as_str()))
                    .copied();
                let (effective, candidate) = point
                    .and_then(|p| trusted.get(&p.id))
                    .copied()
                    .unwrap_or((false, false));
                Sample {
                    node_id: node.id.clone(),
                    title: node.title.clone(),
                    order: node.order,
                    point: point.cloned(),
                    trusted: effective,
                    candidate_trusted: candidate,
                    reason: if point.is_none() {
                        Some("尚未评分".into())
                    } else if !effective {
                        Some("下级采样或结构已变化，请重新汇总。".into())
                    } else {
                        None
                    },
                }
            })
            .collect();
        let points: Vec<_> = samples
            .iter()
            .filter(|s| s.trusted)
            .filter_map(|s| s.point.as_ref())
            .collect();
        let first = points.first().map(|p| p.value);
        let last = points.last().map(|p| p.value);
        let delta = first
            .zip(last)
            .map(|(a, b)| b - a)
            .filter(|v| v.is_finite());
        result.push(Analysis {
            series_id: series.id.clone(),
            total: samples.len(),
            scored: points.len(),
            missing: samples.iter().filter(|s| s.point.is_none()).count(),
            stale: samples
                .iter()
                .filter(|s| s.point.is_some() && !s.trusted)
                .count(),
            minimum: points.iter().map(|p| p.value).reduce(f64::min),
            maximum: points.iter().map(|p| p.value).reduce(f64::max),
            mean: if points.is_empty() {
                None
            } else {
                Some(calculate(&points, "mean")?)
            },
            first,
            last,
            delta,
            samples,
        });
    }
    Ok(result)
}

pub(super) fn aggregate(
    view: &CurveView,
    target: &Series,
    sources: &[String],
) -> Result<Vec<(String, f64, Provenance)>, String> {
    let index = Index::new(view);
    let trusted = trust(view, &index)?;
    let definition = index
        .definitions
        .get(target.definition_id.as_str())
        .ok_or(CORRUPT)?;
    let children = index
        .children
        .get(target.parent_node_id.as_str())
        .ok_or("当前曲线没有可采样的子节点。")?;
    if sources.len() != children.len()
        || sources.iter().collect::<HashSet<_>>().len() != sources.len()
    {
        return Err("请为每个采样节点选择一条下级来源系列。".into());
    }
    let mut by_parent = HashMap::new();
    for id in sources {
        let source = index.series.get(id.as_str()).ok_or(MISSING)?;
        if source.definition_id != target.definition_id
            || !children.iter().any(|n| n.id == source.parent_node_id)
            || by_parent.insert(&source.parent_node_id, *source).is_some()
        {
            return Err(INVALID.into());
        }
    }
    let mut plan = vec![];
    for node in children {
        let source = by_parent.get(&node.id).ok_or(MISSING)?;
        let inputs = index
            .inputs(source)
            .ok_or_else(|| format!("「{}」的下级评分不完整，未写入自动值。", node.title))?;
        if inputs
            .iter()
            .any(|(_, p)| !trusted.get(&p.id).is_some_and(|(effective, _)| *effective))
        {
            return Err("下级曲线包含过期派生值，请从较低层级开始重新汇总。".into());
        }
        let points: Vec<_> = inputs.iter().map(|(_, p)| *p).collect();
        let value = calculate(&points, &definition.data.aggregation_method)?;
        if value < definition.data.scale_min || value > definition.data.scale_max {
            return Err(CORRUPT.into());
        }
        let provenance = Provenance {
            schema: "vss.curve_derivation.v1".into(),
            source_series_id: source.id.clone(),
            source_revision: source.revision,
            definition_revision: definition.revision,
            structure_revision: view.structure_revision,
            method: definition.data.aggregation_method.clone(),
            input_hash: index.fingerprint(source)?.ok_or(CORRUPT)?,
        };
        plan.push((node.id.clone(), value, provenance));
    }
    Ok(plan)
}
