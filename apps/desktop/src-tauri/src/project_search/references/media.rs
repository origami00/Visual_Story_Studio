use super::{Edge, Key, Kind, Record, primary, query};
use Kind::{AssetVersion, BoardCard, Character, LoreEntity, MapMarker, StoryEvent, StoryNode};
use rusqlite::Connection;

struct Link {
    owner: Kind,
    target: Kind,
    table: &'static str,
    target_column: &'static str,
    forward: &'static str,
    reverse: &'static str,
}
const LINKS: &[Link] = &[
    Link {
        owner: MapMarker,
        target: StoryNode,
        table: "image_marker_story_node_links",
        target_column: "node_id",
        forward: "标记引用节点",
        reverse: "节点关联地图标记",
    },
    Link {
        owner: MapMarker,
        target: StoryEvent,
        table: "image_marker_story_event_links",
        target_column: "event_id",
        forward: "标记引用事件",
        reverse: "事件关联地图标记",
    },
    Link {
        owner: MapMarker,
        target: Character,
        table: "image_marker_character_links",
        target_column: "character_id",
        forward: "标记引用人物",
        reverse: "人物关联地图标记",
    },
    Link {
        owner: AssetVersion,
        target: StoryNode,
        table: "asset_story_node_links",
        target_column: "node_id",
        forward: "固定素材引用节点",
        reverse: "节点关联固定素材",
    },
    Link {
        owner: AssetVersion,
        target: StoryEvent,
        table: "asset_story_event_links",
        target_column: "event_id",
        forward: "固定素材引用事件",
        reverse: "事件关联固定素材",
    },
    Link {
        owner: AssetVersion,
        target: Character,
        table: "asset_character_links",
        target_column: "character_id",
        forward: "固定素材引用人物",
        reverse: "人物关联固定素材",
    },
    Link {
        owner: AssetVersion,
        target: LoreEntity,
        table: "asset_lore_entity_links",
        target_column: "lore_entity_id",
        forward: "固定素材引用设定",
        reverse: "设定关联固定素材",
    },
    Link {
        owner: AssetVersion,
        target: BoardCard,
        table: "asset_board_item_links",
        target_column: "board_item_id",
        forward: "固定素材引用故事板卡片",
        reverse: "卡片登记的固定素材",
    },
];

pub(super) fn read(
    db: &Connection,
    project: &str,
    key: &Key,
    source: &Record,
    edges: &mut Vec<Edge>,
) -> Result<bool, String> {
    if key.occurrence.is_some()
        || !matches!(
            key.kind,
            MapMarker | AssetVersion | BoardCard | StoryNode | StoryEvent | Character | LoreEntity
        )
    {
        return Ok(false);
    }
    let caps = crate::project_search::media::registrations(db)?;
    let marker = caps.marker;
    if !caps.asset {
        return Ok(false);
    }
    for link in LINKS {
        if link.owner == MapMarker && !marker {
            continue;
        }
        let owner = if link.owner == MapMarker {
            "marker_id"
        } else {
            "version_id"
        };
        let (from, to, kind, label) = if key.kind == link.owner {
            (owner, link.target_column, link.target, link.forward)
        } else if key.kind == link.target {
            (link.target_column, owner, link.owner, link.reverse)
        } else {
            continue;
        };
        let sql=format!("SELECT u.id,u.{to},'登记目标第 '||u.target_revision||' 版 · '||u.usage_role,NULL
             FROM {} u WHERE u.{from}=?2 AND u.project_id=?1 AND u.deleted_at IS NULL ORDER BY u.id LIMIT 101",link.table);
        query(db, project, &key.id, &sql, kind, label, edges)?;
    }
    match key.kind {
        MapMarker => query(
            db,
            project,
            &key.id,
            "SELECT m.id,p.asset_version_id,p.name,NULL FROM image_map_markers m JOIN image_maps p ON p.id=m.map_id AND p.project_id=m.project_id WHERE m.project_id=?1 AND m.id=?2 AND m.archived_at IS NULL",
            AssetVersion,
            "标记所在地图的固定底图",
            edges,
        )?,
        AssetVersion if marker => query(
            db,
            project,
            &key.id,
            "SELECT m.id,m.id,p.name,NULL FROM asset_library_versions v JOIN image_maps p ON p.asset_id=v.asset_id AND p.project_id=v.project_id AND p.asset_version_id=v.id JOIN image_map_layers l ON l.map_id=p.id AND l.project_id=p.project_id AND l.visible=1 JOIN image_map_markers m ON m.layer_id=l.id AND m.map_id=p.id AND m.project_id=p.project_id AND m.archived_at IS NULL WHERE v.project_id=?1 AND v.id=?2 ORDER BY p.id,l.sort_order,m.id LIMIT 101",
            MapMarker,
            "使用此底图的地图标记",
            edges,
        )?,
        BoardCard => query(
            db,
            project,
            &key.id,
            "SELECT c.id,c.asset_version_id,b.title,NULL FROM board_items c JOIN visual_boards b ON b.id=c.board_id AND b.project_id=c.project_id WHERE c.id=?2 AND c.project_id=?1 AND c.deleted_at IS NULL AND b.status='active' AND c.asset_version_id IS NOT NULL",
            AssetVersion,
            "卡片固定主图",
            edges,
        )?,
        _ => {}
    }
    if key.kind == BoardCard {
        query(
            db,
            project,
            &key.id,
            "SELECT c.id,c.node_id,b.title,NULL FROM board_items c JOIN visual_boards b ON b.id=c.board_id AND b.project_id=c.project_id WHERE c.id=?2 AND c.project_id=?1 AND c.deleted_at IS NULL AND b.status='active' AND c.node_id IS NOT NULL",
            StoryNode,
            "卡片固定故事节点",
            edges,
        )?;
    }
    if matches!(key.kind, AssetVersion | StoryNode) {
        return primary::read(
            db,
            project,
            key,
            source,
            if key.kind == AssetVersion {
                caps.indexed_asset
            } else {
                caps.indexed_node
            },
            edges,
        );
    }
    Ok(false)
}
