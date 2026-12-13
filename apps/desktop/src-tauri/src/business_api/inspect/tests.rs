use super::*;
use crate::{
    business_api::{Call, parse, tests::ACTOR},
    studio_tests::migrated_memory,
};
use std::collections::HashSet;

fn id() -> String {
    ids::new_id().unwrap()
}

fn insert(db: &Connection, sql: &str, args: impl Params) {
    db.execute(sql, args)
        .unwrap_or_else(|error| panic!("{sql}: {error}"));
}

struct Fixture {
    db: Connection,
    project: String,
    work: String,
    document: String,
    node: String,
    other_node: String,
    variant: String,
    template: String,
    level: String,
}

impl Fixture {
    fn new() -> Self {
        let (mut db, project) = migrated_memory();
        let work = save::create_work(&mut db, &project, ACTOR, "分镜审阅", &id()).unwrap();
        let (node, other_node, variant, template, level, link) =
            (id(), id(), id(), id(), id(), id());
        insert(
            &db,
            "INSERT INTO structure_templates(id,project_id,name,created_at,updated_at)
            VALUES(?1,?2,'模板',1,1)",
            params![template, project],
        );
        insert(&db, "INSERT INTO structure_levels(id,template_id,level_index,level_name,node_type,allow_children,created_at,updated_at)
            VALUES(?1,?2,1,'场','terminal',0,1,1)", params![level, template]);
        insert(
            &db,
            "UPDATE works SET structure_template_id=?1 WHERE id=?2",
            params![template, work.id],
        );
        for (index, key) in [&node, &other_node].into_iter().enumerate() {
            insert(&db, "INSERT INTO story_nodes(id,work_id,template_id,level_id,title,description,sort_order,created_at,updated_at)
                VALUES(?1,?2,?3,?4,'场节点','hidden-node-notes',?5,1,1)", params![key,work.id,template,level,index as i64]);
        }
        insert(
            &db,
            "INSERT INTO content_variants(id,node_id,name,is_primary,created_at,updated_at)
             VALUES(?1,?2,'主版本',1,1,1)",
            params![variant, node],
        );
        insert(&db, "INSERT INTO document_node_links(id,document_id,node_id,content_variant_id,include_node_title,
               metadata_json,created_at,updated_at) VALUES(?1,?2,?3,?4,0,?5,1,1)",
            params![link,work.document_id,node,variant,
                json!({"schema":"vss.structure_reference.v1","itemId":work.chapters[0].id}).to_string()]);
        let revision = save::save(
            &mut db,
            &project,
            ACTOR,
            save::Edit {
                document: &work.document_id,
                chapter: Some(&work.chapters[0].id),
                expected: 1,
                text: "hidden-manuscript-body",
                command: &id(),
            },
        )
        .unwrap();
        crate::history::name_version(
            &mut db,
            &project,
            ACTOR,
            crate::history::Named {
                document: &work.document_id,
                chapter: &work.chapters[0].id,
                expected: revision,
                name: "审阅节点前",
                note: "hidden-operation-note",
                command: &id(),
            },
        )
        .unwrap();
        Self {
            db,
            project,
            work: work.id,
            document: work.document_id,
            node,
            other_node,
            variant,
            template,
            level,
        }
    }

    fn inspect(&self, document: Option<&str>) -> Result<Value, String> {
        node(&self.db, &self.project, &self.work, &self.node, document)
    }
}

#[test]
fn authorized_snapshot_projects_content_facts_cast_and_pinned_media() {
    let f = Fixture::new();
    let db = &f.db;
    let (event, reveal, next, work_link, other_event) = (id(), id(), id(), id(), id());
    for event_id in [&event, &next, &other_event] {
        insert(db, "INSERT INTO story_events(id,project_id,title,event_category,description,created_at,updated_at)
            VALUES(?1,?2,'灯亮','signal','hidden-event-notes',1,1)", params![event_id,f.project]);
    }
    insert(db,"INSERT INTO event_work_links(id,project_id,event_id,work_id,usage_role,created_at,updated_at)
        VALUES(?1,?2,?3,?4,'primary',1,1)",params![work_link,f.project,event,f.work]);
    insert(db,"INSERT INTO event_presentations(id,project_id,event_work_link_id,event_id,work_id,node_id,presentation_type,
        reveal_order,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,'direct',7,1,1)",
        params![reveal,f.project,work_link,event,f.work,f.node]);
    let edge = id();
    insert(db,"INSERT INTO event_relations(id,project_id,source_event_id,target_event_id,relation_type,is_canonical,created_at,updated_at)
        VALUES(?1,?2,?3,?4,'causes',1,1,1)",params![edge,f.project,event,next]);
    insert(db,"INSERT INTO event_relations(id,project_id,source_event_id,target_event_id,relation_type,is_canonical,created_at,updated_at)
        VALUES(?1,?2,?3,?4,'causes',1,1,1)",params![id(),f.project,next,other_event]);
    insert(db,"INSERT INTO story_node_relations(id,work_id,source_node_id,target_node_id,relation_type,created_at,updated_at)
        VALUES(?1,?2,?3,?4,'foreshadows',1,1)",params![id(),f.work,f.node,f.other_node]);

    let (person, usage, state, change, world, timeline, time, loop_id) =
        (id(), id(), id(), id(), id(), id(), id(), id());
    insert(
        db,
        "INSERT INTO characters(id,project_id,name,character_type,created_at,updated_at)
        VALUES(?1,?2,'守灯者','lead',1,1)",
        params![person, f.project],
    );
    insert(db,"INSERT INTO character_work_links(id,project_id,character_id,work_id,usage_role,created_at,updated_at)
        VALUES(?1,?2,?3,?4,'lead',1,1)",params![usage,f.project,person,f.work]);
    insert(db,"INSERT INTO story_node_character_links(id,project_id,work_id,node_id,character_work_link_id,
        character_id,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,1,1)",
        params![id(),f.project,f.work,f.node,usage,person]);
    insert(
        db,
        "INSERT INTO worlds(id,project_id,name,world_type,created_at,updated_at)
        VALUES(?1,?2,'港湾','main',1,1)",
        params![world, f.project],
    );
    insert(
        db,
        "INSERT INTO timelines(id,project_id,world_id,name,time_model,created_at,updated_at)
        VALUES(?1,?2,?3,'回环支线','self_consistent_loop',1,1)",
        params![timeline, f.project, world],
    );
    insert(db,"INSERT INTO event_times(id,project_id,event_id,timeline_id,time_precision,start_value_json,created_at,updated_at)
        VALUES(?1,?2,?3,?4,'exact','{\"tick\":42}',1,1)",params![time,f.project,event,timeline]);
    insert(db,"INSERT INTO time_relations(id,project_id,source_event_id,target_event_id,timeline_id,relation_type,created_at,updated_at)
        VALUES(?1,?2,?3,?4,?5,'overlaps',1,1)",params![id(),f.project,event,next,timeline]);
    insert(
        db,
        "INSERT INTO causal_loops(id,project_id,name,loop_type,created_at,updated_at)
        VALUES(?1,?2,'灯火回环','bootstrap',1,1)",
        params![loop_id, f.project],
    );
    insert(db,"INSERT INTO causal_loop_events(id,project_id,loop_id,event_id,sequence_order,created_at,updated_at)
        VALUES(?1,?2,?3,?4,0,1,1)",params![id(),f.project,loop_id,event]);
    insert(db,"INSERT INTO character_states(id,project_id,character_id,state_category,state_name,value_type,created_at,updated_at)
        VALUES(?1,?2,?3,'belief','心境','string',1,1)",params![state,f.project,person]);
    insert(db,"INSERT INTO state_changes(id,project_id,event_id,character_id,state_id,before_value_json,after_value_json,
        importance,effective_event_time_id,effective_timeline_id,created_at)
        VALUES(?1,?2,?3,?4,?5,'null','\"hidden-state-value\"',4,?6,?7,1)",
        params![change,f.project,event,person,state,time,timeline]);

    let (asset, version, place, map, board, pin, shot) = (id(), id(), id(), id(), id(), id(), id());
    insert(db,"INSERT INTO assets(id,project_id,asset_type,file_name,relative_path,mime_type,file_size,hash,
        availability_status,created_at,updated_at) VALUES(?1,?2,'image','hidden-source.png','assets/hidden-path.png',
        'image/png',10,?3,'available',1,1)",params![asset,f.project,"2".repeat(64)]);
    insert(
        db,
        "INSERT INTO asset_library_items(asset_id,project_id,title,created_at,updated_at)
        VALUES(?1,?2,'港湾草图',1,1)",
        params![asset, f.project],
    );
    insert(db,"INSERT INTO asset_library_versions(id,asset_id,project_id,file_asset_id,version_no,source_name,created_at)
        VALUES(?1,?2,?3,?2,1,'hidden-source.png',1)",params![version,asset,f.project]);
    insert(db,"INSERT INTO asset_document_links(id,project_id,asset_id,work_id,document_id,usage_role,created_at)
        VALUES(?1,?2,?3,?4,?5,'reference',1)",params![id(),f.project,asset,f.work,f.document]);
    insert(
        db,
        "INSERT INTO lore_entities(id,project_id,world_id,entity_type,name,created_at,updated_at)
        VALUES(?1,?2,?3,'location','东港',1,1)",
        params![place, f.project, world],
    );
    insert(db,"INSERT INTO lore_story_node_usages(id,project_id,lore_entity_id,node_id,work_id,usage_role,created_at)
        VALUES(?1,?2,?3,?4,?5,'location',1)",params![id(),f.project,place,f.node,f.work]);
    insert(db,"INSERT INTO image_maps(id,project_id,world_id,lore_entity_id,asset_id,asset_version_id,name,created_at,updated_at)
        VALUES(?1,?2,?3,?4,?5,?6,'东港图',1,1)",params![map,f.project,world,place,asset,version]);
    insert(db,"INSERT INTO visual_boards(id,project_id,work_id,title,board_type,settings_json,created_at,updated_at)
        VALUES(?1,?2,?3,'场板','storyboard','{}',1,1)",params![board,f.project,f.work]);
    insert(db,"INSERT INTO board_items(id,project_id,board_id,work_id,node_id,asset_id,asset_version_id,x,y,width,height,
        z_index,display_json,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,0,0,200,200,0,'{}',1,1)",
        params![pin,f.project,board,f.work,f.node,asset,version]);
    insert(db,"INSERT INTO production_shots(id,project_id,work_id,title,source_type,source_board_id,source_item_id,
        production_status,brief_json,sort_order,created_at,updated_at) VALUES(?1,?2,?3,'近景','board',?4,?5,'draft','{}',0,1,1)",
        params![shot,f.project,f.work,board,pin]);
    insert(
        db,
        "INSERT INTO shot_asset_pins(shot_id,project_id,asset_id,version_id,usage_role,sort_order)
        VALUES(?1,?2,?3,?4,'keyframe',0)",
        params![shot, f.project, asset, version],
    );

    db.execute_batch("PRAGMA query_only=ON").unwrap();
    let view = f.inspect(Some(&f.document)).unwrap();
    assert_eq!(view, f.inspect(Some(&f.document)).unwrap());
    assert_eq!(view["document"]["revision"], 2);
    let groups = &view["collections"];
    for (name, key, expected) in [
        ("variants", "id", &f.variant),
        ("documentLinks", "documentId", &f.document),
        ("chapterPlacements", "documentId", &f.document),
        ("presentations", "id", &reveal),
        ("eventRelations", "id", &edge),
        ("appearances", "characterId", &person),
        ("stateChanges", "id", &change),
        ("eventTimes", "worldId", &world),
        ("causalLoops", "id", &loop_id),
        ("assetLinks", "assetId", &asset),
        ("maps", "id", &map),
        ("boardPins", "id", &pin),
        ("shots", "id", &shot),
        ("shotAssets", "assetVersionId", &version),
    ] {
        assert_eq!(groups[name]["items"].as_array().unwrap().len(), 1, "{name}");
        assert_eq!(groups[name]["items"][0][key], *expected, "{name}");
    }
    let versions = groups["namedRevisions"]["items"].as_array().unwrap();
    assert!(
        versions
            .iter()
            .any(|row| row["kind"] == "manual" && row["subjectId"] == f.document)
    );
    assert_eq!(groups["presentations"]["items"][0]["revealOrder"], 7);
    assert_eq!(groups["eventTimes"]["items"][0]["startTick"], 42);
    assert_eq!(groups["timeRelations"]["items"][0]["kind"], "overlaps");
    assert_eq!(
        groups["nodeRelations"]["items"][0]["targetNodeId"],
        f.other_node
    );
    let bytes = view.to_string();
    assert!(!bytes.contains("hidden-"));
    assert!(!bytes.contains(&other_event));
    assert_eq!(view["fingerprint"].as_str().unwrap().len(), 64);
    db.execute_batch("PRAGMA query_only=OFF").unwrap();
    // The same immutable frame is pinned in five different roles. The other
    // node and unrelated event must not expand the inspected scope.
    for (table, column, target) in [
        ("asset_story_event_links", "event_id", &event),
        ("asset_character_links", "character_id", &person),
        ("asset_lore_entity_links", "lore_entity_id", &place),
        ("asset_story_event_links", "event_id", &other_event),
    ] {
        insert(db,&format!("INSERT INTO {table}(id,project_id,asset_id,version_id,{column},target_revision,usage_role,created_at)
            VALUES(?1,?2,?3,?4,?5,1,'reference',1)"),params![id(),f.project,asset,version,target]);
    }
    for key in [&f.node, &f.other_node] {
        insert(db,"INSERT INTO asset_story_node_links(id,project_id,asset_id,version_id,work_id,node_id,target_revision,usage_role,created_at)
            VALUES(?1,?2,?3,?4,?5,?6,1,'reference',1)",params![id(),f.project,asset,version,f.work,key]);
    }
    insert(db,"INSERT INTO asset_board_item_links(id,project_id,asset_id,version_id,board_id,board_item_id,target_revision,usage_role,created_at)
        VALUES(?1,?2,?3,?4,?5,?6,1,'reference',1)",params![id(),f.project,asset,version,board,pin]);
    let (marker, layer) = (id(), id());
    insert(
        db,
        "INSERT INTO image_map_layers(id,project_id,map_id,name,sort_order,created_at,updated_at)
        VALUES(?1,?2,?3,'图层',0,1,1)",
        params![layer, f.project, map],
    );
    insert(db,"INSERT INTO image_map_markers(id,project_id,map_id,layer_id,name,geometry_kind,vertices_json,created_at,updated_at)
        VALUES(?1,?2,?3,?4,'码头','point','[[0.3,0.4]]',1,1)",params![marker,f.project,map,layer]);
    for (table, column, target) in [
        ("image_marker_story_event_links", "event_id", &event),
        ("image_marker_character_links", "character_id", &person),
        ("image_marker_story_event_links", "event_id", &other_event),
    ] {
        insert(db,&format!("INSERT INTO {table}(id,project_id,map_id,marker_id,{column},target_revision,usage_role,created_at)
            VALUES(?1,?2,?3,?4,?5,1,'position',1)"),params![id(),f.project,map,marker,target]);
    }
    insert(db,"INSERT INTO image_marker_story_node_links(id,project_id,map_id,marker_id,work_id,node_id,target_revision,usage_role,created_at)
        VALUES(?1,?2,?3,?4,?5,?6,1,'position',1)",params![id(),f.project,map,marker,f.work,f.node]);
    let typed = f.inspect(None).unwrap();
    assert!(!typed.to_string().contains("hidden-"));
    assert!(!typed.to_string().contains(&other_event));
    let references = typed["collections"]["assetLinks"]["items"]
        .as_array()
        .unwrap();
    assert_eq!(references.len(), 6);
    for target in [&person, &event, &place, &pin, &f.node] {
        assert!(references.iter().any(|row| row["targetId"] == *target
            && row["assetVersionId"] == version
            && row["targetRevision"] == 1
            && row["availability"] == "available"));
    }
    let positions = typed["collections"]["maps"]["items"].as_array().unwrap();
    assert_eq!(positions.len(), 3);
    for target in [&person, &event, &f.node] {
        assert!(positions.iter().any(|row| row["targetId"] == *target
            && row["markerId"] == marker
            && row["assetVersionId"] == version
            && row["markerRevision"] == 1));
    }

    insert(
        db,
        "UPDATE story_events SET revision=revision+1,title='改名' WHERE id=?1",
        [&event],
    );
    assert_ne!(
        f.inspect(Some(&f.document)).unwrap()["fingerprint"],
        view["fingerprint"]
    );
    assert!(
        db.execute(
            "UPDATE story_events SET status='archived' WHERE id=?1",
            [&event]
        )
        .is_err()
    );
    insert(
        db,
        "UPDATE event_presentations SET deleted_at=2,updated_at=2,revision=revision+1 WHERE id=?1",
        [&reveal],
    );
    assert_eq!(
        f.inspect(None).unwrap()["collections"]["presentations"]["items"],
        json!([])
    );
    let reduced = f.inspect(None).unwrap();
    for key in ["assetLinks", "maps"] {
        assert!(
            !reduced["collections"][key]["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["targetId"] == event)
        );
    }
    insert(
        db,
        "UPDATE image_map_markers SET archived_at=2,revision=2,updated_at=2 WHERE id=?1",
        [&marker],
    );
    let archived = f.inspect(None).unwrap();
    let lore = &archived["collections"]["maps"]["items"];
    assert_eq!(lore.as_array().unwrap().len(), 1);
    assert_eq!(lore[0]["id"], map);
    assert!(lore[0]["markerId"].is_null());
    insert(
        db,
        "UPDATE story_nodes SET status='archived' WHERE id=?1",
        [&f.node],
    );
    assert!(f.inspect(None).is_err());
}

#[test]
fn pagination_and_explicit_scope_exclude_foreign_or_archived_targets() {
    let mut f = Fixture::new();
    for order in 2..(PAGE + 4) {
        insert(&f.db,"INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at)
            VALUES(?1,?2,?3,?4,'合成场',?5,1,1)",params![id(),f.work,f.template,f.level,order as i64]);
    }
    let first = list_nodes(&f.db, &f.project, &f.work, None).unwrap();
    let next = first["nextAfterNodeId"].as_str().unwrap();
    let second = list_nodes(&f.db, &f.project, &f.work, Some(next)).unwrap();
    assert_eq!(first["nodes"].as_array().unwrap().len(), PAGE);
    assert_eq!(second["nodes"].as_array().unwrap().len(), 4);
    assert_eq!(second["nextAfterNodeId"], Value::Null);
    let unique = [&first, &second]
        .into_iter()
        .flat_map(|page| {
            page["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["id"].as_str().unwrap())
        })
        .collect::<HashSet<_>>();
    assert_eq!(unique.len(), PAGE + 4);
    let sibling = save::create_work(&mut f.db, &f.project, ACTOR, "另一作品", &id()).unwrap();
    assert_eq!(f.inspect(Some(&sibling.document_id)).unwrap_err(), MISSING);
    assert_eq!(
        node(&f.db, &f.project, &sibling.id, &f.node, None).unwrap_err(),
        MISSING
    );
    assert_eq!(
        node(&f.db, &id(), &f.work, &f.node, None).unwrap_err(),
        MISSING
    );
    assert_eq!(f.inspect(Some("C:\\文件")).unwrap_err(), INVALID);
    insert(
        &f.db,
        "UPDATE story_nodes SET deleted_at=2 WHERE id=?1",
        [&f.node],
    );
    assert_eq!(f.inspect(None).unwrap_err(), MISSING);
    insert(
        &f.db,
        "UPDATE works SET archived_at=2 WHERE id=?1",
        [&f.work],
    );
    assert_eq!(
        list_nodes(&f.db, &f.project, &f.work, None).unwrap_err(),
        MISSING
    );
}

#[test]
fn parser_and_boundaries_reject_unrecognized_fields_and_truncate_within_scope() {
    let f = Fixture::new();
    let request = json!({"schemaVersion":1,"environmentId":"development","command":{
        "type":"inspectStoryNode","projectId":f.project,"workId":f.work,"nodeId":f.node,
        "documentId":f.document,
    }});
    assert!(matches!(
        parse(request.to_string().as_bytes()),
        Ok(Call::InspectStoryNode { .. })
    ));
    for field in [
        "actorId",
        "path",
        "sql",
        "token",
        "includeBody",
        "includeLogs",
    ] {
        let mut injected = request.clone();
        injected["command"][field] = json!("untrusted");
        assert_eq!(
            parse(injected.to_string().as_bytes()).err().as_deref(),
            Some(INVALID)
        );
    }
    for _ in 0..(GROUP + 2) {
        insert(
            &f.db,
            "INSERT INTO content_variants(id,node_id,name,created_at,updated_at)
            VALUES(?1,?2,'分支',1,1)",
            params![id(), f.node],
        );
    }
    let view = f.inspect(None).unwrap();
    assert_eq!(view["collections"]["variants"]["truncated"], true);
    assert_eq!(
        view["collections"]["variants"]["items"]
            .as_array()
            .unwrap()
            .len(),
        GROUP
    );
    assert_eq!(
        seal(json!({"size":"X".repeat(MAX_RESPONSE_BYTES)}), "limit").unwrap_err(),
        LIMIT
    );
    let high =
        |revision| seal(json!({"revision":revision}), "legacy").unwrap()["fingerprint"].clone();
    assert_ne!(
        high(9_007_199_254_740_992_i64),
        high(9_007_199_254_740_993_i64)
    );
}
