use super::{facts::*, *};
fn shown(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        _ => value.to_string(),
    }
}
pub(super) fn node_evidence(
    b: &Builder,
    node: &Node,
    clue: Option<&Clue>,
    extra: Vec<String>,
) -> Evidence {
    let mut location = b.location(
        if clue.is_some() { "clue" } else { "node" },
        clue.map_or(node.id.as_str(), |c| c.id.as_str()),
    );
    location.node_id = Some(node.id.clone());
    location.archived = node.archived;
    location.clue_id = clue.map(|c| c.id.clone());
    let mut facts = vec![format!("节点版本：{}", node.revision)];
    facts.extend(extra);
    b.evidence(&node.title, facts, location)
}
pub(super) fn structure(b: &mut Builder, data: Structure) -> Result<(), String> {
    super::clue_sequences::observe(b, &data)?;
    let nodes: HashMap<_, _> = data.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let active: Vec<_> = data.nodes.iter().filter(|n| !n.archived).collect();
    b.count(
        "活动结构节点",
        active.len(),
        "只计本作品的活动节点；正文可以独立于骨架。",
    );
    let mut open = 0;
    let mut resolved = 0;
    for node in active {
        let Some(scene) = &node.scene else { continue };
        let entries = [
            ("目标", &scene.goal),
            ("冲突", &scene.conflict),
            ("结果", &scene.outcome),
        ];
        let blank: Vec<_> = entries
            .iter()
            .filter(|(_, value)| value.trim().is_empty())
            .map(|(name, _)| *name)
            .collect();
        if !blank.is_empty() && blank.len() < 3 {
            b.observe(
                Rule {
                    key: "scene_planning_blanks",
                    domain: "structure",
                    title: "场景卡有尚未填写的规划栏位",
                    question: "这些留白是否有意保留？可按创作需要在场景卡核对。",
                },
                &node.id,
                format!("「{}」的{}仍为空。", node.title, blank.join("、")),
                vec![node_evidence(
                    b,
                    node,
                    None,
                    entries
                        .iter()
                        .map(|(name, value)| {
                            format!(
                                "{name}：{}",
                                if value.is_empty() {
                                    "（未填写）"
                                } else {
                                    value
                                }
                            )
                        })
                        .collect(),
                )],
            );
        }
        for clue in &scene.clues {
            let evidence = node_evidence(
                b,
                node,
                Some(clue),
                vec![format!("已保存伏笔：{}", clue.text)],
            );
            if let Some(target) = &clue.target_id {
                resolved += 1;
                let target = nodes.get(target.as_str()).ok_or(CORRUPT)?;
                if target.archived {
                    b.observe(
                        Rule {
                            key: "clue_archived_payoff",
                            domain: "structure",
                            title: "伏笔的回收节点已归档",
                            question: "要恢复目标节点，还是在伏笔面板明确重新安排回收？",
                        },
                        &clue.id,
                        format!(
                            "「{}」仍明确指向「{}」，目标已归档；原关联没有被删除。",
                            node.title, target.title
                        ),
                        vec![
                            evidence,
                            node_evidence(b, target, None, vec!["节点状态：已归档".into()]),
                        ],
                    );
                } else if node.parent_id == target.parent_id && node.order > target.order {
                    b.observe(
                        Rule {
                            key: "clue_earlier_payoff",
                            domain: "structure",
                            title: "回收节点位于同级叙事顺序的前方",
                            question: "这是否是有意的倒叙或提前揭示？",
                        },
                        &clue.id,
                        format!(
                            "在当前同级节点顺序中，「{}」先于「{}」。这不代表世界内发生时间。",
                            target.title, node.title
                        ),
                        vec![
                            evidence,
                            node_evidence(
                                b,
                                target,
                                None,
                                vec![format!("同级顺序：{}", target.order + 1)],
                            ),
                        ],
                    );
                }
            } else {
                open += 1;
                b.observe(
                    Rule {
                        key: "clue_open",
                        domain: "structure",
                        title: "伏笔尚未指定回收节点",
                        question: "这条伏笔需要后续回收，还是有意保持开放？",
                    },
                    &clue.id,
                    format!("「{}」保存了一条尚未绑定回收目标的伏笔。", node.title),
                    vec![evidence],
                );
            }
        }
    }
    if data.scene_available {
        b.count(
            "开放伏笔",
            open,
            "只计已保存且未指定回收目标的伏笔；开放不等于错误。",
        );
        b.count(
            "已指定回收的伏笔",
            resolved,
            "按每条稳定伏笔记录计数；共享同一回收关系仍分别保留。",
        );
    }
    Ok(())
}
fn event_evidence(b: &Builder, event: &Event, notes: Vec<String>) -> Evidence {
    let mut l = b.location("event", &event.id);
    l.event_id = Some(event.id.clone());
    b.evidence(&event.title, notes, l)
}
pub(super) fn events(b: &mut Builder, data: &Events) -> Result<(), String> {
    let used: BTreeSet<_> = data
        .work_links
        .iter()
        .filter(|l| l.work_id == b.work)
        .map(|l| l.event_id.as_str())
        .collect();
    let events: BTreeMap<_, _> = data
        .events
        .iter()
        .filter(|e| used.contains(e.id.as_str()))
        .map(|e| (e.id.as_str(), e))
        .collect();
    if events.len() != used.len() {
        return Err(CORRUPT.into());
    }
    let relations: Vec<_> = data
        .relations
        .iter()
        .filter(|r| {
            used.contains(r.source_event_id.as_str()) && used.contains(r.target_event_id.as_str())
        })
        .collect();
    b.count(
        "作品使用的规范事件",
        events.len(),
        "只通过活动 EventWorkLink 取数；没有呈现不代表遗漏。",
    );
    b.count(
        "作品事件间关系",
        relations.len(),
        "关系两端均被本作品明确使用；不混入世界时间或节点顺序。",
    );
    let connected: HashSet<_> = relations
        .iter()
        .flat_map(|r| [r.source_event_id.as_str(), r.target_event_id.as_str()])
        .collect();
    for event in events
        .values()
        .filter(|e| !connected.contains(e.id.as_str()))
    {
        b.observe(
            Rule {
                key: "event_unconnected",
                domain: "events",
                title: "作品事件之间尚未记录关系",
                question: "它是否独立成立，或需要补充原因、结果及其他语义关系？",
            },
            &event.id,
            format!(
                "「{}」已被此作品使用，与本作品其他已用事件之间尚无已保存关系。",
                event.title
            ),
            vec![event_evidence(
                b,
                event,
                vec!["范围：当前作品使用的事件之间".into()],
            )],
        );
    }
    // Iterative Kosaraju: permitted causal cycles are observations, never a DAG gate.
    let ids: Vec<_> = events.keys().copied().collect();
    let index: HashMap<_, _> = ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let mut forward = vec![vec![]; ids.len()];
    let mut reverse = forward.clone();
    let causes: Vec<_> = relations
        .iter()
        .copied()
        .filter(|r| r.relation_type == "causes" && r.is_canonical)
        .collect();
    for r in &causes {
        let a = index[r.source_event_id.as_str()];
        let c = index[r.target_event_id.as_str()];
        forward[a].push(c);
        reverse[c].push(a)
    }
    let mut seen = vec![false; ids.len()];
    let mut order = vec![];
    for start in 0..ids.len() {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![(start, 0)];
        while let Some((n, next)) = stack.last_mut() {
            if *next < forward[*n].len() {
                let to = forward[*n][*next];
                *next += 1;
                if !seen[to] {
                    seen[to] = true;
                    stack.push((to, 0))
                }
            } else {
                order.push(*n);
                stack.pop();
            }
        }
    }
    seen.fill(false);
    let mut cycle_count = 0;
    for start in order.into_iter().rev() {
        if seen[start] {
            continue;
        }
        let mut group = vec![];
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(n) = stack.pop() {
            group.push(n);
            for to in &reverse[n] {
                if !seen[*to] {
                    seen[*to] = true;
                    stack.push(*to)
                }
            }
        }
        if group.len() < 2 {
            continue;
        }
        group.sort_unstable();
        cycle_count += 1;
        let member: HashSet<_> = group.iter().map(|n| ids[*n]).collect();
        let edges: Vec<_> = causes
            .iter()
            .filter(|r| {
                member.contains(r.source_event_id.as_str())
                    && member.contains(r.target_event_id.as_str())
            })
            .collect();
        let evidence = group
            .iter()
            .map(|n| {
                let event = events[ids[*n]];
                let outgoing: Vec<_> = edges
                    .iter()
                    .filter(|r| r.source_event_id == event.id)
                    .map(|r| {
                        format!(
                            "已确认因果 → {}（关系 {}）",
                            events[r.target_event_id.as_str()].title,
                            r.id
                        )
                    })
                    .collect();
                event_evidence(b, event, outgoing)
            })
            .collect();
        b.observe(Rule { key: "event_causal_cycle", domain: "events", title: "存在已记录的因果环", question: "是否需要在时间线的因果闭环、规则与事件设定中核对这个环？" }, ids[group[0]], format!("{} 个作品事件通过 {} 条已确认因果关系互相可达。因果环允许存在；这项观察不判断时间闭环是否合法。",group.len(),edges.len()), evidence);
    }
    b.count(
        "已记录因果环组",
        cycle_count,
        "只统计已确认因果关系中彼此能够沿关系到达的事件组；不自动禁止、修正或建立时间闭环。",
    );
    Ok(())
}
pub(super) fn arcs(b: &mut Builder, data: &Arcs, events: Option<&Events>) -> Result<(), String> {
    b.count(
        "本作品人物弧光",
        data.arcs.len(),
        "弧光是作者的作品层分析，不覆盖项目级状态变化。",
    );
    let Some(events) = events else { return Ok(()) };
    let used: HashSet<_> = events
        .work_links
        .iter()
        .filter(|l| l.work_id == b.work)
        .map(|l| l.event_id.as_str())
        .collect();
    let event_names: HashMap<_, _> = events.events.iter().map(|e| (e.id.as_str(), e)).collect();
    let states: HashMap<_, _> = data.states.iter().map(|s| (s.id.as_str(), s)).collect();
    let people: HashMap<_, _> = data.characters.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut count = 0;
    for arc in &data.arcs {
        let person = people.get(arc.character_id.as_str()).ok_or(CORRUPT)?;
        let mut l = b.location("characterArc", &arc.id);
        l.character_id = Some(arc.character_id.clone());
        let arc_evidence = b.evidence(
            &format!("{} · 人物弧光", person.name),
            vec![
                format!("弧光版本：{}", arc.version),
                format!("初始：{}", arc.initial_state),
                format!("最终：{}", arc.final_state),
                format!("信念：{}", arc.core_belief),
                format!("中心冲突：{}", arc.central_conflict),
                format!("变化方向：{}", arc.transformation_direction),
            ],
            l,
        );
        let changes: Vec<_> = data
            .changes
            .iter()
            .filter(|c| c.character_id == arc.character_id && used.contains(c.event_id.as_str()))
            .collect();
        count += changes.len();
        if changes.is_empty() {
            b.observe(Rule { key: "arc_no_work_state_evidence", domain: "arcs", title: "弧光尚无本作品事件中的状态变化依据", question: "是否需要关联本作品事件并记录状态变化，或保留当前分析性弧光？" }, &arc.id, format!("「{}」已有作品弧光；该人物的状态变化中，没有由本作品已用事件触发的记录。项目中其他事件的事实未被当作本作依据。",person.name), vec![arc_evidence]);
            continue;
        }
        let mut evidence = vec![arc_evidence];
        for c in changes {
            let state = states.get(c.state_id.as_str()).ok_or(CORRUPT)?;
            if state.character_id != c.character_id {
                return Err(CORRUPT.into());
            }
            let event = event_names.get(c.event_id.as_str()).ok_or(CORRUPT)?;
            let mut l = b.location("stateChange", &c.id);
            l.character_id = Some(c.character_id.clone());
            l.event_id = Some(c.event_id.clone());
            evidence.push(b.evidence(
                &format!("{} · {}", event.title, state.state_name),
                vec![
                    format!("变化前：{}", shown(&c.before_value)),
                    format!("变化后：{}", shown(&c.after_value)),
                    format!("作者说明：{}", c.change_description),
                    time_context(data, c)?,
                ],
                l,
            ));
        }
        b.observe(Rule { key: "arc_saved_state_evidence", domain: "arcs", title: "弧光已有可追溯的作品事件依据", question: "这些状态事实与作者设定的初始、最终状态及变化方向是否一致？" }, &arc.id, format!("「{}」有 {} 条由本作品已用事件触发的状态变化。这里只列已保存事实，不根据写入顺序推断故事世界的先后。",person.name,evidence.len()-1), evidence);
    }
    b.count(
        "弧光关联状态依据",
        count,
        "按每个作品弧光人物、且触发事件有活动作品使用来取数；不按创建时间伪造叙事顺序。",
    );
    Ok(())
}
pub(super) fn sample_evidence(b: &Builder, series: &Series, sample: &Sample) -> Evidence {
    let mut l = b.location(
        if sample.point.is_some() {
            "curvePoint"
        } else {
            "curveSeries"
        },
        sample
            .point
            .as_ref()
            .map_or(series.id.as_str(), |p| p.id.as_str()),
    );
    l.series_id = Some(series.id.clone());
    l.node_id = Some(sample.node_id.clone());
    let facts = sample.point.as_ref().map_or_else(
        || vec!["此真实直接子节点尚无评分；未用零填补。".into()],
        |p| {
            vec![
                format!(
                    "评分：{}；来源：{}；版本：{}",
                    p.value,
                    match p.source_type.as_str() {
                        "manual" => "人工评分",
                        "derived" => "自动汇总",
                        "imported" => "导入评分",
                        _ => "未知来源",
                    },
                    p.revision
                ),
                format!("人工锁定：{}", if p.locked { "是" } else { "否" }),
                format!("批注：{}", p.annotation),
                sample
                    .reason
                    .clone()
                    .unwrap_or_else(|| "原生来源校验通过。".into()),
            ]
        },
    );
    b.evidence(&format!("{} · {}", series.name, sample.title), facts, l)
}
pub(super) fn curves(b: &mut Builder, data: &Curves) -> Result<(), String> {
    let definitions: HashMap<_, _> = data
        .definitions
        .iter()
        .map(|d| (d.id.as_str(), d))
        .collect();
    let analyses: HashMap<_, _> = data
        .analysis
        .iter()
        .map(|a| (a.series_id.as_str(), a))
        .collect();
    let mut total = 0;
    let mut missing = 0;
    let mut stale = 0;
    b.count(
        "本作品曲线系列",
        data.series.len(),
        "量表和系列分开；不跨不同指标强制比较。",
    );
    for s in &data.series {
        let d = definitions.get(s.definition_id.as_str()).ok_or(CORRUPT)?;
        let a = analyses.get(s.id.as_str()).ok_or(CORRUPT)?;
        total += a.samples.len();
        let absent: Vec<_> = a.samples.iter().filter(|n| n.point.is_none()).collect();
        missing += absent.len();
        let expired: Vec<_> = a
            .samples
            .iter()
            .filter(|n| n.point.is_some() && !n.trusted)
            .collect();
        stale += expired.len();
        if !absent.is_empty() {
            b.observe(Rule { key: "curve_missing_samples", domain: "curves", title: "曲线存在尚未评分的真实采样节点", question: "这些节点是否需要评分，或有意保持缺失？" }, &s.id, format!("「{} / {}」有 {} / {} 个直接子节点尚无评分。缺失值不会补零，也不会跨过空缺连接走势。",d.name,s.name,absent.len(),a.samples.len()), absent.iter().map(|n|sample_evidence(b,s,n)).collect());
        }
        if !expired.is_empty() {
            b.observe(Rule { key: "curve_stale_samples", domain: "curves", title: "曲线包含来源已变化的派生采样", question: "是否需要到曲线工作区核对来源并重新汇总？" }, &s.id, format!("「{}」的 {} 个有效评分未通过当前来源校验，本次走势排除这些值。原人工值和锁定信息保留。",s.name,expired.len()), expired.iter().map(|n|sample_evidence(b,s,n)).collect());
        }
        for n in a.samples.iter().filter(|n| {
            n.trusted
                && n.point
                    .as_ref()
                    .is_some_and(|p| p.is_turning_point && p.annotation.trim().is_empty())
        }) {
            b.observe(
                Rule {
                    key: "curve_turning_note",
                    domain: "curves",
                    title: "标记的关键转折尚无批注",
                    question: "是否需要说明这个转折的叙事依据，或保留空白？",
                },
                &n.point.as_ref().unwrap().id,
                format!("「{} / {}」由作者标记为转折，批注仍为空。", s.name, n.title),
                vec![sample_evidence(b, s, n)],
            );
        }
        let magnitude = d.scale_min.abs().max(d.scale_max.abs());
        let span = d.scale_max / magnitude - d.scale_min / magnitude;
        let pair = a
            .samples
            .windows(2)
            .filter(|w| w[0].trusted && w[1].trusted && w.iter().all(|n| n.point.is_some()))
            .map(|w| {
                let from = w[0].point.as_ref().unwrap().value;
                let to = w[1].point.as_ref().unwrap().value;
                let fraction = (to / magnitude - from / magnitude) / span;
                (w, fraction)
            })
            .max_by(|a, c| a.1.abs().total_cmp(&c.1.abs()));
        if let Some((w, fraction)) = pair {
            if !fraction.is_finite() {
                return Err(CORRUPT.into());
            }
            let from = w[0].point.as_ref().unwrap().value;
            let to = w[1].point.as_ref().unwrap().value;
            b.observe(Rule { key: "curve_adjacent_movement", domain: "curves", title: "当前可信采样中的最大相邻变化", question: "这个走势是否符合作者对该指标的意图？" }, &s.id, format!("「{} / {}」从「{}」的 {} 到「{}」的 {}，占该量表跨度 {:.2}%。只比较本系列相邻且可信的实际采样；没有据此评价故事好坏。",d.name,s.name,w[0].title,from,w[1].title,to,fraction*100.0), vec![sample_evidence(b,s,&w[0]),sample_evidence(b,s,&w[1])]);
        }
        // Keep the actual series parent/revision available for precise empty-series navigation.
        if a.samples.is_empty() {
            let mut l = b.location("curveSeries", &s.id);
            l.node_id = Some(s.parent_node_id.clone());
            l.series_id = Some(s.id.clone());
            b.observe(
                Rule {
                    key: "curve_no_active_samples",
                    domain: "curves",
                    title: "曲线父节点暂时没有活动直接子节点",
                    question: "是否继续搭建这个父节点的结构，或保留空系列？",
                },
                &s.id,
                format!(
                    "「{}」系列版本 {} 没有可采样的活动直接子节点。",
                    s.name, s.revision
                ),
                vec![b.evidence(&s.name, vec!["未推测评分，也未创建新节点。".into()], l)],
            );
        }
    }
    b.count("真实曲线采样位", total, "同一节点在不同系列分别计数。");
    b.count("缺失评分", missing, "未评分与零分严格区分。");
    b.count(
        "过期来源评分",
        stale,
        "只按原生曲线来源验证判断，排除于相邻走势。",
    );
    Ok(())
}
