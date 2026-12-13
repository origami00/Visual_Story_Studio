//! Only stored temporal, branching and cross-World transfer facts. A calendar
//! label or similar title never creates an ordering or a relationship.
use super::*;
pub(super) fn read(
    db: &Connection,
    project: &str,
    key: &Key,
    edges: &mut Vec<Edge>,
) -> Result<(), String> {
    let mut add =
        |sql: &str, kind: Kind, label: &str| query(db, project, &key.id, sql, kind, label, edges);
    match key.kind {
        Kind::StoryEvent => {
            add(
                "SELECT r.id,CASE WHEN r.source_event_id=?2 THEN r.target_event_id ELSE r.source_event_id END,(CASE WHEN r.source_event_id=?2 THEN '出向 ' ELSE '入向 ' END)||r.relation_type||' · '||r.description,NULL FROM time_relations r LEFT JOIN timelines t ON t.id=r.timeline_id AND t.project_id=r.project_id LEFT JOIN worlds w ON w.id=t.world_id AND w.project_id=t.project_id WHERE r.project_id=?1 AND (r.source_event_id=?2 OR r.target_event_id=?2) AND r.deleted_at IS NULL AND (r.timeline_id IS NULL OR (t.deleted_at IS NULL AND t.status<>'archived' AND w.deleted_at IS NULL AND w.status<>'archived')) ORDER BY r.id LIMIT 101",
                Kind::StoryEvent,
                "明确时间关系",
            )?;
            add(
                "SELECT id,target_timeline_id,transfer_type||' · '||description,NULL FROM timeline_transfers WHERE project_id=?1 AND trigger_event_id=?2 AND deleted_at IS NULL AND status<>'archived' ORDER BY id LIMIT 101",
                Kind::Timeline,
                "事件触发跨世界转移",
            )?;
            for endpoint in ["source_character_id", "target_character_id"] {
                add(
                    &format!(
                        "SELECT id,{endpoint},relation_type||' · '||description,NULL FROM character_relations WHERE project_id=?1 AND valid_from_event_id=?2 ORDER BY id LIMIT 101"
                    ),
                    Kind::Character,
                    "人物关系开始事件",
                )?;
                add(
                    &format!(
                        "SELECT id,{endpoint},relation_type||' · '||description,NULL FROM character_relations WHERE project_id=?1 AND valid_to_event_id=?2 ORDER BY id LIMIT 101"
                    ),
                    Kind::Character,
                    "人物关系结束事件",
                )?;
            }
        }
        Kind::Character => {
            add(
                "SELECT id,valid_from_event_id,relation_type||' · '||description,NULL FROM character_relations WHERE project_id=?1 AND (source_character_id=?2 OR target_character_id=?2) AND valid_from_event_id IS NOT NULL ORDER BY id LIMIT 101",
                Kind::StoryEvent,
                "关系开始的明确事件",
            )?;
            add(
                "SELECT id,valid_to_event_id,relation_type||' · '||description,NULL FROM character_relations WHERE project_id=?1 AND (source_character_id=?2 OR target_character_id=?2) AND valid_to_event_id IS NOT NULL ORDER BY id LIMIT 101",
                Kind::StoryEvent,
                "关系结束的明确事件",
            )?;
        }
        Kind::Timeline => {
            add(
                "SELECT id,branch_event_id,description,NULL FROM timelines WHERE project_id=?1 AND id=?2 AND branch_event_id IS NOT NULL",
                Kind::StoryEvent,
                "时间线分支事件",
            )?;
            add(
                "SELECT id,trigger_event_id,transfer_type||' · '||description,NULL FROM timeline_transfers WHERE project_id=?1 AND (source_timeline_id=?2 OR target_timeline_id=?2) AND deleted_at IS NULL AND status<>'archived' ORDER BY id LIMIT 101",
                Kind::StoryEvent,
                "跨世界转移触发事件",
            )?;
        }
        Kind::World => {
            add(
                "SELECT id,parent_world_id,name,NULL FROM worlds WHERE project_id=?1 AND id=?2 AND parent_world_id IS NOT NULL",
                Kind::World,
                "父世界",
            )?;
            add(
                "SELECT id,CASE WHEN source_world_id=?2 THEN target_world_id ELSE source_world_id END,(CASE WHEN source_world_id=?2 THEN '出向 ' ELSE '入向 ' END)||transfer_type||' · '||description,NULL FROM timeline_transfers WHERE project_id=?1 AND (source_world_id=?2 OR target_world_id=?2) AND deleted_at IS NULL AND status<>'archived' ORDER BY id LIMIT 101",
                Kind::World,
                "明确跨世界转移",
            )?;
        }
        _ => {}
    }
    Ok(())
}
/// A retained relationship must not expose an archived canonical endpoint as an
/// active semantic bridge. The reader still preserves the stored facts intact.
pub(super) fn active_edges(sql: &str) -> String {
    let transfer = "EXISTS(SELECT 1 FROM timelines sa JOIN worlds sw ON sw.id=sa.world_id AND sw.project_id=sa.project_id JOIN timelines ta ON ta.id=transfer.target_timeline_id AND ta.project_id=sa.project_id JOIN worlds tw ON tw.id=ta.world_id AND tw.project_id=ta.project_id JOIN story_events ev ON ev.id=transfer.trigger_event_id AND ev.project_id=sa.project_id WHERE sa.id=transfer.source_timeline_id AND sa.project_id=transfer.project_id AND sa.deleted_at IS NULL AND sa.status<>'archived' AND sw.deleted_at IS NULL AND sw.status<>'archived' AND ta.deleted_at IS NULL AND ta.status<>'archived' AND tw.deleted_at IS NULL AND tw.status<>'archived' AND ev.deleted_at IS NULL AND ev.status<>'archived')";
    let characters = "EXISTS(SELECT 1 FROM characters ca JOIN characters cb ON cb.id=relation.target_character_id AND cb.project_id=ca.project_id WHERE ca.id=relation.source_character_id AND ca.project_id=relation.project_id AND ca.deleted_at IS NULL AND ca.status<>'archived' AND cb.deleted_at IS NULL AND cb.status<>'archived')";
    sql.replace(
        "FROM timeline_transfers WHERE",
        &format!("FROM timeline_transfers AS transfer WHERE {transfer} AND"),
    )
    .replace(
        "FROM character_relations WHERE",
        &format!("FROM character_relations AS relation WHERE {characters} AND"),
    )
}
