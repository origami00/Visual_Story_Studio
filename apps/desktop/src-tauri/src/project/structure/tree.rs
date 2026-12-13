//! Work-local tree operations. Node IDs, not sibling positions or titles,
//! identify edits. All traversals are iterative, including a deep custom tree.
use super::{
    Action, HashMap, HashSet, INVALID, MAX, Node, NodeData, StructureView, TARGET, Template, ids,
};

pub(super) fn name(value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err("名称不能为空或含有控制字符。".into());
    }
    Ok(value.to_owned())
}

fn data(input: &NodeData) -> Result<NodeData, String> {
    let mut result = input.clone();
    result.title = name(&result.title)?;
    if result
        .attributes
        .keys()
        .any(|k| k.trim().is_empty() || k != k.trim() || k.chars().any(char::is_control))
    {
        return Err("属性名不能为空、含有控制字符或首尾空格。".into());
    }
    Ok(result)
}

pub(super) fn validate_template(template: &Template) -> Result<(), String> {
    let mut names = HashSet::new();
    let mut levels = HashSet::new();
    if !ids::valid_id(&template.id)
        || !(1..=MAX).contains(&template.version)
        || name(&template.name)? != template.name
        || template.levels.is_empty()
    {
        return Err(INVALID.into());
    }
    for (i, level) in template.levels.iter().enumerate() {
        let last = i + 1 == template.levels.len();
        if !ids::valid_id(&level.id)
            || !levels.insert(&level.id)
            || name(&level.name)? != level.name
            || !names.insert(&level.name)
            || level.index != i as i64 + 1
            || level.kind != if last { "terminal" } else { "container" }
            || level.allow_children == last
        {
            return Err(INVALID.into());
        }
    }
    Ok(())
}

pub(super) fn validate(view: &StructureView) -> Result<(), String> {
    if !ids::valid_id(&view.work_id)
        || !ids::valid_id(&view.document_id)
        || !(1..=MAX).contains(&view.revision)
        || !(1..=MAX).contains(&view.document_revision)
    {
        return Err(INVALID.into());
    }
    if view.template_id.is_none() {
        return if view.nodes.is_empty() && view.links.is_empty() && view.selected_id.is_none() {
            Ok(())
        } else {
            Err(INVALID.into())
        };
    }
    let template = view.template()?;
    validate_template(template)?;
    let levels: HashMap<_, _> = template.levels.iter().map(|l| (&l.id, l)).collect();
    let nodes: HashMap<_, _> = view.nodes.iter().map(|n| (&n.id, n)).collect();
    if nodes.len() != view.nodes.len()
        || view
            .selected_id
            .as_ref()
            .is_some_and(|id| !nodes.contains_key(id))
    {
        return Err(INVALID.into());
    }
    let mut ranks: HashMap<_, HashSet<usize>> = HashMap::new();
    let mut children: HashMap<_, Vec<_>> = HashMap::new();
    let mut pending = vec![];
    for node in &view.nodes {
        if !ids::valid_id(&node.id)
            || !(1..=MAX).contains(&node.revision)
            || data(&node.data)? != node.data
            || node.archived != node.archive_root_id.is_some()
            || node
                .primary_variant_id
                .as_deref()
                .is_some_and(|id| !ids::valid_id(id))
            || node.order > MAX as usize
        {
            return Err(INVALID.into());
        }
        let level = levels.get(&node.level_id).ok_or(INVALID)?;
        if let Some(id) = &node.parent_id {
            let parent = nodes.get(id).ok_or(INVALID)?;
            let parent_level = levels.get(&parent.level_id).ok_or(INVALID)?;
            if parent.id == node.id
                || !parent_level.allow_children
                || parent_level.index + 1 != level.index
                || (parent.archived && !node.archived)
            {
                return Err(INVALID.into());
            }
            children.entry(id).or_default().push(&node.id);
        } else {
            if level.index != 1 {
                return Err(INVALID.into());
            }
            pending.push(&node.id);
        }
        if let Some(root) = &node.archive_root_id {
            if root != &node.id
                && node
                    .parent_id
                    .as_ref()
                    .and_then(|id| nodes.get(id))
                    .and_then(|parent| parent.archive_root_id.as_ref())
                    != Some(root)
            {
                return Err(INVALID.into());
            }
        } else if !ranks.entry(&node.parent_id).or_default().insert(node.order) {
            return Err(INVALID.into());
        }
    }
    // Every component must be reachable from a root exactly once. This also
    // detects disconnected cycles in a damaged file, without trusting depth.
    let mut visited = HashSet::new();
    while let Some(id) = pending.pop() {
        if !visited.insert(id) {
            return Err(INVALID.into());
        }
        if let Some(list) = children.get(id) {
            pending.extend(list);
        }
    }
    if visited.len() != nodes.len()
        || ranks
            .values()
            .any(|set| set.iter().any(|v| *v >= set.len()))
    {
        return Err(INVALID.into());
    }
    let mut pairs = HashSet::new();
    let mut links = HashSet::new();
    for link in &view.links {
        let node = nodes.get(&link.node_id).ok_or(INVALID)?;
        if !ids::valid_id(&link.id)
            || !links.insert(&link.id)
            || !ids::valid_id(&link.chapter_id)
            || link.document_id != view.document_id
            || !pairs.insert((&link.node_id, &link.chapter_id))
            || node.primary_variant_id.as_ref() != Some(&link.variant_id)
        {
            return Err(INVALID.into());
        }
    }
    super::scenes::validate(view)
}

fn position(nodes: &[Node], id: &str, archived: bool) -> Result<usize, String> {
    nodes
        .iter()
        .position(|n| n.id == id && n.archived == archived)
        .ok_or_else(|| TARGET.into())
}

fn destination(view: &StructureView, level: &str, parent: &Option<String>) -> Result<(), String> {
    let template = view.template()?;
    let index = if let Some(id) = parent {
        let p = &view.nodes[position(&view.nodes, id, false)?];
        let l = template
            .levels
            .iter()
            .find(|l| l.id == p.level_id)
            .ok_or(INVALID)?;
        if !l.allow_children {
            return Err("末级节点不能再添加子节点。".into());
        }
        l.index + 1
    } else {
        1
    };
    if !template
        .levels
        .iter()
        .any(|l| l.index == index && l.id == level)
    {
        return Err("所选层级与目标父节点不匹配。".into());
    }
    Ok(())
}

fn live_branch(nodes: &[Node], root: usize) -> Vec<usize> {
    let mut children: HashMap<_, Vec<_>> = HashMap::new();
    for (i, node) in nodes.iter().enumerate() {
        if !node.archived
            && let Some(parent) = &node.parent_id
        {
            children.entry(parent).or_default().push(i);
        }
    }
    let mut result = vec![root];
    let mut index = 0;
    while index < result.len() {
        if let Some(list) = children.get(&nodes[result[index]].id) {
            result.extend(list);
        }
        index += 1;
    }
    result
}

// Apply the destination rank after removing the moving node. All other
// siblings keep their relative order, including after an archive/restore.
fn rank(
    nodes: &mut [Node],
    parent: &Option<String>,
    place: Option<(usize, usize)>,
) -> Result<(), String> {
    let mut siblings: Vec<_> = nodes
        .iter()
        .enumerate()
        .filter(|(i, n)| {
            !n.archived && &n.parent_id == parent && place.is_none_or(|(at, _)| *i != at)
        })
        .map(|(i, _)| i)
        .collect();
    siblings.sort_by_key(|&i| nodes[i].order);
    if let Some((at, to)) = place {
        if to > siblings.len() {
            return Err("目标位置已变化，请重新选择。".into());
        }
        siblings.insert(to, at);
    }
    for (order, at) in siblings.into_iter().enumerate() {
        nodes[at].order = order;
    }
    Ok(())
}

pub(super) fn edit(view: &StructureView, action: &Action) -> Result<(Vec<Node>, String), String> {
    let mut nodes = view.nodes.clone();
    let selected = match action {
        Action::Create {
            parent_id,
            level_id,
            data: input,
        } => {
            destination(view, level_id, parent_id)?;
            let order = nodes
                .iter()
                .filter(|n| !n.archived && &n.parent_id == parent_id)
                .count();
            let id = ids::new_id()?;
            nodes.push(Node {
                id: id.clone(),
                parent_id: parent_id.clone(),
                level_id: level_id.clone(),
                order,
                archived: false,
                archive_root_id: None,
                revision: 1,
                primary_variant_id: None,
                status: super::scenes::draft_status(),
                scene: None,
                metadata_extensions: Default::default(),
                data: data(input)?,
            });
            id
        }
        Action::Update {
            node_id,
            data: input,
        } => {
            let at = position(&nodes, node_id, false)?;
            nodes[at].data = data(input)?;
            node_id.clone()
        }
        Action::Move {
            node_id,
            parent_id,
            index,
        } => {
            let at = position(&nodes, node_id, false)?;
            destination(view, &nodes[at].level_id, parent_id)?;
            let old = nodes[at].parent_id.clone();
            nodes[at].parent_id.clone_from(parent_id);
            if old != *parent_id {
                rank(&mut nodes, &old, None)?;
            }
            rank(&mut nodes, parent_id, Some((at, *index)))?;
            node_id.clone()
        }
        Action::Copy {
            node_id,
            parent_id,
            index,
        } => {
            let source = position(&nodes, node_id, false)?;
            destination(view, &nodes[source].level_id, parent_id)?;
            let root = nodes.len();
            let mut copied = HashMap::new();
            for from in live_branch(&nodes, source) {
                let mut copy = nodes[from].clone();
                copy.parent_id = if from == source {
                    parent_id.clone()
                } else {
                    Some(
                        copied
                            .get(copy.parent_id.as_ref().ok_or(INVALID)?)
                            .cloned()
                            .ok_or(INVALID)?,
                    )
                };
                copy.id = ids::new_id()?;
                copy.revision = 1;
                copy.primary_variant_id = None;
                if let Some(scene) = &mut copy.scene {
                    scene.clues.clear();
                }
                copied.insert(nodes[from].id.clone(), copy.id.clone());
                nodes.push(copy);
            }
            rank(&mut nodes, parent_id, Some((root, *index)))?;
            nodes[root].id.clone()
        }
        Action::Archive { node_id } => {
            let at = position(&nodes, node_id, false)?;
            let parent = nodes[at].parent_id.clone();
            for i in live_branch(&nodes, at) {
                nodes[i].archived = true;
                nodes[i].archive_root_id = Some(node_id.clone());
            }
            rank(&mut nodes, &parent, None)?;
            node_id.clone()
        }
        Action::Restore { node_id } => {
            let at = position(&nodes, node_id, true)?;
            if nodes[at].archive_root_id.as_ref() != Some(node_id) {
                return Err("请从本次归档的根节点恢复子树。".into());
            }
            let parent = nodes[at].parent_id.clone();
            destination(view, &nodes[at].level_id, &parent)?;
            let size = nodes
                .iter()
                .filter(|n| !n.archived && n.parent_id == parent)
                .count();
            let order = nodes[at].order.min(size);
            for node in &mut nodes {
                if node.archive_root_id.as_ref() == Some(node_id) {
                    node.archived = false;
                    node.archive_root_id = None;
                }
            }
            rank(&mut nodes, &parent, Some((at, order)))?;
            node_id.clone()
        }
        _ => return Err(INVALID.into()),
    };
    if nodes == view.nodes {
        return Err("节点内容和位置没有变化。".into());
    }
    for (node, old) in nodes.iter_mut().zip(&view.nodes) {
        if *node != *old {
            if old.revision >= MAX {
                return Err(INVALID.into());
            }
            node.revision += 1;
        }
    }
    Ok((nodes, selected))
}
