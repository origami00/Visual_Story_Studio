//! Closed paths in explicit saved payoff references, independent of story time.
use super::{facts::*, *};
use std::collections::VecDeque;
struct Edge<'a> {
    from: usize,
    to: usize,
    clue: &'a Clue,
}
fn groups(forward: &[Vec<usize>], reverse: &[Vec<usize>], edges: &[Edge<'_>]) -> Vec<Vec<usize>> {
    let mut seen = vec![false; forward.len()];
    let mut order = Vec::with_capacity(forward.len());
    for start in 0..forward.len() {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![(start, 0)];
        while let Some((node, next)) = stack.last_mut() {
            if let Some(edge) = forward[*node].get(*next) {
                *next += 1;
                let to = edges[*edge].to;
                if !seen[to] {
                    seen[to] = true;
                    stack.push((to, 0));
                }
            } else {
                order.push(*node);
                stack.pop();
            }
        }
    }
    seen.fill(false);
    let mut result = vec![];
    for start in order.into_iter().rev() {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![start];
        let mut group = vec![];
        while let Some(node) = stack.pop() {
            group.push(node);
            for &from in &reverse[node] {
                if !seen[from] {
                    seen[from] = true;
                    stack.push(from);
                }
            }
        }
        if group.len() > 1 {
            group.sort_unstable();
            result.push(group);
        }
    }
    result.sort_by_key(|group| group[0]);
    result
}
// One deterministic, finite witness per mutually connected group, not an
// exponential enumeration of all possible paths or a claim about narrative order.
fn witness(
    group: &[usize],
    forward: &[Vec<usize>],
    edges: &[Edge<'_>],
) -> Result<Vec<usize>, String> {
    let members: HashSet<_> = group.iter().copied().collect();
    let first = *forward[group[0]]
        .iter()
        .find(|&&i| members.contains(&edges[i].to))
        .ok_or(CORRUPT)?;
    let start = edges[first].to;
    let goal = edges[first].from;
    let mut previous = HashMap::new();
    let mut seen = HashSet::from([start]);
    let mut queue = VecDeque::from([start]);
    while let Some(node) = queue.pop_front() {
        if node == goal {
            break;
        }
        for &edge in &forward[node] {
            let to = edges[edge].to;
            if members.contains(&to) && seen.insert(to) {
                previous.insert(to, edge);
                queue.push_back(to);
            }
        }
    }
    let mut back = vec![];
    let mut node = goal;
    while node != start {
        let edge = *previous.get(&node).ok_or(CORRUPT)?;
        back.push(edge);
        node = edges[edge].from;
    }
    back.reverse();
    let mut path = vec![first];
    path.extend(back);
    Ok(path)
}
pub(super) fn observe(b: &mut Builder, data: &Structure) -> Result<(), String> {
    if !data.scene_available {
        return Ok(());
    }
    let all: BTreeMap<_, _> = data.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    if all.len() != data.nodes.len() {
        return Err(CORRUPT.into());
    }
    let nodes: Vec<_> = all.values().copied().filter(|n| !n.archived).collect();
    let index: HashMap<_, _> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let mut edges = vec![];
    for (from, node) in nodes.iter().enumerate() {
        if let Some(scene) = &node.scene {
            for clue in &scene.clues {
                if let Some(target) = &clue.target_id {
                    let target = all.get(target.as_str()).ok_or(CORRUPT)?;
                    if target.id == node.id {
                        return Err(CORRUPT.into());
                    }
                    if !target.archived {
                        edges.push(Edge {
                            from,
                            to: *index.get(target.id.as_str()).ok_or(CORRUPT)?,
                            clue,
                        });
                    }
                }
            }
        }
    }
    edges.sort_by(|a, c| (a.from, a.to, &a.clue.id).cmp(&(c.from, c.to, &c.clue.id)));
    let mut forward = vec![vec![]; nodes.len()];
    let mut reverse = forward.clone();
    for (i, edge) in edges.iter().enumerate() {
        forward[edge.from].push(i);
        reverse[edge.to].push(edge.from);
    }
    let groups = groups(&forward, &reverse, &edges);
    b.count(
        "伏笔闭合关联组",
        groups.len(),
        "每组展示一条可核对的已保存闭合路径；不判断好坏、时间先后或作者意图。",
    );
    for group in groups {
        let path = witness(&group, &forward, &edges)?;
        let mut evidence = vec![];
        let mut names = vec![];
        for (step, index) in path.iter().enumerate() {
            let edge = &edges[*index];
            let source = nodes[edge.from];
            let target = nodes[edge.to];
            names.push(source.title.as_str());
            evidence.push(rules::node_evidence(
                b,
                source,
                Some(edge.clue),
                vec![
                    format!("已保存伏笔：{}", edge.clue.text),
                    format!("路径第 {} 步：明确回收到「{}」。", step + 1, target.title),
                    format!("回收节点版本：{}", target.revision),
                ],
            ));
            evidence.push(rules::node_evidence(
                b,
                target,
                None,
                vec![format!(
                    "路径第 {} 步的回收节点；这里只核对保存的关联。",
                    step + 1
                )],
            ));
        }
        names.push(nodes[edges[path[0]].from].title.as_str());
        b.observe(Rule{key:"clue_closed_payoff_path",domain:"structure",title:"伏笔回收关联形成闭合路径",question:"这是否是有意的回环、呼应、倒叙或平行叙事？可保持原样；若需调整，请回到具体伏笔核对回收目标。"},&nodes[group[0]].id,format!("已保存的回收指向形成「{}」。这只是结构关联路径，不代表事件发生时间或阅读先后，也不表示故事有错。",names.join(" → ")),evidence);
    }
    Ok(())
}
