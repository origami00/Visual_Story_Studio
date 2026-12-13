// Explicit projections of business relationships. Never select freeform
// descriptions, paths, asset bytes, state values, or D10 snapshot material.
pub(super) const WORK: &str = "
 SELECT json_object('id',w.id,'title',substr(w.name,1,120),'revision',w.revision,
    'shotListRevision',w.shot_list_revision)
 FROM works w JOIN projects p ON p.id=w.project_id
 WHERE p.id=?1 AND w.id=?2 AND p.deleted_at IS NULL AND w.deleted_at IS NULL AND w.archived_at IS NULL";

pub(super) const NODES: &str = "
 SELECT json_object('id',n.id,'parentId',n.parent_id,'levelId',n.level_id,'title',substr(n.title,1,120),
    'order',n.sort_order,'revision',n.revision)
 FROM story_nodes n JOIN works w ON w.id=n.work_id AND w.structure_template_id=n.template_id
 JOIN structure_templates t ON t.id=n.template_id AND t.project_id=w.project_id AND t.status='active'
    AND t.deleted_at IS NULL
 WHERE w.project_id=?1 AND w.id=?2 AND n.deleted_at IS NULL AND n.status<>'archived'
    AND (?3 IS NULL OR n.id>?3) ORDER BY n.id LIMIT ?4";

pub(super) const NODE: &str = "
 SELECT json_object('id',n.id,'parentId',n.parent_id,'levelId',n.level_id,'title',substr(n.title,1,120),
    'order',n.sort_order,'revision',n.revision)
 FROM story_nodes n JOIN works w ON w.id=n.work_id AND w.structure_template_id=n.template_id
 JOIN structure_templates t ON t.id=n.template_id AND t.project_id=w.project_id AND t.status='active'
    AND t.deleted_at IS NULL
 WHERE w.project_id=?1 AND w.id=?2 AND n.id=?3 AND n.deleted_at IS NULL AND n.status<>'archived'";

pub(super) const DOCUMENT: &str = "
 SELECT json_object('id',d.id,'title',substr(d.title,1,120),'kind',substr(d.document_type,1,64),
    'revision',d.revision,'hasPendingDraft',json(CASE WHEN EXISTS(
      SELECT 1 FROM save_checkpoints c WHERE c.project_id=?1 AND c.environment_id='development'
        AND c.entity_type='document' AND c.entity_id=d.id AND c.status='available'
    ) THEN 'true' ELSE 'false' END))
 FROM documents d JOIN works w ON w.id=d.work_id
 WHERE w.project_id=?1 AND w.id=?2 AND d.id=?3 AND d.deleted_at IS NULL AND d.status<>'archived'";

pub(super) const REVISIONS: &str = "
 SELECT json_object('eventGraph',event_graph_revision,'storyUsage',story_usage_revision,
    'timelineGraph',timeline_graph_revision,'characterArcGraph',character_arc_graph_revision,
    'assetLibrary',asset_library_revision,'boardGraph',board_graph_revision)
 FROM projects WHERE id=?1 AND deleted_at IS NULL";

// All groups run inside one SQLite snapshot and accept the same five bindings.
// Restrict shared canonical facts through a live presentation in the exact node.
pub(super) const SCOPE: &str = "
 WITH variants AS (
   SELECT v.id,v.node_id,v.name,v.variant_type,v.is_primary,v.revision
   FROM content_variants v WHERE v.node_id=?3 AND v.deleted_at IS NULL AND v.status<>'archived'
 ), node_documents AS (
   SELECT d.id,d.title,d.document_type,d.revision,l.id AS link_id,l.content_variant_id,l.display_order
   FROM document_node_links l JOIN documents d ON d.id=l.document_id
   JOIN variants v ON v.id=l.content_variant_id AND v.node_id=l.node_id
   WHERE l.node_id=?3 AND d.work_id=?2 AND d.deleted_at IS NULL AND d.status<>'archived'
      AND (?4 IS NULL OR d.id=?4)
 ), presentations AS (
   SELECT p.id,p.event_id,p.viewpoint_character_id,p.reveal_order,p.presentation_type,p.revision,
     e.title,e.revision AS event_revision
   FROM event_presentations p
   JOIN event_work_links l ON l.id=p.event_work_link_id AND l.project_id=p.project_id
      AND l.work_id=p.work_id AND l.event_id=p.event_id AND l.status='active'
   JOIN story_events e ON e.id=p.event_id AND e.project_id=p.project_id
      AND e.deleted_at IS NULL AND e.status<>'archived'
   WHERE p.project_id=?1 AND p.work_id=?2 AND p.node_id=?3 AND p.deleted_at IS NULL
 ), node_events AS (
   SELECT DISTINCT event_id FROM presentations
 ), node_lore AS (
   SELECT lore_entity_id FROM lore_story_node_usages WHERE project_id=?1 AND work_id=?2 AND node_id=?3
   UNION
   SELECT lore_entity_id FROM lore_story_event_usages WHERE project_id=?1 AND event_id IN (SELECT event_id FROM node_events)
   UNION
   SELECT lore_entity_id FROM lore_document_usages WHERE project_id=?1 AND work_id=?2
      AND document_id IN (SELECT id FROM node_documents)
 ), node_people AS (
   SELECT DISTINCT c.id
   FROM story_node_character_links u
   JOIN character_work_links l ON l.id=u.character_work_link_id AND l.project_id=u.project_id
      AND l.work_id=u.work_id AND l.character_id=u.character_id AND l.status='active'
   JOIN characters c ON c.id=u.character_id AND c.project_id=u.project_id
      AND c.deleted_at IS NULL AND c.status<>'archived'
   WHERE u.project_id=?1 AND u.work_id=?2 AND u.node_id=?3 AND u.deleted_at IS NULL
 ), scoped_shots AS (
   SELECT s.id,s.project_id,s.title,s.source_type,s.source_board_id,s.source_item_id,s.sort_order,
     s.duration_ms,s.production_status
   FROM production_shots s
   LEFT JOIN board_items pin ON pin.id=s.source_item_id AND pin.board_id=s.source_board_id
      AND pin.project_id=s.project_id AND pin.work_id=s.work_id AND pin.deleted_at IS NULL
   LEFT JOIN visual_boards board ON board.id=pin.board_id AND board.project_id=s.project_id
      AND board.work_id=s.work_id AND board.status='active'
   WHERE s.project_id=?1 AND s.work_id=?2 AND s.deleted_at IS NULL
      AND (s.node_id=?3 OR (pin.node_id=?3 AND board.id IS NOT NULL))
 ) ";

pub(super) const GROUPS: &[(&str, &str)] = &[
    ("variants", "
     SELECT json_object('id',v.id,'title',substr(v.name,1,120),'kind',substr(v.variant_type,1,64),
       'primary',json(CASE v.is_primary WHEN 1 THEN 'true' ELSE 'false' END),'revision',v.revision)
     FROM variants v ORDER BY v.is_primary DESC,v.id LIMIT ?5"),
    ("documentLinks", "
     SELECT json_object('id',link_id,'documentId',id,'documentTitle',substr(title,1,120),
       'documentKind',substr(document_type,1,64),'documentRevision',revision,'variantId',content_variant_id,
       'displayOrder',display_order)
     FROM node_documents ORDER BY id,display_order,link_id LIMIT ?5"),
    ("chapterPlacements", "
     SELECT json_object('documentLinkId',d.link_id,'documentId',d.id,'chapterItemId',i.id,
       'blockId',b.id,'blockRevision',b.revision,'title',substr(coalesce(s.title,'第一章'),1,120))
     FROM node_documents d JOIN document_node_links l ON l.id=d.link_id
     JOIN document_items i ON i.id=json_extract(l.metadata_json,'$.itemId') AND i.document_id=d.id
        AND i.item_type='standalone_content'
     JOIN content_blocks b ON b.id=i.standalone_content_block_id AND b.origin_document_id=d.id
        AND b.owner_document_id=d.id AND b.deleted_at IS NULL
     LEFT JOIN document_sections s ON s.id=i.section_id AND s.document_id=d.id
     WHERE json_extract(l.metadata_json,'$.schema')='vss.structure_reference.v1'
       AND (i.section_id IS NULL OR (s.id IS NOT NULL AND coalesce(json_extract(s.metadata_json,'$.archived'),0)=0))
     ORDER BY d.id,d.display_order,i.id LIMIT ?5"),
    ("variantBlocks", "
     SELECT json_object('id',b.id,'variantId',v.id,'variantItemId',i.id,
       'blockType',substr(b.block_type,1,64),'revision',b.revision)
     FROM variants v JOIN content_variant_items i ON i.variant_id=v.id AND i.inclusion_mode='owned'
     JOIN content_blocks b ON b.id=i.content_block_id AND b.owner_variant_id=v.id AND b.deleted_at IS NULL
     ORDER BY v.id,i.id LIMIT ?5"),
    ("namedRevisions", "
     SELECT json_object('id',r.id,'subjectType',r.subject_type,'subjectId',r.subject_id,
       'number',r.revision_number,'kind',r.revision_kind,'integrity',r.integrity_status)
     FROM revisions r WHERE r.project_id=?1 AND r.environment_id='development'
       AND ((r.subject_type='story_node' AND r.subject_id=?3)
         OR (r.subject_type='content_variant' AND r.subject_id IN (SELECT id FROM variants))
         OR (r.subject_type='document' AND r.subject_id IN (SELECT id FROM node_documents)))
     ORDER BY r.created_at DESC,r.revision_number DESC,r.id LIMIT ?5"),
    ("presentations", "
     SELECT json_object('id',p.id,'eventId',p.event_id,'eventTitle',substr(p.title,1,120),
       'eventRevision',p.event_revision,'kind',p.presentation_type,'revealOrder',p.reveal_order,
       'viewpointCharacterId',c.id,'revision',p.revision)
     FROM presentations p LEFT JOIN characters c ON c.id=p.viewpoint_character_id AND c.project_id=?1
        AND c.deleted_at IS NULL AND c.status<>'archived'
     ORDER BY p.reveal_order,p.id LIMIT ?5"),
    ("nodeRelations", "
     SELECT json_object('id',r.id,'sourceNodeId',r.source_node_id,'targetNodeId',r.target_node_id,
       'kind',substr(r.relation_type,1,64),'revision',r.revision)
     FROM story_node_relations r
     JOIN story_nodes src ON src.id=r.source_node_id AND src.work_id=r.work_id
     JOIN story_nodes dst ON dst.id=r.target_node_id AND dst.work_id=r.work_id
     WHERE r.work_id=?2 AND (r.source_node_id=?3 OR r.target_node_id=?3) AND r.deleted_at IS NULL
       AND src.deleted_at IS NULL AND src.status<>'archived' AND dst.deleted_at IS NULL AND dst.status<>'archived'
     ORDER BY r.id LIMIT ?5"),
    ("eventRelations", "
     SELECT json_object('id',r.id,'sourceEventId',r.source_event_id,'targetEventId',r.target_event_id,
       'kind',r.relation_type,'canonical',json(CASE r.is_canonical WHEN 1 THEN 'true' ELSE 'false' END))
     FROM event_relations r
     JOIN story_events src ON src.id=r.source_event_id AND src.project_id=r.project_id
     JOIN story_events dst ON dst.id=r.target_event_id AND dst.project_id=r.project_id
     WHERE r.project_id=?1 AND r.deleted_at IS NULL
       AND src.deleted_at IS NULL AND src.status<>'archived' AND dst.deleted_at IS NULL AND dst.status<>'archived'
       AND (r.source_event_id IN (SELECT event_id FROM node_events) OR r.target_event_id IN (SELECT event_id FROM node_events))
     ORDER BY r.id LIMIT ?5"),
    ("appearances", "
     SELECT json_object('id',u.id,'characterId',c.id,'name',substr(coalesce(l.display_name,c.name),1,120),
       'characterRevision',c.revision,'workLinkRevision',l.revision,'usageRole',substr(l.usage_role,1,64),'revision',u.revision)
     FROM story_node_character_links u
     JOIN character_work_links l ON l.id=u.character_work_link_id AND l.project_id=u.project_id
        AND l.work_id=u.work_id AND l.character_id=u.character_id AND l.status='active'
     JOIN characters c ON c.id=u.character_id AND c.project_id=u.project_id
        AND c.deleted_at IS NULL AND c.status<>'archived'
     WHERE u.project_id=?1 AND u.work_id=?2 AND u.node_id=?3 AND u.deleted_at IS NULL
     ORDER BY u.id LIMIT ?5"),
    ("stateChanges", "
     SELECT json_object('id',c.id,'characterId',c.character_id,'eventId',c.event_id,'stateId',s.id,
       'stateName',substr(s.state_name,1,120),'valueType',s.value_type,
       'importance',c.importance,'effectiveEventTimeId',t.id,'timelineId',timeline.id,'transferId',tt.id)
     FROM state_changes c JOIN characters person ON person.id=c.character_id AND person.project_id=c.project_id
        AND person.deleted_at IS NULL AND person.status<>'archived'
     JOIN character_states s ON s.id=c.state_id AND s.character_id=c.character_id AND s.project_id=c.project_id
        AND s.deleted_at IS NULL
     LEFT JOIN timelines timeline ON timeline.id=c.effective_timeline_id AND timeline.project_id=c.project_id
        AND timeline.deleted_at IS NULL AND timeline.status<>'archived'
     LEFT JOIN event_times t ON t.id=c.effective_event_time_id AND t.project_id=c.project_id
        AND t.timeline_id=timeline.id AND t.event_id=c.event_id AND t.deleted_at IS NULL
     LEFT JOIN timeline_transfers tt ON tt.id=c.transfer_id AND tt.project_id=c.project_id
        AND tt.trigger_event_id=c.event_id AND tt.target_event_time_id=t.id
        AND tt.deleted_at IS NULL AND tt.status<>'archived'
     WHERE c.project_id=?1 AND c.event_id IN (SELECT event_id FROM node_events)
     ORDER BY c.created_at,c.id LIMIT ?5"),
    ("eventTimes", "
     SELECT json_object('id',t.id,'eventId',t.event_id,'precision',t.time_precision,'timelineId',l.id,
       'timelineName',substr(l.name,1,120),'timelineRevision',l.revision,'timeModel',l.time_model,
       'worldId',w.id,'worldName',substr(w.name,1,120),'worldRevision',w.revision,'calendarId',calendar.id,
       'startTick',CASE WHEN json_extract(t.start_value_json,'$.tick') BETWEEN -9007199254740991 AND 9007199254740991
         THEN json_extract(t.start_value_json,'$.tick') END,
       'endTick',CASE WHEN json_extract(t.end_value_json,'$.tick') BETWEEN -9007199254740991 AND 9007199254740991
         THEN json_extract(t.end_value_json,'$.tick') END)
     FROM event_times t JOIN timelines l ON l.id=t.timeline_id AND l.project_id=t.project_id
        AND l.deleted_at IS NULL AND l.status<>'archived'
     JOIN worlds w ON w.id=l.world_id AND w.project_id=l.project_id AND w.deleted_at IS NULL AND w.status<>'archived'
     LEFT JOIN calendars calendar ON calendar.id=t.calendar_id AND calendar.project_id=t.project_id
        AND calendar.status<>'archived'
     WHERE t.project_id=?1 AND t.deleted_at IS NULL AND t.event_id IN (SELECT event_id FROM node_events)
     ORDER BY l.id,t.id LIMIT ?5"),
    ("timeRelations", "
     SELECT json_object('id',r.id,'sourceEventId',r.source_event_id,'targetEventId',r.target_event_id,
       'kind',r.relation_type,'timelineId',t.id)
     FROM time_relations r
     JOIN story_events src ON src.id=r.source_event_id AND src.project_id=r.project_id
     JOIN story_events dst ON dst.id=r.target_event_id AND dst.project_id=r.project_id
     LEFT JOIN timelines t ON t.id=r.timeline_id AND t.project_id=r.project_id
       AND t.deleted_at IS NULL AND t.status<>'archived'
     WHERE r.project_id=?1 AND r.deleted_at IS NULL AND (r.timeline_id IS NULL OR t.id IS NOT NULL)
       AND src.deleted_at IS NULL AND src.status<>'archived' AND dst.deleted_at IS NULL AND dst.status<>'archived'
       AND (r.source_event_id IN (SELECT event_id FROM node_events) OR r.target_event_id IN (SELECT event_id FROM node_events))
     ORDER BY r.id LIMIT ?5"),
    ("timelineTransfers", "
     SELECT json_object('id',x.id,'eventId',x.trigger_event_id,'kind',x.transfer_type,
       'sourceWorldId',src.world_id,'sourceTimelineId',src.id,'targetWorldId',dst.world_id,'targetTimelineId',dst.id)
     FROM timeline_transfers x
     JOIN timelines src ON src.id=x.source_timeline_id AND src.project_id=x.project_id
     JOIN timelines dst ON dst.id=x.target_timeline_id AND dst.project_id=x.project_id
     WHERE x.project_id=?1 AND x.deleted_at IS NULL AND x.status<>'archived'
       AND src.deleted_at IS NULL AND src.status<>'archived' AND dst.deleted_at IS NULL AND dst.status<>'archived'
       AND x.trigger_event_id IN (SELECT event_id FROM node_events)
     ORDER BY x.id LIMIT ?5"),
    ("causalLoops", "
     SELECT json_object('id',l.id,'name',substr(l.name,1,120),'type',l.loop_type,'revision',l.revision,
       'membershipId',m.id,'eventId',m.event_id,'sequenceOrder',m.sequence_order,'role',m.loop_role)
     FROM causal_loop_events m JOIN causal_loops l ON l.id=m.loop_id AND l.project_id=m.project_id
        AND l.deleted_at IS NULL
     WHERE m.project_id=?1 AND m.deleted_at IS NULL AND m.event_id IN (SELECT event_id FROM node_events)
     ORDER BY l.id,m.sequence_order,m.id LIMIT ?5"),
    ("assetLinks", "
     SELECT json_object('id',links.id,'assetId',a.asset_id,'assetTitle',substr(a.title,1,120),
       'targetType',links.target_type,'targetId',links.target_id,'usageRole',links.usage_role,
       'targetRevision',links.target_revision,'assetVersionId',v.id,'assetVersion',v.version_no,
       'availability',file.availability_status)
     FROM (
       SELECT id,asset_id,work_id AS target_id,'work' AS target_type,usage_role,
         NULL AS version_id,NULL AS target_revision FROM asset_work_links
       WHERE project_id=?1 AND work_id=?2 AND deleted_at IS NULL
       UNION ALL
       SELECT id,asset_id,document_id,'document',usage_role,NULL,NULL FROM asset_document_links
       WHERE project_id=?1 AND work_id=?2 AND deleted_at IS NULL
         AND document_id IN (SELECT id FROM node_documents)
       UNION ALL
       SELECT id,asset_id,node_id,'storyNode',usage_role,version_id,target_revision FROM asset_story_node_links
       WHERE project_id=?1 AND work_id=?2 AND node_id=?3 AND deleted_at IS NULL
       UNION ALL
       SELECT id,asset_id,event_id,'storyEvent',usage_role,version_id,target_revision FROM asset_story_event_links
       WHERE project_id=?1 AND deleted_at IS NULL AND event_id IN (SELECT event_id FROM node_events)
       UNION ALL
       SELECT id,asset_id,character_id,'character',usage_role,version_id,target_revision FROM asset_character_links
       WHERE project_id=?1 AND deleted_at IS NULL AND character_id IN (SELECT id FROM node_people)
       UNION ALL
       SELECT l.id,l.asset_id,l.lore_entity_id,'loreEntity',l.usage_role,l.version_id,l.target_revision
       FROM asset_lore_entity_links l JOIN lore_entities e ON e.id=l.lore_entity_id AND e.project_id=l.project_id
       WHERE l.project_id=?1 AND l.deleted_at IS NULL AND e.deleted_at IS NULL AND e.status<>'archived'
         AND e.id IN (SELECT lore_entity_id FROM node_lore)
       UNION ALL
       SELECT l.id,l.asset_id,l.board_item_id,'boardItem',l.usage_role,l.version_id,l.target_revision
       FROM asset_board_item_links l
       JOIN board_items i ON i.id=l.board_item_id AND i.board_id=l.board_id AND i.project_id=l.project_id
       JOIN visual_boards b ON b.id=l.board_id AND b.work_id=i.work_id AND b.project_id=l.project_id
       WHERE l.project_id=?1 AND l.deleted_at IS NULL AND i.work_id=?2 AND i.node_id=?3
         AND i.deleted_at IS NULL AND b.status='active'
     ) links JOIN asset_library_items a ON a.asset_id=links.asset_id AND a.project_id=?1
     JOIN assets anchor ON anchor.id=a.asset_id AND anchor.project_id=a.project_id AND anchor.deleted_at IS NULL
     LEFT JOIN asset_library_versions v ON v.id=links.version_id AND v.project_id=a.project_id AND v.asset_id=a.asset_id
     LEFT JOIN assets file ON file.id=v.file_asset_id AND file.project_id=v.project_id AND file.deleted_at IS NULL
     WHERE links.version_id IS NULL OR file.id IS NOT NULL
     ORDER BY links.target_type,links.id LIMIT ?5"),
    ("maps", "
     SELECT json_object('id',m.id,'name',substr(m.name,1,120),'revision',m.revision,'worldId',world.id,
       'assetId',m.asset_id,'assetVersionId',m.asset_version_id,'assetVersion',v.version_no,
       'availability',f.availability_status,'markerId',pin.marker_id,'markerRevision',pin.marker_revision,
       'linkId',pin.id,'targetType',pin.target_type,'targetId',pin.target_id,
       'targetRevision',pin.target_revision,'usageRole',pin.usage_role)
     FROM image_maps m JOIN asset_library_versions v ON v.id=m.asset_version_id AND v.asset_id=m.asset_id
        AND v.project_id=m.project_id
     JOIN assets f ON f.id=v.file_asset_id AND f.project_id=v.project_id AND f.deleted_at IS NULL
     LEFT JOIN worlds world ON world.id=m.world_id AND world.project_id=m.project_id
        AND world.status<>'archived' AND world.deleted_at IS NULL
     LEFT JOIN (
       SELECT links.*,marker.revision AS marker_revision FROM (
         SELECT id,marker_id,map_id,node_id AS target_id,'storyNode' AS target_type,target_revision,usage_role
         FROM image_marker_story_node_links WHERE project_id=?1 AND work_id=?2 AND node_id=?3 AND deleted_at IS NULL
         UNION ALL
         SELECT id,marker_id,map_id,event_id,'storyEvent',target_revision,usage_role
         FROM image_marker_story_event_links WHERE project_id=?1 AND deleted_at IS NULL
           AND event_id IN (SELECT event_id FROM node_events)
         UNION ALL
         SELECT id,marker_id,map_id,character_id,'character',target_revision,usage_role
         FROM image_marker_character_links WHERE project_id=?1 AND deleted_at IS NULL
           AND character_id IN (SELECT id FROM node_people)
       ) links JOIN image_map_markers marker ON marker.id=links.marker_id AND marker.map_id=links.map_id
         AND marker.project_id=?1 AND marker.archived_at IS NULL
     ) pin ON pin.map_id=m.id
     WHERE m.project_id=?1 AND (m.world_id IS NULL OR world.id IS NOT NULL) AND (pin.id IS NOT NULL OR EXISTS(
       SELECT 1 FROM lore_entities lore WHERE lore.project_id=m.project_id AND lore.deleted_at IS NULL
         AND lore.status<>'archived' AND lore.id IN (SELECT lore_entity_id FROM node_lore)
         AND (lore.id=m.lore_entity_id OR EXISTS(
           SELECT 1 FROM image_map_markers marker WHERE marker.project_id=m.project_id
             AND marker.map_id=m.id AND marker.lore_entity_id=lore.id AND marker.archived_at IS NULL
         ))
     )) ORDER BY m.id,pin.marker_id,pin.id LIMIT ?5"),
    ("boardPins", "
     SELECT json_object('id',pin.id,'boardId',board.id,'boardRevision',board.revision,'boardType',board.board_type,
       'assetId',v.asset_id,'assetVersionId',v.id,'assetVersion',v.version_no)
     FROM board_items pin JOIN visual_boards board ON board.id=pin.board_id AND board.project_id=pin.project_id
        AND board.work_id=pin.work_id AND board.status='active'
     LEFT JOIN asset_library_versions v ON v.id=pin.asset_version_id AND v.asset_id=pin.asset_id
        AND v.project_id=pin.project_id
     WHERE pin.project_id=?1 AND pin.work_id=?2 AND pin.node_id=?3 AND pin.deleted_at IS NULL
     ORDER BY board.id,pin.z_index,pin.id LIMIT ?5"),
    ("shots", "
     SELECT json_object('id',s.id,'title',substr(s.title,1,120),'sourceType',s.source_type,
       'sourceBoardId',s.source_board_id,'sourceItemId',s.source_item_id,'order',s.sort_order,
       'durationMs',s.duration_ms,'status',s.production_status)
     FROM scoped_shots s ORDER BY s.sort_order,s.id LIMIT ?5"),
    ("shotAssets", "
     SELECT json_object('shotId',s.id,'assetId',v.asset_id,'assetVersionId',v.id,'assetVersion',v.version_no,
       'usageRole',pin.usage_role,'availability',f.availability_status)
     FROM scoped_shots s JOIN shot_asset_pins pin ON pin.shot_id=s.id AND pin.project_id=s.project_id
     JOIN asset_library_versions v ON v.id=pin.version_id AND v.asset_id=pin.asset_id AND v.project_id=pin.project_id
     JOIN assets f ON f.id=v.file_asset_id AND f.project_id=v.project_id AND f.deleted_at IS NULL
     ORDER BY s.sort_order,s.id,pin.sort_order,v.id LIMIT ?5"),
];
