//! Typed relationship traversal over existing canonical links. Every destination
//! is loaded through the same active-target reader before it can be followed.
use super::*;
mod media;
pub(super) mod primary;
mod time;
mod works;
use rusqlite::{Connection, params};
use std::collections::HashSet;
const LIMIT: usize = 100;
struct Edge {
    work_relation: Option<WorkRelationEvidence>,
    id: String,
    key: Key,
    relation: String,
    context: String,
}
fn read_context(row: &rusqlite::Row, column: usize) -> Result<String, String> {
    Ok(match row.get_ref(column).map_err(sql_error)? {
        rusqlite::types::ValueRef::Null => String::new(),
        rusqlite::types::ValueRef::Text(bytes) if bytes.len() <= 64 * 1024 => {
            std::str::from_utf8(bytes).map_err(|_| INVALID)?.to_owned()
        }
        _ => return Err("SEARCH_REFERENCE_LIMIT".into()),
    })
}

fn query(
    db: &Connection,
    project: &str,
    id: &str,
    sql: &str,
    kind: Kind,
    relation: &str,
    edges: &mut Vec<Edge>,
) -> Result<(), String> {
    let sql = time::active_edges(sql);
    let mut q = db.prepare_cached(&sql).map_err(sql_error)?;
    let mut rows = q.query(params![project, id]).map_err(sql_error)?;
    while let Some(row) = rows.next().map_err(sql_error)? {
        if edges.len() > LIMIT * 3 {
            break;
        }
        let context = read_context(row, 2)?;
        edges.push(Edge {
            work_relation: None,
            id: row.get(0).map_err(sql_error)?,
            key: Key {
                kind,
                id: row.get(1).map_err(sql_error)?,
                occurrence: row.get(3).map_err(sql_error)?,
            },
            relation: relation.into(),
            context,
        });
    }
    Ok(())
}
pub(super) fn read(
    db: &Connection,
    project: &str,
    key: &Key,
) -> Result<(Vec<Reference>, bool), String> {
    let mut bytes = 0;
    read_budget(db, project, key, &mut bytes)
}
pub(super) fn read_budget(
    db: &Connection,
    project: &str,
    key: &Key,
    bytes: &mut usize,
) -> Result<(Vec<Reference>, bool), String> {
    let source = records::get(db, project, key)?;
    let mut edges = vec![];
    if key.kind == Kind::Work && works::read(db, project, &key.id, &mut edges, bytes)? {
        return Ok((Vec::new(), true));
    }
    let first_media = edges.len();
    let primary_limited = media::read(db, project, key, &source, &mut edges)?;
    *bytes += edges[first_media..]
        .iter()
        .map(|e| e.context.len() + e.id.len() + e.key.id.len())
        .sum::<usize>();
    if *bytes >= MAX_BYTES {
        return Ok((Vec::new(), true));
    }
    let mut add = |sql: &str, kind: Kind, label: &str| {
        query(db, project, &key.id, sql, kind, label, &mut edges)
    };
    match key.kind {
        Kind::MapMarker | Kind::AssetVersion | Kind::BoardCard => {}
        Kind::Work => {
            add(
                "SELECT d.id,d.id,d.title,NULL FROM documents d JOIN works w ON w.id=d.work_id WHERE w.project_id=?1 AND w.id=?2 AND d.deleted_at IS NULL ORDER BY d.id LIMIT 101",
                Kind::Document,
                "作品文档",
            )?;
            add(
                "SELECT id,id,title,NULL FROM story_nodes WHERE work_id=?2 AND deleted_at IS NULL AND EXISTS(SELECT 1 FROM works WHERE id=work_id AND project_id=?1) ORDER BY id LIMIT 101",
                Kind::StoryNode,
                "故事骨架",
            )?;
            add(
                "SELECT id,event_id,adaptation_note,NULL FROM event_work_links WHERE project_id=?1 AND work_id=?2 AND status='active' ORDER BY id LIMIT 101",
                Kind::StoryEvent,
                "作品使用事件",
            )?;
            add(
                "SELECT id,character_id,role_description,id FROM character_work_links WHERE project_id=?1 AND work_id=?2 AND status='active' ORDER BY id LIMIT 101",
                Kind::Character,
                "作品人物",
            )?;
            add(
                "SELECT id,lore_entity_id,context_note,NULL FROM lore_work_usages WHERE project_id=?1 AND work_id=?2 ORDER BY id LIMIT 101",
                Kind::LoreEntity,
                "作品引用设定",
            )?;
        }
        Kind::Document => {
            add(
                "SELECT l.id,l.node_id,n.title,NULL FROM document_node_links l JOIN documents d ON d.id=l.document_id JOIN works w ON w.id=d.work_id JOIN story_nodes n ON n.id=l.node_id AND n.work_id=w.id WHERE w.project_id=?1 AND d.id=?2 ORDER BY l.id LIMIT 101",
                Kind::StoryNode,
                "文档关联节点",
            )?;
            add(
                "SELECT u.id,u.lore_entity_id,u.context_note,NULL FROM lore_document_usages u WHERE u.project_id=?1 AND u.document_id=?2 ORDER BY u.id LIMIT 101",
                Kind::LoreEntity,
                "文档引用设定",
            )?;
            add(
                "SELECT i.id,i.id,coalesce(s.title,d.title),NULL FROM document_items i JOIN documents d ON d.id=i.document_id JOIN works w ON w.id=d.work_id LEFT JOIN document_sections s ON s.id=i.section_id WHERE w.project_id=?1 AND d.id=?2 ORDER BY i.id LIMIT 101",
                Kind::Text,
                "文档正文呈现",
            )?;
            if providers::comments(db)? {
                add(
                    "SELECT id,id,body,NULL FROM comments WHERE project_id=?1 AND target_entity_type='document' AND target_entity_id=?2 AND status<>'dismissed' ORDER BY id LIMIT 101",
                    Kind::Comment,
                    "文档书签与批注",
                )?;
            }
        }
        Kind::Text => {
            add(
                "SELECT d.id,d.id,d.title,NULL FROM document_items i JOIN documents d ON d.id=i.document_id JOIN works w ON w.id=d.work_id WHERE w.project_id=?1 AND i.id=?2",
                Kind::Document,
                "所在文档",
            )?;
            add(
                "SELECT l.id,l.node_id,n.title,NULL FROM document_items i JOIN document_node_links l ON l.id=i.document_node_link_id JOIN story_nodes n ON n.id=l.node_id JOIN works w ON w.id=n.work_id WHERE w.project_id=?1 AND i.id=?2",
                Kind::StoryNode,
                "正文关联节点",
            )?;
            add(
                "SELECT v.id,v.id,v.name,vi.id FROM document_items i JOIN content_variant_items vi ON vi.id=i.content_variant_item_id JOIN content_variants v ON v.id=vi.variant_id JOIN story_nodes n ON n.id=v.node_id JOIN works w ON w.id=n.work_id WHERE w.project_id=?1 AND i.id=?2",
                Kind::ContentVariant,
                "正文来源变体",
            )?;
            add(
                "SELECT other.id,other.id,d.title,NULL FROM document_items i LEFT JOIN content_variant_items vi ON vi.id=i.content_variant_item_id JOIN document_items other ON other.id<>i.id LEFT JOIN content_variant_items ov ON ov.id=other.content_variant_item_id JOIN documents d ON d.id=other.document_id JOIN works w ON w.id=d.work_id WHERE i.id=?2 AND w.project_id=?1 AND coalesce(other.standalone_content_block_id,ov.content_block_id)=coalesce(i.standalone_content_block_id,vi.content_block_id) ORDER BY other.id LIMIT 101",
                Kind::Text,
                "相同内容的其他呈现",
            )?;
        }
        Kind::Chapter => {
            add(
                "SELECT d.id,d.id,d.title,NULL FROM document_sections s JOIN documents d ON d.id=s.document_id JOIN works w ON w.id=d.work_id WHERE w.project_id=?1 AND s.id=?2",
                Kind::Document,
                "章节所属文档",
            )?;
            add(
                "SELECT i.id,i.id,s.title,NULL FROM document_items i JOIN document_sections s ON s.id=i.section_id JOIN documents d ON d.id=i.document_id JOIN works w ON w.id=d.work_id WHERE w.project_id=?1 AND s.id=?2 ORDER BY i.id LIMIT 101",
                Kind::Text,
                "章节正文",
            )?;
        }
        Kind::StoryNode => {
            add(
                "SELECT n.id,n.parent_id,n.title,NULL FROM story_nodes n JOIN works w ON w.id=n.work_id WHERE w.project_id=?1 AND n.id=?2 AND n.parent_id IS NOT NULL",
                Kind::StoryNode,
                "父节点",
            )?;
            add(
                "SELECT n.id,n.id,n.title,NULL FROM story_nodes n JOIN works w ON w.id=n.work_id WHERE w.project_id=?1 AND n.parent_id=?2 ORDER BY n.id LIMIT 101",
                Kind::StoryNode,
                "子节点",
            )?;
            add(
                "SELECT l.id,l.document_id,d.title,NULL FROM document_node_links l JOIN documents d ON d.id=l.document_id JOIN works w ON w.id=d.work_id WHERE w.project_id=?1 AND l.node_id=?2 ORDER BY l.id LIMIT 101",
                Kind::Document,
                "关联文档",
            )?;
            add(
                "SELECT v.id,v.id,v.name,i.id FROM content_variants v JOIN story_nodes n ON n.id=v.node_id JOIN works w ON w.id=n.work_id JOIN content_variant_items i ON i.variant_id=v.id WHERE w.project_id=?1 AND v.node_id=?2 ORDER BY v.id,i.id LIMIT 101",
                Kind::ContentVariant,
                "节点正文变体",
            )?;
            add(
                "SELECT u.id,u.lore_entity_id,u.context_note,NULL FROM lore_story_node_usages u WHERE u.project_id=?1 AND u.node_id=?2 ORDER BY u.id LIMIT 101",
                Kind::LoreEntity,
                "节点引用设定",
            )?;
            add(
                "SELECT r.id,CASE WHEN r.source_node_id=?2 THEN r.target_node_id ELSE r.source_node_id END,(CASE WHEN r.source_node_id=?2 THEN '出向 ' ELSE '入向 ' END)||r.relation_type||' · '||r.description,NULL FROM story_node_relations r JOIN story_nodes n ON n.id=r.source_node_id JOIN works w ON w.id=n.work_id WHERE w.project_id=?1 AND (r.source_node_id=?2 OR r.target_node_id=?2) AND r.deleted_at IS NULL ORDER BY r.id LIMIT 101",
                Kind::StoryNode,
                "节点关系",
            )?;
        }
        Kind::StoryEvent => {
            add(
                "SELECT id,CASE WHEN source_event_id=?2 THEN target_event_id ELSE source_event_id END,(CASE WHEN source_event_id=?2 THEN '出向 ' ELSE '入向 ' END)||relation_type||' · '||description,NULL FROM event_relations WHERE project_id=?1 AND (source_event_id=?2 OR target_event_id=?2) AND deleted_at IS NULL ORDER BY id LIMIT 101",
                Kind::StoryEvent,
                "事件关系",
            )?;
            add(
                "SELECT id,work_id,adaptation_note,NULL FROM event_work_links WHERE project_id=?1 AND event_id=?2 AND status='active' ORDER BY id LIMIT 101",
                Kind::Work,
                "使用此事件的作品",
            )?;
            add(
                "SELECT id,timeline_id,local_time_label,NULL FROM event_times WHERE project_id=?1 AND event_id=?2 AND deleted_at IS NULL ORDER BY id LIMIT 101",
                Kind::Timeline,
                "事件所在时间线",
            )?;
            add(
                "SELECT id,lore_entity_id,context_note,NULL FROM lore_story_event_usages WHERE project_id=?1 AND event_id=?2 ORDER BY id LIMIT 101",
                Kind::LoreEntity,
                "事件引用设定",
            )?;
        }
        Kind::Character => {
            add(
                "SELECT u.id,u.character_id,coalesce(u.display_name,''),u.id FROM character_work_links u WHERE u.project_id=?1 AND u.character_id=?2 AND u.status='active' ORDER BY u.id LIMIT 101",
                Kind::Character,
                "作品内人物表现",
            )?;
            add(
                "SELECT id,work_id,role_description,NULL FROM character_work_links WHERE project_id=?1 AND character_id=?2 AND status='active' ORDER BY id LIMIT 101",
                Kind::Work,
                "人物使用作品",
            )?;
            add(
                "SELECT id,CASE WHEN source_character_id=?2 THEN target_character_id ELSE source_character_id END,(CASE WHEN source_character_id=?2 THEN '出向 ' ELSE '入向 ' END)||relation_type||' · '||description,NULL FROM character_relations WHERE project_id=?1 AND (source_character_id=?2 OR target_character_id=?2) AND status='active' ORDER BY id LIMIT 101",
                Kind::Character,
                "人物关系",
            )?;
            add(
                "SELECT id,lore_entity_id,context_note,NULL FROM lore_character_usages WHERE project_id=?1 AND character_id=?2 ORDER BY id LIMIT 101",
                Kind::LoreEntity,
                "人物引用设定",
            )?;
        }
        Kind::LoreEntity => {
            add(
                "SELECT id,CASE WHEN source_entity_id=?2 THEN target_entity_id ELSE source_entity_id END,(CASE WHEN source_entity_id=?2 THEN '出向 ' ELSE '入向 ' END)||relation_type||' · '||description,NULL FROM lore_relations WHERE project_id=?1 AND (source_entity_id=?2 OR target_entity_id=?2) AND status='active' ORDER BY id LIMIT 101",
                Kind::LoreEntity,
                "设定关系",
            )?;
            for (table, column, kind, label) in [
                ("lore_work_usages", "work_id", Kind::Work, "设定使用作品"),
                (
                    "lore_story_node_usages",
                    "node_id",
                    Kind::StoryNode,
                    "设定使用节点",
                ),
                (
                    "lore_story_event_usages",
                    "event_id",
                    Kind::StoryEvent,
                    "设定使用事件",
                ),
                (
                    "lore_document_usages",
                    "document_id",
                    Kind::Document,
                    "设定使用文档",
                ),
                (
                    "lore_character_usages",
                    "character_id",
                    Kind::Character,
                    "设定使用人物",
                ),
            ] {
                add(
                    &format!(
                        "SELECT id,{column},context_note,NULL FROM {table} WHERE project_id=?1 AND lore_entity_id=?2 ORDER BY id LIMIT 101"
                    ),
                    kind,
                    label,
                )?;
            }
        }
        Kind::World => {
            add(
                "SELECT id,id,name,NULL FROM worlds WHERE project_id=?1 AND parent_world_id=?2 ORDER BY id LIMIT 101",
                Kind::World,
                "子世界",
            )?;
            add(
                "SELECT id,id,name,NULL FROM timelines WHERE project_id=?1 AND world_id=?2 ORDER BY id LIMIT 101",
                Kind::Timeline,
                "世界时间线",
            )?;
            add(
                "SELECT id,id,name,NULL FROM lore_entities WHERE project_id=?1 AND world_id=?2 ORDER BY id LIMIT 101",
                Kind::LoreEntity,
                "世界设定",
            )?;
            add(
                "SELECT id,id,name,NULL FROM setting_rules WHERE project_id=?1 AND world_id=?2 ORDER BY id LIMIT 101",
                Kind::SettingRule,
                "世界规则",
            )?;
        }
        Kind::Timeline => {
            add(
                "SELECT id,parent_timeline_id,name,NULL FROM timelines WHERE project_id=?1 AND id=?2 AND parent_timeline_id IS NOT NULL",
                Kind::Timeline,
                "父时间线",
            )?;
            add(
                "SELECT id,id,name,NULL FROM timelines WHERE project_id=?1 AND parent_timeline_id=?2 ORDER BY id LIMIT 101",
                Kind::Timeline,
                "子时间线",
            )?;
            add(
                "SELECT id,event_id,local_time_label,NULL FROM event_times WHERE project_id=?1 AND timeline_id=?2 AND deleted_at IS NULL ORDER BY id LIMIT 101",
                Kind::StoryEvent,
                "时间线事件",
            )?;
            add(
                "SELECT id,id,name,NULL FROM setting_rules WHERE project_id=?1 AND timeline_id=?2 ORDER BY id LIMIT 101",
                Kind::SettingRule,
                "时间线规则",
            )?;
            add(
                "SELECT id,CASE WHEN source_timeline_id=?2 THEN target_timeline_id ELSE source_timeline_id END,(CASE WHEN source_timeline_id=?2 THEN '出向 ' ELSE '入向 ' END)||transfer_type||' · '||description,NULL FROM timeline_transfers WHERE project_id=?1 AND (source_timeline_id=?2 OR target_timeline_id=?2) AND deleted_at IS NULL AND status<>'archived' ORDER BY id LIMIT 101",
                Kind::Timeline,
                "跨世界转移",
            )?;
        }
        Kind::SettingRule => {
            add(
                "SELECT id,supersedes_rule_id,description,NULL FROM setting_rules WHERE project_id=?1 AND id=?2 AND supersedes_rule_id IS NOT NULL",
                Kind::SettingRule,
                "继承或覆盖来源",
            )?;
            add(
                "SELECT id,id,description,NULL FROM setting_rules WHERE project_id=?1 AND supersedes_rule_id=?2 ORDER BY id LIMIT 101",
                Kind::SettingRule,
                "后续规则",
            )?;
        }
        Kind::ContentVariant => {
            add(
                "SELECT v.id,v.node_id,v.name,NULL FROM content_variants v JOIN story_nodes n ON n.id=v.node_id JOIN works w ON w.id=n.work_id WHERE w.project_id=?1 AND v.id=?2",
                Kind::StoryNode,
                "正文变体所属节点",
            )?;
            add(
                "SELECT i.id,i.id,d.title,NULL FROM content_variant_items vi JOIN document_items i ON i.content_variant_item_id=vi.id JOIN documents d ON d.id=i.document_id JOIN works w ON w.id=d.work_id WHERE w.project_id=?1 AND vi.variant_id=?2 ORDER BY i.id LIMIT 101",
                Kind::Text,
                "正文变体的文档呈现",
            )?;
            add(
                "SELECT r.id,CASE WHEN r.source_variant_id=?2 THEN r.target_variant_id ELSE r.source_variant_id END,(CASE WHEN r.source_variant_id=?2 THEN '出向 ' ELSE '入向 ' END)||r.relation_type||' · '||coalesce(r.description,''),NULL FROM variant_relations r JOIN content_variants v ON v.id=CASE WHEN r.source_variant_id=?2 THEN r.target_variant_id ELSE r.source_variant_id END JOIN story_nodes n ON n.id=v.node_id JOIN works w ON w.id=n.work_id WHERE w.project_id=?1 AND (r.source_variant_id=?2 OR r.target_variant_id=?2) ORDER BY r.id LIMIT 101",
                Kind::ContentVariant,
                "正文版本谱系",
            )?;
        }
        Kind::Comment => {
            add(
                "SELECT c.id,c.target_entity_id,c.body,NULL FROM comments c JOIN documents d ON d.id=c.target_entity_id JOIN works w ON w.id=d.work_id WHERE c.project_id=?1 AND w.project_id=?1 AND c.id=?2",
                Kind::Document,
                "批注所属文档",
            )?;
            // An orphan keeps its original excerpt but never navigates to a new body.
            add(
                "SELECT a.id,a.document_item_id,json_extract(a.anchor_data_json,'$.quote'),NULL FROM content_anchors a JOIN comments c ON c.id=a.comment_id JOIN document_items i ON i.id=a.document_item_id AND i.document_id=a.document_id AND i.standalone_content_block_id=a.content_block_id WHERE c.project_id=?1 AND c.id=?2 AND a.status='attached'",
                Kind::Text,
                "批注锚点所在正文",
            )?;
        }
    }
    time::read(db, project, key, &mut edges)?;
    if key.kind == Kind::Character && key.occurrence.is_some() {
        edges.push(Edge {
            work_relation: None,
            id: format!("canonical:{}", source.occurrence.as_deref().unwrap_or("")),
            key: Key {
                kind: Kind::Character,
                id: key.id.clone(),
                occurrence: None,
            },
            relation: "共享人物身份".into(),
            context: String::new(),
        });
    }
    if let Some(world) = &source.context.world_id
        && key.kind != Kind::World
    {
        edges.push(Edge {
            work_relation: None,
            id: format!("world:{world}"),
            key: Key {
                kind: Kind::World,
                id: world.clone(),
                occurrence: None,
            },
            relation: "关联世界".into(),
            context: String::new(),
        });
    }
    if let Some(work) = &source.context.work_id
        && key.kind != Kind::Work
    {
        edges.push(Edge {
            work_relation: None,
            id: format!("work:{work}"),
            key: Key {
                kind: Kind::Work,
                id: work.clone(),
                occurrence: None,
            },
            relation: "所属或使用作品".into(),
            context: String::new(),
        });
    }
    let mut seen = HashSet::new();
    let mut result = vec![];
    let mut limited = primary_limited || edges.len() >= 101;
    *bytes += source.fields.values().map(String::len).sum::<usize>();
    let started = Instant::now();
    for edge in edges {
        if *bytes >= MAX_BYTES || started.elapsed() > Duration::from_secs(3) {
            limited = true;
            break;
        }
        if result.len() == LIMIT {
            limited = true;
            break;
        }
        let signature = format!(
            "{}:{}:{}:{}",
            edge.id,
            edge.key.kind.name(),
            edge.key.id,
            edge.key.occurrence.as_deref().unwrap_or("")
        );
        let signature = format!("{signature}:{}:{}", edge.relation, digest(&edge.context));
        if !seen.insert(signature.clone()) {
            continue;
        }
        let record = match records::get(db, project, &edge.key) {
            Ok(r) => r,
            Err(e)
                if matches!(
                    e.as_str(),
                    "SEARCH_RECORD_LIMIT" | "SEARCH_UNSUPPORTED_BLOCK"
                ) =>
            {
                limited = true;
                continue;
            }
            Err(e) if e == MISSING => continue,
            Err(e) => return Err(e),
        };
        *bytes += record.fields.values().map(String::len).sum::<usize>();
        if *bytes > MAX_BYTES {
            limited = true;
            break;
        }
        let mut target = records::target(project, edge.key.kind, &record)?;
        if key.kind == Kind::Comment && edge.key.kind == Kind::Text {
            let Some(selection) = anchor_selection(&source, &record) else {
                limited = true;
                continue;
            };
            target.selection = Some(selection);
        }
        let signature = format!("{signature}:{}:{}", target.revision, target.sha256);
        result.push(Reference {
            work_relation: edge.work_relation,
            media_scoped: key.kind.is_media() || edge.key.kind.is_media(),
            id: digest(signature),
            relation: edge.relation,
            title: record.title.clone(),
            context: edge.context.chars().take(160).collect(),
            target,
        });
    }
    Ok((result, limited))
}

// The frozen annotation reader must not turn a stale/orphaned quote into a
// live body location, even if a malformed external writer left status attached.
fn anchor_selection(comment: &Record, body: &Record) -> Option<Selection> {
    let evidence = comment.evidence.as_ref()?;
    if evidence["status"] != "attached"
        || evidence["item"].as_str()? != body.id
        || evidence["block"].as_str() != body.context.block_id.as_deref()
    {
        return None;
    }
    let anchor = &evidence["anchor"];
    let text = body.fields.get("text")?;
    if anchor["schema"] != 1
        || anchor["block_revision"].as_i64() != body.context.block_revision
        || anchor["body_sha256"] != body.evidence.as_ref()?["rawTextSha256"]
    {
        return None;
    }
    let expected = digest(
        serde_jcs::to_vec(
            &serde_json::json!({"chapter":body.id,"block":body.context.block_id,"anchor":anchor}),
        )
        .ok()?,
    );
    if evidence["fingerprint"].as_str()? != expected {
        return None;
    }
    let start = usize::try_from(anchor["start"].as_u64()?).ok()?;
    let quote = anchor["quote"].as_str()?;
    if quote.is_empty() {
        return None;
    }
    let mut units = 0;
    let mut byte = None;
    for (at, c) in text.char_indices() {
        if units == start {
            byte = Some(at);
            break;
        }
        units += c.len_utf16();
        if units > start {
            return None;
        }
    }
    let byte = byte.or_else(|| (units == start).then_some(text.len()))?;
    let end = byte.checked_add(quote.len())?;
    if text.get(byte..end) != Some(quote) {
        return None;
    }
    let prefix = text[..byte]
        .chars()
        .rev()
        .take(48)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<String>();
    let suffix = text[end..].chars().take(48).collect::<String>();
    if anchor["prefix"].as_str()? != prefix || anchor["suffix"].as_str()? != suffix {
        return None;
    }
    Some(Selection {
        field: "text".into(),
        start,
        end: start + quote.encode_utf16().count(),
        text: quote.into(),
    })
}
