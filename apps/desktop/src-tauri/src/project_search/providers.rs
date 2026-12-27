//! Compiled, typed SELECTs. Project / Work / World predicates reuse canonical
//! ownership and usage indexes; no FTS table or second authority is created.
use super::{types::*, *};
use rusqlite::{Connection, params};

#[derive(Clone, Copy)]
pub(super) enum Payload {
    None,
    Block,
    Node,
    Character,
    Lore,
    Rule,
}
pub(super) struct Spec {
    pub kind: Kind,
    pub sql: String,
    pub lookup: String,
    pub membership: String,
    pub payload: Payload,
    pub occurrence: bool,
}
fn project_world_work(work: &str) -> String {
    format!(
        "EXISTS(SELECT 1 FROM lore_work_usages u JOIN lore_entities l ON l.id=u.lore_entity_id AND l.project_id=u.project_id WHERE u.project_id=?1 AND u.work_id={work} AND l.world_id=?3 AND l.deleted_at IS NULL AND l.status<>'archived')"
    )
}
fn document_world(document: &str, work: &str) -> String {
    format!(
        "({} OR EXISTS(SELECT 1 FROM lore_document_usages u JOIN lore_entities l ON l.id=u.lore_entity_id AND l.project_id=u.project_id WHERE u.project_id=?1 AND u.document_id={document} AND l.world_id=?3 AND l.deleted_at IS NULL AND l.status<>'archived'))",
        project_world_work(work)
    )
}
fn node_world(node: &str, work: &str) -> String {
    format!(
        "({} OR EXISTS(SELECT 1 FROM lore_story_node_usages u JOIN lore_entities l ON l.id=u.lore_entity_id AND l.project_id=u.project_id WHERE u.project_id=?1 AND u.node_id={node} AND l.world_id=?3 AND l.deleted_at IS NULL AND l.status<>'archived'))",
        project_world_work(work)
    )
}
pub(super) fn wrap(kind: Kind, mut select: String, payload: Payload) -> Spec {
    // Bound source values before json_object materializes an encoded record.
    // Null is a limit sentinel, decoded as an explicit skipped record.
    for column in [
        "n.summary",
        "n.description",
        "v.description",
        "r.resolution_note",
        "u.display_name",
    ] {
        let expression = format!("coalesce({column},'')");
        let guarded = format!(
            "CASE WHEN {column} IS NULL OR octet_length({column})<=8388608 THEN {expression} ELSE NULL END"
        );
        select = select.replace(&expression, &guarded);
    }
    for column in [
        "w.name",
        "w.description",
        "d.title",
        "s.title",
        "n.title",
        "n.summary",
        "n.description",
        "e.title",
        "e.description",
        "e.narrative_functions_json",
        "c.name",
        "c.description",
        "x.name",
        "x.description",
        "l.name",
        "l.description",
        "t.name",
        "t.description",
        "r.name",
        "r.description",
        "r.resolution_note",
        "v.name",
        "v.description",
        "c.body",
        "u.display_name",
        "u.role_description",
    ] {
        let guarded =
            format!("CASE WHEN octet_length({column})<=8388608 THEN {column} ELSE NULL END");
        // Only value positions, not JOIN / WHERE / ORDER expressions.
        select = select
            .replace(&format!(",{column},"), &format!(",{guarded},"))
            .replace(&format!(",{column})"), &format!(",{guarded})"));
    }
    for column in [
        "n.metadata_json",
        "c.metadata_json",
        "l.metadata_json",
        "r.conditions_json",
        "r.consequences_json",
        "a.anchor_data_json",
        "u.local_profile_override_json",
    ] {
        // This also protects json(...) values, before JSON parsing in SQLite.
        let guarded = format!(
            "CASE WHEN octet_length({column})<=8388608 THEN {column} ELSE json_quote('vss.search.oversized') END"
        );
        select = select.replace(column, &guarded);
    }
    let occurrence = select.contains("'occurrence',");
    let lookup = select
        .replace("(?4 IS NULL OR ", "(")
        .replace("(?5 IS NULL OR ", "(");
    let membership = format!("SELECT 1 FROM ({lookup}) LIMIT 1");
    Spec {
        occurrence,
        lookup,
        membership,
        kind,
        sql: select,
        payload,
    }
}
// Cache immutable SQL code only. No project data enters these static values.
pub(super) fn specs(comments: bool) -> &'static [Spec] {
    static BASE: std::sync::OnceLock<Vec<Spec>> = std::sync::OnceLock::new();
    static ANNOTATED: std::sync::OnceLock<Vec<Spec>> = std::sync::OnceLock::new();
    if comments {
        ANNOTATED.get_or_init(|| build_specs(true))
    } else {
        BASE.get_or_init(|| build_specs(false))
    }
}
fn build_specs(comments: bool) -> Vec<Spec> {
    let mut result=vec![
      wrap(Kind::Character,format!("SELECT json_object('id',c.id,'occurrence',u.id,'title',c.name,'revision',c.revision,'context',json_object('workId',w.id,'usageId',u.id,'usageRevision',u.revision),'fields',json_object('workDisplayName',coalesce(u.display_name,''),'workRole',u.role_description),'evidence',json_object('usageId',u.id,'usageRevision',u.revision,'usageRole',u.usage_role)),json_object('profile',json(u.local_profile_override_json))
        FROM characters c JOIN character_work_links u ON u.character_id=c.id AND u.project_id=c.project_id JOIN works w ON w.id=u.work_id AND w.project_id=u.project_id WHERE c.project_id=?1 AND c.deleted_at IS NULL AND c.status<>'archived' AND u.status='active' AND w.deleted_at IS NULL AND w.archived_at IS NULL
          AND (?2 IS NULL OR w.id=?2) AND (?3 IS NULL OR {}) AND (?4 IS NULL OR c.id=?4) AND (?5 IS NULL OR u.id=?5) ORDER BY c.id,u.id",project_world_work("w.id")),Payload::Character),
      wrap(Kind::ContentVariant,format!("SELECT json_object('id',v.id,
        'title',CASE WHEN octet_length(n.title)+octet_length(v.name)<=4096 THEN n.title||' · '||v.name END,
        'revision',v.revision,'context',json_object('workId',w.id,'nodeId',n.id,'variantId',v.id),'fields',json_object('title',v.name,'description',coalesce(v.description,''))),NULL
        FROM content_variants v JOIN story_nodes n ON n.id=v.node_id JOIN works w ON w.id=n.work_id WHERE w.project_id=?1 AND w.deleted_at IS NULL AND w.archived_at IS NULL AND n.deleted_at IS NULL AND n.status<>'archived' AND v.deleted_at IS NULL AND v.status<>'archived'
          AND (?2 IS NULL OR w.id=?2) AND (?3 IS NULL OR {}) AND (?4 IS NULL OR v.id=?4) AND ?5 IS NULL ORDER BY v.id",node_world("n.id","w.id")),Payload::None),
      wrap(Kind::Work,format!("SELECT json_object('id',w.id,'title',w.name,'revision',w.revision,'context',json_object('workId',w.id),'fields',json_object('title',w.name,'description',w.description)),NULL
        FROM works w WHERE w.project_id=?1 AND w.deleted_at IS NULL AND w.archived_at IS NULL AND (?2 IS NULL OR w.id=?2) AND (?3 IS NULL OR {}) AND (?4 IS NULL OR w.id=?4) AND ?5 IS NULL ORDER BY w.id",project_world_work("w.id")),Payload::None),
      wrap(Kind::Document,format!("SELECT json_object('id',d.id,'title',d.title,'revision',d.revision,'context',json_object('workId',w.id,'documentId',d.id,'documentRevision',d.revision),'fields',json_object('title',d.title)),NULL
        FROM documents d JOIN works w ON w.id=d.work_id WHERE w.project_id=?1 AND w.deleted_at IS NULL AND w.archived_at IS NULL AND d.deleted_at IS NULL AND d.status<>'archived' AND (?2 IS NULL OR w.id=?2) AND (?3 IS NULL OR {}) AND (?4 IS NULL OR d.id=?4) AND ?5 IS NULL ORDER BY d.id",document_world("d.id","w.id")),Payload::None),
      wrap(Kind::Text,format!("SELECT json_object('id',i.id,'title',coalesce(s.title,d.title),'revision',d.revision,
          'context',json_object('workId',w.id,'documentId',d.id,'chapterId',i.id,'nodeId',n.id,'variantId',v.id,'blockId',b.id,'documentRevision',d.revision,'blockRevision',b.revision,
             'screenplayParagraph',CASE WHEN d.document_type='screenplay' AND i.item_type='standalone_content' AND b.block_type GLOB 'vss.screenplay.*' AND i.sort_order BETWEEN 0 AND 9007199254740990 THEN i.sort_order+1 END),
          'fields',json_object(),'format',b.block_type),CASE WHEN octet_length(b.content_json)<=8388608 THEN b.content_json ELSE json_quote('vss.search.oversized') END
        FROM document_items i JOIN documents d ON d.id=i.document_id JOIN works w ON w.id=d.work_id
        LEFT JOIN document_sections s ON s.id=i.section_id AND s.document_id=d.id
        LEFT JOIN content_variant_items vi ON vi.id=i.content_variant_item_id AND vi.variant_id=i.variant_id
        LEFT JOIN content_variants v ON v.id=vi.variant_id AND v.deleted_at IS NULL AND v.status<>'archived'
        LEFT JOIN story_nodes n ON n.id=v.node_id AND n.work_id=w.id AND n.deleted_at IS NULL AND n.status<>'archived'
        JOIN content_blocks b ON b.id=coalesce(i.standalone_content_block_id,vi.content_block_id) AND b.deleted_at IS NULL
        JOIN content_block_types bt ON bt.type_key=b.block_type AND bt.category='text' AND bt.is_container=0
        LEFT JOIN content_variants owner ON owner.id=b.owner_variant_id
        LEFT JOIN story_nodes owner_node ON owner_node.id=owner.node_id AND owner_node.work_id=w.id
        LEFT JOIN document_node_links dl ON dl.id=i.document_node_link_id AND dl.document_id=d.id AND dl.content_variant_id=v.id AND dl.node_id=n.id
        WHERE w.project_id=?1 AND w.deleted_at IS NULL AND w.archived_at IS NULL AND d.deleted_at IS NULL AND d.status<>'archived'
          AND (s.id IS NULL OR coalesce(json_extract(s.metadata_json,'$.archived'),0)=0)
          AND ((i.item_type='standalone_content' AND b.owner_document_id=d.id) OR
               (i.item_type='variant_content' AND n.id IS NOT NULL AND dl.id IS NOT NULL AND owner_node.id IS NOT NULL))
          AND (?2 IS NULL OR w.id=?2) AND (?3 IS NULL OR {}) AND (?4 IS NULL OR i.id=?4) AND ?5 IS NULL ORDER BY i.id",document_world("d.id","w.id")),Payload::Block),
      wrap(Kind::Chapter,format!("SELECT json_object('id',s.id,'title',s.title,'revision',d.revision,
        'context',json_object('workId',w.id,'documentId',d.id,'documentRevision',d.revision,
          'chapterId',(SELECT CASE WHEN count(*)=1 AND min(i.item_type)='standalone_content' THEN min(i.id) END
            FROM document_items i WHERE i.document_id=d.id AND i.section_id=s.id)),
        'fields',json_object('title',s.title)),NULL
        FROM document_sections s JOIN documents d ON d.id=s.document_id JOIN works w ON w.id=d.work_id
        WHERE w.project_id=?1 AND w.deleted_at IS NULL AND w.archived_at IS NULL AND d.deleted_at IS NULL AND d.status<>'archived' AND coalesce(json_extract(s.metadata_json,'$.archived'),0)=0
          AND (?2 IS NULL OR w.id=?2) AND (?3 IS NULL OR {}) AND (?4 IS NULL OR s.id=?4) AND ?5 IS NULL ORDER BY s.id",document_world("d.id","w.id")),Payload::None),
      wrap(Kind::StoryNode,format!("SELECT json_object('id',n.id,'title',n.title,'revision',n.revision,'context',json_object('workId',w.id,'nodeId',n.id),
        'fields',json_object('title',n.title,'summary',coalesce(n.summary,''),'description',coalesce(n.description,''))),n.metadata_json
        FROM story_nodes n JOIN works w ON w.id=n.work_id WHERE w.project_id=?1 AND w.deleted_at IS NULL AND w.archived_at IS NULL AND n.deleted_at IS NULL AND n.status<>'archived'
          AND (?2 IS NULL OR w.id=?2) AND (?3 IS NULL OR {}) AND (?4 IS NULL OR n.id=?4) AND ?5 IS NULL ORDER BY n.id",node_world("n.id","w.id")),Payload::Node),
      wrap(Kind::StoryEvent,"SELECT json_object('id',e.id,'title',e.title,'revision',e.revision,'fields',json_object('title',e.title,'description',e.description,'category',e.event_category,'functions',e.narrative_functions_json)),NULL
        FROM story_events e WHERE e.project_id=?1 AND e.deleted_at IS NULL AND e.status<>'archived'
          AND (?2 IS NULL OR EXISTS(SELECT 1 FROM event_work_links u JOIN works w ON w.id=u.work_id AND w.project_id=u.project_id WHERE u.event_id=e.id AND u.project_id=?1 AND u.work_id=?2 AND u.status='active' AND w.deleted_at IS NULL AND w.archived_at IS NULL))
          AND (?3 IS NULL OR EXISTS(SELECT 1 FROM event_times et JOIN timelines t ON t.id=et.timeline_id AND t.project_id=et.project_id WHERE et.project_id=?1 AND et.event_id=e.id AND et.deleted_at IS NULL AND t.world_id=?3 AND t.deleted_at IS NULL AND t.status<>'archived') OR EXISTS(SELECT 1 FROM lore_story_event_usages u JOIN lore_entities l ON l.id=u.lore_entity_id AND l.project_id=u.project_id WHERE u.project_id=?1 AND u.event_id=e.id AND l.world_id=?3 AND l.deleted_at IS NULL AND l.status<>'archived'))
          AND (?4 IS NULL OR e.id=?4) AND ?5 IS NULL ORDER BY e.id".into(),Payload::None),
      wrap(Kind::Character,"SELECT json_object('id',c.id,'title',c.name,'revision',c.revision,'fields',json_object('title',c.name,'description',c.description,'category',c.character_type)),c.metadata_json
        FROM characters c WHERE c.project_id=?1 AND c.deleted_at IS NULL AND c.status<>'archived'
          AND (?2 IS NULL OR EXISTS(SELECT 1 FROM character_work_links u JOIN works w ON w.id=u.work_id AND w.project_id=u.project_id WHERE u.character_id=c.id AND u.project_id=?1 AND u.work_id=?2 AND u.status='active' AND w.deleted_at IS NULL AND w.archived_at IS NULL))
          AND (?3 IS NULL OR EXISTS(SELECT 1 FROM lore_character_usages u JOIN lore_entities l ON l.id=u.lore_entity_id AND l.project_id=u.project_id WHERE u.project_id=?1 AND u.character_id=c.id AND l.world_id=?3 AND l.deleted_at IS NULL AND l.status<>'archived'))
          AND (?4 IS NULL OR c.id=?4) AND ?5 IS NULL ORDER BY c.id".into(),Payload::Character),
      wrap(Kind::World,"SELECT json_object('id',x.id,'title',x.name,'revision',x.revision,'context',json_object('worldId',x.id),'fields',json_object('title',x.name,'description',x.description,'category',x.world_type)),NULL
        FROM worlds x WHERE x.project_id=?1 AND x.deleted_at IS NULL AND x.status<>'archived'
          AND (?2 IS NULL OR EXISTS(SELECT 1 FROM lore_entities l JOIN lore_work_usages u ON u.lore_entity_id=l.id AND u.project_id=l.project_id WHERE l.project_id=?1 AND l.world_id=x.id AND u.work_id=?2 AND l.deleted_at IS NULL AND l.status<>'archived'))
          AND (?3 IS NULL OR x.id=?3) AND (?4 IS NULL OR x.id=?4) AND ?5 IS NULL ORDER BY x.id".into(),Payload::None),
      wrap(Kind::LoreEntity,"SELECT json_object('id',l.id,'title',l.name,'revision',l.revision,'context',json_object('worldId',l.world_id),'fields',json_object('title',l.name,'description',l.description,'category',l.entity_type)),l.metadata_json
        FROM lore_entities l LEFT JOIN worlds x ON x.id=l.world_id AND x.project_id=l.project_id
        WHERE l.project_id=?1 AND l.deleted_at IS NULL AND l.status<>'archived' AND (l.world_id IS NULL OR (x.deleted_at IS NULL AND x.status<>'archived'))
          AND (?2 IS NULL OR EXISTS(SELECT 1 FROM lore_work_usages u WHERE u.project_id=?1 AND u.lore_entity_id=l.id AND u.work_id=?2)
            OR EXISTS(SELECT 1 FROM lore_story_node_usages u WHERE u.project_id=?1 AND u.lore_entity_id=l.id AND u.work_id=?2)
            OR EXISTS(SELECT 1 FROM lore_document_usages u WHERE u.project_id=?1 AND u.lore_entity_id=l.id AND u.work_id=?2))
          AND (?3 IS NULL OR l.world_id=?3) AND (?4 IS NULL OR l.id=?4) AND ?5 IS NULL ORDER BY l.id".into(),Payload::Lore),
      wrap(Kind::Timeline,"SELECT json_object('id',t.id,'title',t.name,'revision',t.revision,'context',json_object('worldId',x.id),'fields',json_object('title',t.name,'description',t.description,'timeModel',t.time_model)),NULL
        FROM timelines t JOIN worlds x ON x.id=t.world_id AND x.project_id=t.project_id WHERE t.project_id=?1 AND t.deleted_at IS NULL AND t.status<>'archived' AND x.deleted_at IS NULL AND x.status<>'archived'
          AND (?2 IS NULL OR EXISTS(SELECT 1 FROM event_times et JOIN story_events e ON e.id=et.event_id AND e.project_id=et.project_id JOIN event_work_links u ON u.event_id=et.event_id AND u.project_id=et.project_id JOIN works w ON w.id=u.work_id AND w.project_id=u.project_id WHERE e.deleted_at IS NULL AND e.status<>'archived' AND w.deleted_at IS NULL AND w.archived_at IS NULL AND et.project_id=?1 AND et.timeline_id=t.id AND et.deleted_at IS NULL AND u.work_id=?2 AND u.status='active'))
          AND (?3 IS NULL OR x.id=?3) AND (?4 IS NULL OR t.id=?4) AND ?5 IS NULL ORDER BY t.id".into(),Payload::None),
      wrap(Kind::SettingRule,"SELECT json_object('id',r.id,'title',r.name,'revision',r.revision,'context',json_object('worldId',coalesce(r.world_id,t.world_id)),
        'fields',json_object('title',r.name,'description',r.description,'ruleSet',r.rule_set_id,'resolution',coalesce(r.resolution_note,''))),json_object('conditions',json(r.conditions_json),'consequences',json(r.consequences_json))
        FROM setting_rules r LEFT JOIN timelines t ON t.id=r.timeline_id AND t.project_id=r.project_id LEFT JOIN worlds rw ON rw.id=coalesce(r.world_id,t.world_id) AND rw.project_id=r.project_id
        WHERE r.project_id=?1 AND r.deleted_at IS NULL AND r.status<>'archived' AND (r.rule_scope='project' OR (rw.id IS NOT NULL AND rw.deleted_at IS NULL AND rw.status<>'archived' AND (r.timeline_id IS NULL OR (t.deleted_at IS NULL AND t.status<>'archived'))))
          AND (?2 IS NULL OR r.rule_scope='project' OR EXISTS(SELECT 1 FROM lore_entities l JOIN lore_work_usages u ON u.lore_entity_id=l.id AND u.project_id=l.project_id WHERE l.project_id=?1 AND l.world_id=rw.id AND l.deleted_at IS NULL AND l.status<>'archived' AND u.work_id=?2))
          AND (?3 IS NULL OR r.rule_scope='project' OR r.world_id=?3 OR (t.world_id=?3 AND t.deleted_at IS NULL AND t.status<>'archived'))
          AND (?4 IS NULL OR r.id=?4) AND ?5 IS NULL ORDER BY r.id".into(),Payload::Rule),
      wrap(Kind::ContentVariant,format!("SELECT json_object('id',v.id,'occurrence',i.id,
        'title',CASE WHEN octet_length(n.title)+octet_length(v.name)<=4096 THEN n.title||' · '||v.name||
           CASE WHEN i.inclusion_mode='reference' THEN ' · 引用' ELSE '' END END,'revision',v.revision,
        'context',json_object('workId',w.id,'nodeId',n.id,'variantId',v.id,'blockId',b.id,'blockRevision',b.revision),
        'fields',json_object(),'format',b.block_type),CASE WHEN octet_length(b.content_json)<=8388608 THEN b.content_json ELSE json_quote('vss.search.oversized') END
        FROM content_variants v JOIN story_nodes n ON n.id=v.node_id JOIN works w ON w.id=n.work_id
        JOIN content_variant_items i ON i.variant_id=v.id JOIN content_blocks b ON b.id=i.content_block_id
        JOIN content_block_types bt ON bt.type_key=b.block_type AND bt.category='text' AND bt.is_container=0
        JOIN content_variants owner ON owner.id=b.owner_variant_id JOIN story_nodes owner_node ON owner_node.id=owner.node_id AND owner_node.work_id=w.id
        WHERE w.project_id=?1 AND w.deleted_at IS NULL AND w.archived_at IS NULL AND n.deleted_at IS NULL AND n.status<>'archived' AND v.deleted_at IS NULL AND v.status<>'archived'
          AND b.deleted_at IS NULL
          AND (?2 IS NULL OR w.id=?2) AND (?3 IS NULL OR {}) AND (?4 IS NULL OR v.id=?4) AND (?5 IS NULL OR i.id=?5) ORDER BY v.id,i.id",node_world("n.id","w.id")),Payload::Block),
    ];
    if comments {
        result.push(wrap(Kind::Comment,format!("SELECT json_object('id',c.id,'title',CASE WHEN c.comment_type='bookmark' THEN '书签' ELSE '批注' END,'revision',c.revision,
        'context',json_object('workId',w.id,'documentId',d.id,'documentRevision',d.revision,'chapterId',a.document_item_id),
        'fields',json_object('body',c.body,'quote',json_extract(a.anchor_data_json,'$.quote')),'evidence',json_object('id',a.id,'revision',a.revision,'status',a.status,'item',a.document_item_id,'block',a.content_block_id,'anchor',json(a.anchor_data_json),'fingerprint',a.fingerprint_sha256)),NULL
        FROM comments c JOIN documents d ON d.id=c.target_entity_id AND c.target_entity_type='document' JOIN works w ON w.id=d.work_id
        JOIN content_anchors a ON a.comment_id=c.id AND a.document_id=d.id
        WHERE c.project_id=?1 AND w.project_id=?1 AND w.deleted_at IS NULL AND w.archived_at IS NULL AND d.deleted_at IS NULL AND d.status<>'archived' AND c.status<>'dismissed'
          AND (?2 IS NULL OR w.id=?2) AND (?3 IS NULL OR {}) AND (?4 IS NULL OR c.id=?4) AND ?5 IS NULL ORDER BY c.id",document_world("d.id","w.id")),Payload::None));
    }
    result
}
pub(super) fn comments(db: &Connection) -> Result<bool, String> {
    let count:i64=db.query_row("SELECT count(*) FROM sqlite_schema WHERE type='table' AND name IN ('comments','content_anchors')",[],|r|r.get(0)).map_err(sql_error)?;
    match count {
        0 => Ok(false),
        2 => Ok(true),
        _ => Err(INVALID.into()),
    }
}
pub(super) fn catalog(db: &Connection, scope: &Scope) -> Result<Catalog, String> {
    let live:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id JOIN projects p ON p.id=w.project_id WHERE p.id=?1 AND w.id=?2 AND d.id=?3 AND p.deleted_at IS NULL AND w.deleted_at IS NULL AND w.archived_at IS NULL AND d.deleted_at IS NULL AND d.status<>'archived')",params![scope.project_id,scope.work_id,scope.document_id],|r|r.get(0)).map_err(sql_error)?;
    if !live {
        return Err(MISSING.into());
    }
    let named = |sql: &str| -> Result<Vec<Named>, String> {
        let mut q = db.prepare_cached(sql).map_err(sql_error)?;
        let mut rows = q.query([&scope.project_id]).map_err(sql_error)?;
        let mut result = vec![];
        while let Some(row) = rows.next().map_err(sql_error)? {
            if result.len() == 2000 {
                return Err("项目目录过大，无法完整显示筛选项。".into());
            }
            result.push(Named {
                id: row.get(0).map_err(sql_error)?,
                title: row.get(1).map_err(sql_error)?,
            });
        }
        Ok(result)
    };
    let available = available_specs(db)?;
    Ok(Catalog {
        works: named(
            "SELECT id,CASE WHEN octet_length(name)<=1024 THEN name ELSE '标题过长' END FROM works WHERE project_id=?1 AND deleted_at IS NULL AND archived_at IS NULL ORDER BY name,id",
        )?,
        worlds: named(
            "SELECT id,CASE WHEN octet_length(name)<=1024 THEN name ELSE '标题过长' END FROM worlds WHERE project_id=?1 AND deleted_at IS NULL AND status<>'archived' ORDER BY name,id",
        )?,
        kinds: Kind::ALL
            .into_iter()
            .filter(|kind| available.iter().any(|s| s.kind == *kind))
            .collect(),
    })
}

pub(super) fn available_specs(db: &Connection) -> Result<Vec<&'static Spec>, String> {
    let mut result = specs(comments(db)?).iter().collect::<Vec<_>>();
    let caps = media::registrations(db)?;
    result.extend(media::specs(caps.indexed_asset).iter().filter(|s| {
        if s.kind == Kind::MapMarker {
            caps.marker
        } else {
            caps.asset
        }
    }));
    Ok(result)
}
