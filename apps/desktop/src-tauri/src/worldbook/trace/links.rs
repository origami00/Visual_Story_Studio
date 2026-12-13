use super::{Kind, rows};
use rusqlite::Connection;
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Link {
    source_id: String,
    label: String,
    detail: String,
    target_kind: String,
    target_id: String,
    title: String,
    archived: bool,
    work_id: Option<String>,
}

// Each edge is traversed by its persisted key in both directions. The source row is
// part of the result so the host can verify the same edge again before navigation.
struct Edge {
    from: Kind,
    to: &'static str,
    table: &'static str,
    source: &'static str,
    target: &'static str,
    forward: &'static str,
    back: &'static str,
    detail: &'static str,
    condition: &'static str,
}

const EDGES: &[Edge] = &[
    Edge {
        from: Kind::World,
        to: "world",
        table: "worlds e",
        source: "e.id",
        target: "e.parent_world_id",
        forward: "上级世界",
        back: "下属世界",
        detail: "''",
        condition: "1",
    },
    Edge {
        from: Kind::Entity,
        to: "world",
        table: "lore_entities e",
        source: "e.id",
        target: "e.world_id",
        forward: "归属世界",
        back: "世界设定",
        detail: "e.entity_type",
        condition: "1",
    },
    Edge {
        from: Kind::Proposal,
        to: "world",
        table: "lore_proposals e",
        source: "e.id",
        target: "e.world_id",
        forward: "提案所属世界",
        back: "相关原始提案",
        detail: "e.stage",
        condition: "1",
    },
    Edge {
        from: Kind::Proposal,
        to: "entity",
        table: "lore_proposals e",
        source: "e.id",
        target: "e.entity_id",
        forward: "提案修订对象",
        back: "针对本设定的提案",
        detail: "'基于版本 '||e.base_revision",
        condition: "1",
    },
    Edge {
        from: Kind::Proposal,
        to: "entity",
        table: "lore_proposals e",
        source: "e.id",
        target: "e.resolved_entity_id",
        forward: "正式采用的设定",
        back: "已采用的原始提案",
        detail: "''",
        condition: "e.stage='confirmed'",
    },
    Edge {
        from: Kind::Rule,
        to: "world",
        table: "setting_rules e LEFT JOIN timelines t ON t.id=e.timeline_id AND t.project_id=e.project_id",
        source: "e.id",
        target: "coalesce(e.world_id,t.world_id)",
        forward: "规则适用世界",
        back: "世界内的规则",
        detail: "coalesce(t.name,'世界范围')",
        condition: "1",
    },
    Edge {
        from: Kind::Rule,
        to: "rule",
        table: "setting_rules e",
        source: "e.id",
        target: "e.supersedes_rule_id",
        forward: "继承来源",
        back: "下层规则",
        detail: "e.inheritance_mode",
        condition: "1",
    },
    Edge {
        from: Kind::Rule,
        to: "rule",
        table: "rule_conflicts e",
        source: "e.source_rule_id",
        target: "e.target_rule_id",
        forward: "登记的冲突",
        back: "登记的冲突",
        detail: "e.resolution_status||' · '||e.evidence_json",
        condition: "1",
    },
    Edge {
        from: Kind::Entity,
        to: "entity",
        table: "lore_relations e",
        source: "e.source_entity_id",
        target: "e.target_entity_id",
        forward: "指向设定",
        back: "来自设定",
        detail: "e.relation_type||' · '||e.description",
        condition: "e.status='active'",
    },
    Edge {
        from: Kind::Entity,
        to: "event",
        table: "lore_story_event_usages e",
        source: "e.lore_entity_id",
        target: "e.event_id",
        forward: "使用设定的事件",
        back: "事件引用设定",
        detail: "e.usage_role||' · '||e.context_note",
        condition: "1",
    },
    Edge {
        from: Kind::Entity,
        to: "work",
        table: "lore_work_usages e",
        source: "e.lore_entity_id",
        target: "e.work_id",
        forward: "作品引用",
        back: "",
        detail: "e.usage_role||' · '||e.context_note",
        condition: "1",
    },
    Edge {
        from: Kind::Entity,
        to: "storyNode",
        table: "lore_story_node_usages e",
        source: "e.lore_entity_id",
        target: "e.node_id",
        forward: "呈现节点引用",
        back: "",
        detail: "e.usage_role||' · '||e.context_note",
        condition: "1",
    },
    Edge {
        from: Kind::Entity,
        to: "document",
        table: "lore_document_usages e",
        source: "e.lore_entity_id",
        target: "e.document_id",
        forward: "文档引用",
        back: "",
        detail: "e.usage_role||' · '||e.context_note",
        condition: "1",
    },
    Edge {
        from: Kind::Entity,
        to: "character",
        table: "lore_character_usages e",
        source: "e.lore_entity_id",
        target: "e.character_id",
        forward: "人物引用",
        back: "",
        detail: "e.usage_role||' · '||e.context_note",
        condition: "1",
    },
    Edge {
        from: Kind::Event,
        to: "world",
        table: "event_times e JOIN timelines t ON t.id=e.timeline_id AND t.project_id=e.project_id",
        source: "e.event_id",
        target: "t.world_id",
        forward: "事件实际时位",
        back: "世界内的实际事件",
        detail: "t.name||' · '||e.time_precision||' '||e.local_time_label",
        condition: "e.deleted_at IS NULL AND t.deleted_at IS NULL AND t.status<>'archived'",
    },
    Edge {
        from: Kind::Event,
        to: "work",
        table: "event_work_links e",
        source: "e.event_id",
        target: "e.work_id",
        forward: "作品使用",
        back: "",
        detail: "e.usage_role||' · '||e.adaptation_note",
        condition: "e.status='active'",
    },
    Edge {
        from: Kind::Event,
        to: "storyNode",
        table: "event_presentations e JOIN event_work_links u ON u.id=e.event_work_link_id AND u.project_id=e.project_id AND u.event_id=e.event_id AND u.work_id=e.work_id",
        source: "e.event_id",
        target: "e.node_id",
        forward: "呈现节点",
        back: "",
        detail: "e.presentation_type||' · 揭示次序 '||e.reveal_order",
        condition: "e.deleted_at IS NULL AND u.status='active'",
    },
    Edge {
        from: Kind::Event,
        to: "event",
        table: "event_relations e",
        source: "e.source_event_id",
        target: "e.target_event_id",
        forward: "指向事件",
        back: "来自事件",
        detail: "e.relation_type||' · '||e.description",
        condition: "e.deleted_at IS NULL",
    },
];

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Self::World => "world",
            Self::Rule => "rule",
            Self::Entity => "entity",
            Self::Event => "event",
            Self::Proposal => "proposal",
        }
    }
}
fn target_sql(kind: &str) -> String {
    let internal = match kind {
        "world" => Some(Kind::World),
        "rule" => Some(Kind::Rule),
        "entity" => Some(Kind::Entity),
        "event" => Some(Kind::Event),
        "proposal" => Some(Kind::Proposal),
        _ => None,
    };
    if let Some(k) = internal {
        let (table, title, archived) = k.directory();
        return format!(
            "SELECT id,{title} AS title,({archived}) AS archived,NULL AS work_id FROM {table} WHERE project_id=?1"
        );
    }
    match kind {
        "work"=>"SELECT id,name AS title,(archived_at IS NOT NULL OR deleted_at IS NOT NULL) AS archived,id AS work_id FROM works WHERE project_id=?1",
        "character"=>"SELECT id,name AS title,(status='archived' OR deleted_at IS NOT NULL) AS archived,NULL AS work_id FROM characters WHERE project_id=?1",
        "document"=>"SELECT d.id,d.title,(d.deleted_at IS NOT NULL OR d.status='archived' OR w.archived_at IS NOT NULL OR w.deleted_at IS NOT NULL) AS archived,w.id AS work_id FROM documents d JOIN works w ON w.id=d.work_id WHERE w.project_id=?1",
        "storyNode"=>"SELECT d.id,d.title,(d.deleted_at IS NOT NULL OR d.status='archived' OR w.archived_at IS NOT NULL OR w.deleted_at IS NOT NULL) AS archived,w.id AS work_id FROM story_nodes d JOIN works w ON w.id=d.work_id WHERE w.project_id=?1",
        _=>unreachable!(),
    }.into()
}

pub(super) fn load(
    db: &Connection,
    project: &str,
    kind: Kind,
    id: &str,
) -> Result<Vec<Link>, String> {
    let mut links = vec![];
    for e in EDGES {
        for (applies, source, target, to, label) in [
            (kind == e.from, e.source, e.target, e.to, e.forward),
            (kind.key() == e.to, e.target, e.source, e.from.key(), e.back),
        ] {
            if !applies {
                continue;
            }
            let work_scope = if matches!(to, "document" | "storyNode") {
                "AND dest.work_id=e.work_id"
            } else {
                ""
            };
            let sql = format!(
                "SELECT e.id,dest.id,{},dest.title,dest.archived,dest.work_id FROM {}
                JOIN ({}) dest ON dest.id={target} {work_scope}
                WHERE e.project_id=?1 AND {source}=?2 AND ({}) ORDER BY e.id",
                e.detail,
                e.table,
                target_sql(to),
                e.condition
            );
            links.extend(rows(db, &sql, (project, id), |r| {
                Ok(Link {
                    source_id: r.get(0)?,
                    target_id: r.get(1)?,
                    detail: r.get(2)?,
                    title: r.get(3)?,
                    archived: r.get(4)?,
                    work_id: r.get(5)?,
                    label: label.into(),
                    target_kind: to.into(),
                })
            })?);
        }
    }
    Ok(links)
}
