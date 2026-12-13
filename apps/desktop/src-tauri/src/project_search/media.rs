//! Public authored labels and explicit registrations. File names, filesystem
//! locations, geometry payloads, previews, instructions and bytes are not selected.
use super::{
    providers::{Payload, Spec, wrap},
    *,
};

pub(super) fn registrations(db: &Connection) -> Result<(bool, bool), String> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='asset_board_item_links'),
        EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='image_marker_character_links')",[],|r|Ok((r.get(0)?,r.get(1)?))).map_err(sql_error)
}
pub(super) fn specs() -> &'static [Spec] {
    static SPECS: std::sync::OnceLock<Vec<Spec>> = std::sync::OnceLock::new();
    SPECS.get_or_init(||{
        let marker_work=work_links("image_marker","marker_id","m.id");
        let asset_work=work_links("asset","version_id","v.id");
        let marker=wrap(Kind::MapMarker,format!(
            "SELECT json_object('id',m.id,'title',m.name,'revision',m.revision,
             'context',json_object('mapId',p.id,'layerId',l.id,'worldId',p.world_id,'assetId',p.asset_id,'assetVersionId',p.asset_version_id),
             'fields',json_object('title',m.name,'description',CASE WHEN octet_length(m.note)<=8388608 THEN m.note END),
             'evidence',json_object('mapRevision',p.revision,'layerRevision',l.revision)),NULL
             FROM image_maps p JOIN image_map_layers l ON l.map_id=p.id AND l.project_id=p.project_id AND l.visible=1
             JOIN image_map_markers m ON m.layer_id=l.id AND m.map_id=p.id AND m.project_id=p.project_id
             WHERE p.project_id=?1 AND m.archived_at IS NULL
             AND (p.world_id IS NULL OR EXISTS(SELECT 1 FROM worlds w WHERE w.id=p.world_id AND w.project_id=p.project_id AND w.deleted_at IS NULL AND w.status<>'archived')) AND (?4 IS NULL OR m.id=?4) AND ?5 IS NULL
             AND (?2 IS NULL OR {marker_work}) AND (?3 IS NULL OR p.world_id=?3) ORDER BY m.id"),Payload::None);
        let asset=wrap(Kind::AssetVersion,format!(
            "SELECT json_object('id',v.id,'title',i.title,'revision',v.version_no,
             'context',json_object('assetId',i.asset_id,'assetVersionId',v.id),
             'fields',json_object('title',i.title,'description',CASE WHEN octet_length(i.description)<=8388608 THEN i.description END),
             'evidence',json_object('itemUpdated',i.updated_at,'fingerprint',f.hash,'availability',f.availability_status)),NULL
             FROM asset_library_items i JOIN asset_library_versions v ON v.asset_id=i.asset_id AND v.project_id=i.project_id
             JOIN assets a ON a.id=i.asset_id AND a.project_id=i.project_id AND a.deleted_at IS NULL
             JOIN assets f ON f.id=v.file_asset_id AND f.project_id=v.project_id AND f.deleted_at IS NULL
             WHERE i.project_id=?1 AND (?4 IS NULL OR v.id=?4) AND ?5 IS NULL
             AND (?2 IS NULL OR {asset_work}
               OR EXISTS(SELECT 1 FROM asset_work_links u WHERE u.asset_id=i.asset_id AND u.project_id=?1 AND u.work_id=?2 AND u.deleted_at IS NULL)
               OR EXISTS(SELECT 1 FROM asset_document_links u JOIN documents d ON d.id=u.document_id AND d.work_id=u.work_id WHERE u.asset_id=i.asset_id AND u.project_id=?1 AND u.work_id=?2 AND u.deleted_at IS NULL AND d.status<>'archived' AND d.deleted_at IS NULL)
               OR EXISTS(SELECT 1 FROM asset_board_item_links u JOIN visual_boards b ON b.id=u.board_id AND b.project_id=u.project_id AND b.status='active' JOIN board_items c ON c.id=u.board_item_id AND c.board_id=b.id AND c.deleted_at IS NULL WHERE u.version_id=v.id AND u.project_id=?1 AND b.work_id=?2 AND u.deleted_at IS NULL))
             AND (?3 IS NULL OR EXISTS(SELECT 1 FROM image_maps p WHERE p.asset_id=i.asset_id AND p.project_id=?1 AND p.asset_version_id=v.id AND p.world_id=?3)
               OR EXISTS(SELECT 1 FROM asset_lore_entity_links u JOIN lore_entities e ON e.id=u.lore_entity_id AND e.project_id=u.project_id WHERE u.version_id=v.id AND u.project_id=?1 AND u.deleted_at IS NULL AND e.world_id=?3 AND e.deleted_at IS NULL AND e.status<>'archived'))
             ORDER BY i.asset_id,v.version_no"),Payload::None);
        let display=|key:&str|format!("CASE WHEN octet_length(c.display_json)<=8388608 THEN json_extract(c.display_json,'$.{key}') END");
        let title=display("title");let description=display("description");
        let card=wrap(Kind::BoardCard,format!(
            "SELECT json_object('id',c.id,'title',{title},'revision',b.revision,'context',json_object('boardId',b.id,'workId',b.work_id,'assetId',c.asset_id,'assetVersionId',c.asset_version_id,'nodeId',c.node_id),
             'fields',json_object('title',{title},'description',{description}),'evidence',json_object('boardTitle',b.title)),NULL
             FROM visual_boards b JOIN board_items c ON c.board_id=b.id AND c.project_id=b.project_id
             WHERE b.project_id=?1 AND b.status='active' AND c.deleted_at IS NULL
             AND (b.work_id IS NULL OR EXISTS(SELECT 1 FROM works w WHERE w.id=b.work_id AND w.project_id=?1 AND w.archived_at IS NULL AND w.deleted_at IS NULL))
             AND (?4 IS NULL OR c.id=?4) AND ?5 IS NULL AND (?2 IS NULL OR b.work_id=?2)
             AND (?3 IS NULL OR EXISTS(SELECT 1 FROM lore_story_node_usages u JOIN lore_entities e ON e.id=u.lore_entity_id AND e.project_id=u.project_id JOIN story_nodes n ON n.id=u.node_id AND n.work_id=b.work_id WHERE u.project_id=?1 AND u.node_id=c.node_id AND n.deleted_at IS NULL AND n.status<>'archived' AND e.world_id=?3 AND e.deleted_at IS NULL AND e.status<>'archived')) ORDER BY b.id,c.z_index"),Payload::None);
        vec![marker,asset,card]
    })
}

fn work_links(prefix: &str, column: &str, owner: &str) -> String {
    format!("EXISTS(SELECT 1 FROM {prefix}_story_node_links u JOIN story_nodes n ON n.id=u.node_id AND n.work_id=u.work_id WHERE u.{column}={owner} AND u.project_id=?1 AND u.work_id=?2 AND u.deleted_at IS NULL AND n.deleted_at IS NULL AND n.status<>'archived')
        OR EXISTS(SELECT 1 FROM {prefix}_story_event_links u JOIN story_events e ON e.id=u.event_id AND e.project_id=u.project_id JOIN event_work_links w ON w.event_id=e.id AND w.project_id=e.project_id WHERE u.{column}={owner} AND u.project_id=?1 AND w.work_id=?2 AND w.status='active' AND u.deleted_at IS NULL AND e.deleted_at IS NULL AND e.status<>'archived')
        OR EXISTS(SELECT 1 FROM {prefix}_character_links u JOIN characters c ON c.id=u.character_id AND c.project_id=u.project_id JOIN character_work_links w ON w.character_id=c.id AND w.project_id=c.project_id WHERE u.{column}={owner} AND u.project_id=?1 AND w.work_id=?2 AND w.status='active' AND u.deleted_at IS NULL AND c.deleted_at IS NULL AND c.status<>'archived')")
}
