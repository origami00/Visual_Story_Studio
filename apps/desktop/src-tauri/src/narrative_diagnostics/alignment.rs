//! Join only native-validated identities. A state fact does not imply on-screen cast.
use super::{facts::*, *};
fn value(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_owned)
}
pub(super) fn observe(
    b: &mut Builder,
    data: &Usage,
    arcs: Option<&Arcs>,
    curves: Option<&Curves>,
) -> Result<(), String> {
    let nodes: BTreeMap<_, _> = data
        .nodes
        .iter()
        .filter(|n| n.work_id == b.work)
        .map(|n| (n.id.as_str(), n))
        .collect();
    let events: HashMap<_, _> = data
        .events
        .iter()
        .map(|e| (e.id.as_str(), e.name.as_str()))
        .collect();
    let people: HashMap<_, _> = data
        .characters
        .iter()
        .map(|c| (c.id.as_str(), c.name.as_str()))
        .collect();
    let presentations: Vec<_> = data
        .presentations
        .iter()
        .filter(|p| p.work_id == b.work && !p.archived)
        .collect();
    let cast: Vec<_> = data
        .scene_characters
        .iter()
        .filter(|c| c.work_id == b.work && !c.archived)
        .collect();
    b.count(
        "正式事件呈现",
        presentations.len(),
        "逐条计算呈现身份；同事件同节点的多次呈现分别保留，节点归档也不静默删除。",
    );
    b.count(
        "正式场景人物关联",
        cast.len(),
        "只使用明确的场景人物关联；视角、主角和状态变化不自动制造出场。",
    );
    let mut linked = 0;
    for node in nodes.values() {
        let shown: Vec<_> = presentations
            .iter()
            .copied()
            .filter(|p| p.node_id == node.id)
            .collect();
        let present_cast: Vec<_> = cast
            .iter()
            .copied()
            .filter(|c| c.node_id == node.id)
            .collect();
        if shown.is_empty() && present_cast.is_empty() {
            continue;
        }
        let event_ids: HashSet<_> = shown.iter().map(|p| p.event_id.as_str()).collect();
        let mut evidence = vec![];
        let mut location = b.location("node", &node.id);
        location.node_id = Some(node.id.clone());
        location.archived = node.archived;
        evidence.push(b.evidence(
            &node.name,
            vec![if node.archived {
                "节点状态：已归档；原呈现和人物关联仍保留。".into()
            } else {
                "节点状态：活动。".into()
            }],
            location,
        ));
        for p in &shown {
            let event = events.get(p.event_id.as_str()).ok_or(CORRUPT)?;
            let mut l = b.location("eventPresentation", &p.id);
            l.node_id = Some(node.id.clone());
            l.event_id = Some(p.event_id.clone());
            l.archived = node.archived;
            let viewpoint = p
                .viewpoint_character_id
                .as_ref()
                .map(|id| people.get(id.as_str()).copied().ok_or(CORRUPT))
                .transpose()?;
            evidence.push(b.evidence(
                &format!("{event} · {}", p.presentation_type),
                vec![
                    format!(
                        "独立呈现版本：{}；揭示顺序：{}；主要呈现：{}",
                        p.revision,
                        p.reveal_order,
                        if p.is_primary { "是" } else { "否" }
                    ),
                    format!(
                        "视角：{}；不自动认定为正式出场。",
                        viewpoint.unwrap_or("未指定")
                    ),
                    format!("呈现说明：{}", p.description),
                ],
                l,
            ));
        }
        for c in &present_cast {
            let person = people.get(c.character_id.as_str()).ok_or(CORRUPT)?;
            let mut l = b.location("sceneCharacter", &c.id);
            l.node_id = Some(node.id.clone());
            l.character_id = Some(c.character_id.clone());
            l.archived = node.archived;
            evidence.push(b.evidence(
                &format!("{person} · 正式场景关联"),
                vec![
                    format!("关联版本：{}；已通过本作品活动人物使用核对。", c.revision),
                    format!("作者说明：{}", c.description),
                ],
                l,
            ));
        }
        let mut changes = 0;
        let mut arc_count = 0;
        if let Some(arcs) = arcs {
            let work_arcs: HashMap<_, _> = arcs
                .arcs
                .iter()
                .map(|a| (a.character_id.as_str(), a))
                .collect();
            let states: HashMap<_, _> = arcs.states.iter().map(|s| (s.id.as_str(), s)).collect();
            let mut used_arcs = HashSet::new();
            for change in arcs.changes.iter().filter(|c| {
                event_ids.contains(c.event_id.as_str())
                    && work_arcs.contains_key(c.character_id.as_str())
            }) {
                let arc = work_arcs[change.character_id.as_str()];
                let person = people.get(change.character_id.as_str()).ok_or(CORRUPT)?;
                let event = events.get(change.event_id.as_str()).ok_or(CORRUPT)?;
                let state = states.get(change.state_id.as_str()).ok_or(CORRUPT)?;
                if state.character_id != change.character_id {
                    return Err(CORRUPT.into());
                }
                if used_arcs.insert(&arc.id) {
                    arc_count += 1;
                    let mut l = b.location("characterArc", &arc.id);
                    l.character_id = Some(change.character_id.clone());
                    evidence.push(b.evidence(
                        &format!("{person} · 本作品弧光"),
                        vec![
                            format!(
                                "弧光版本：{}；初始：{}；最终：{}",
                                arc.version, arc.initial_state, arc.final_state
                            ),
                            format!(
                                "方向：{}；中心冲突：{}",
                                arc.transformation_direction, arc.central_conflict
                            ),
                        ],
                        l,
                    ));
                }
                changes += 1;
                let mut l = b.location("stateChange", &change.id);
                l.event_id = Some(change.event_id.clone());
                l.character_id = Some(change.character_id.clone());
                evidence.push(b.evidence(&format!("{person} · {event} · {}",state.state_name),vec![format!("变化前：{}；变化后：{}",value(&change.before_value),value(&change.after_value)),format!("作者说明：{}",change.change_description),time_context(arcs,change)?,"此事实仅由呈现事件触发，不代表人物必然出场，也不根据创建时间决定世界内先后。".into()],l));
            }
        }
        for profile in data
            .incident_profiles
            .iter()
            .filter(|p| !p.archived && event_ids.contains(p.event_id.as_str()))
        {
            let person = people.get(profile.protagonist_id.as_str()).ok_or(CORRUPT)?;
            let event = events.get(profile.event_id.as_str()).ok_or(CORRUPT)?;
            let mut l = b.location("incitingIncident", &profile.event_id);
            l.event_id = Some(profile.event_id.clone());
            l.character_id = Some(profile.protagonist_id.clone());
            evidence.push(b.evidence(
                &format!("{event} · 激励事件档案"),
                vec![
                    format!("主角：{person}；版本：{}", profile.revision),
                    format!("初始平衡：{}", profile.initial_equilibrium),
                    format!("打破平衡：{}", profile.disruption),
                    format!("新欲望：{}", profile.new_desire),
                    format!("戏剧性问题：{}", profile.dramatic_question),
                    format!("初始障碍：{}", profile.initial_obstacle),
                    format!("生活变化：{}", profile.life_change_description),
                ],
                l,
            ));
        }
        let mut samples = 0;
        if let Some(curves) = curves {
            let series: HashMap<_, _> = curves.series.iter().map(|s| (s.id.as_str(), s)).collect();
            for analysis in &curves.analysis {
                for sample in analysis.samples.iter().filter(|s| s.node_id == node.id) {
                    samples += 1;
                    evidence.push(rules::sample_evidence(
                        b,
                        series.get(analysis.series_id.as_str()).ok_or(CORRUPT)?,
                        sample,
                    ));
                }
            }
        }
        let mut seen = HashSet::new();
        evidence.retain(|e| seen.insert(e.key.clone()));
        b.observe(Rule { key: "saved_node_alignment", domain: "alignment", title: "正式呈现、出场与叙事采样可联查", question: "这些已保存事实是否符合作者对本节点、人物变化及量表走势的安排？" }, &node.id, format!("「{}」有 {} 次独立呈现、{} 条正式人物关联、{} 条由呈现事件触发且关联本作品弧光的状态事实、{} 条弧光和 {} 个曲线采样位。各类事实独立保存；未记录或缺失不会补写，也不会据此判定质量。",node.name,shown.len(),present_cast.len(),changes,arc_count,samples), evidence);
        linked += 1;
    }
    b.count(
        "可联查正式关联的节点",
        linked,
        "通过真实呈现和正式出场连接事实；事件的世界时间、叙事揭示顺序与状态变化保持各自含义。",
    );
    Ok(())
}
