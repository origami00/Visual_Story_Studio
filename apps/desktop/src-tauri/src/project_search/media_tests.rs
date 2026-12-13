use super::*;

#[test]
fn fixed_media_and_visible_markers_recheck_real_sources_and_work_scope() {
    let mut f = Fixture::new();
    let (world, _, _, _, event, _) = f.seed();
    let frame = crate::maps::tests::asset(&f.db, &f.project, None);
    let pinned = crate::maps::tests::asset(&f.db, &f.project, None);
    let later = crate::maps::tests::asset(&f.db, &f.project, Some(&pinned));
    let foreign = save::create_work(&mut f.db, &f.project, &f.actor, "远岛样本", &id()).unwrap();
    let map = id();
    let layer = id();
    let mark = id();
    let board = id();
    let card = id();
    f.db.execute(
        "UPDATE asset_library_items SET title='桥梁底片',description='海测附图' WHERE asset_id=?1",
        [&pinned.asset_id],
    )
    .unwrap();
    f.db.execute("INSERT INTO image_maps(id,project_id,world_id,asset_id,asset_version_id,name,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,'湾图',0,0)",params![map,f.project,world,frame.asset_id,frame.asset_version_id]).unwrap();
    f.db.execute("INSERT INTO image_map_layers(id,project_id,map_id,name,sort_order,created_at,updated_at) VALUES(?1,?2,?3,'定位',0,0,0)",params![layer,f.project,map]).unwrap();
    f.db.execute("INSERT INTO image_map_markers(id,project_id,map_id,layer_id,name,note,geometry_kind,vertices_json,created_at,updated_at) VALUES(?1,?2,?3,?4,'蓝鹭栈口','🌊\r\n旧桥','point','[[0.42,0.31]]',0,0)",params![mark,f.project,map,layer]).unwrap();
    f.db.execute("INSERT INTO visual_boards(id,project_id,work_id,title,board_type,settings_json,created_at,updated_at) VALUES(?1,?2,?3,'跨岸分镜','storyboard','{}',0,0)",params![board,f.project,f.work.id]).unwrap();
    f.db.execute("INSERT INTO board_items(id,project_id,board_id,work_id,x,y,width,height,z_index,display_json,created_at,updated_at) VALUES(?1,?2,?3,?4,0,0,200,110,0,'{\"title\":\"校尺近景\",\"description\":\"弯桥\",\"private\":\"未公开草案标记\"}',0,0)",params![card,f.project,board,f.work.id]).unwrap();
    let link = id();
    f.db.execute("INSERT INTO image_marker_story_event_links(id,project_id,marker_id,map_id,event_id,target_revision,usage_role,created_at) VALUES(?1,?2,?3,?4,?5,1,'登陆点',0)",params![link,f.project,mark,map,event]).unwrap();
    f.db.execute("INSERT INTO asset_story_event_links(id,project_id,asset_id,version_id,event_id,target_revision,usage_role,created_at) VALUES(?1,?2,?3,?4,?5,1,'初测',0)",params![id(),f.project,pinned.asset_id,pinned.asset_version_id,event]).unwrap();
    f.db.execute("INSERT INTO asset_board_item_links(id,project_id,asset_id,version_id,board_id,board_item_id,target_revision,usage_role,created_at) VALUES(?1,?2,?3,?4,?5,?6,1,'取景',0)",params![id(),f.project,pinned.asset_id,pinned.asset_version_id,board,card]).unwrap();
    let mut query = f.query("蓝鹭栈口", vec![Kind::AssetVersion]);
    query.mode = Mode::Semantic;
    let data = capture(&f.db, query.clone(), &AtomicBool::new(false)).unwrap();
    let hop = data
        .hits
        .iter()
        .find(|h| h.target.id == pinned.asset_version_id)
        .unwrap();
    let via = resolve(&f.db, &data, &hop.id).unwrap();
    let steps = &via.hit.evidence.as_ref().unwrap().steps;
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].target.id, event);
    assert_eq!(
        steps[1].target.context.asset_id.as_deref(),
        Some(pinned.asset_id.as_str())
    );
    assert!(
        !data
            .hits
            .iter()
            .any(|h| h.target.id == later.asset_version_id)
    );
    assert!(
        data.hits
            .iter()
            .any(|h| h.target.id == frame.asset_version_id)
    );
    let card_ref = via.references.iter().find(|r| r.target.id == card).unwrap();
    assert_eq!(
        follow(&f.db, &data, &hop.id, &card_ref.id)
            .unwrap()
            .context
            .board_id
            .as_deref(),
        Some(board.as_str())
    );
    query.filter_work_id = Some(foreign.id);
    assert!(
        capture(&f.db, query.clone(), &AtomicBool::new(false))
            .unwrap()
            .hits
            .is_empty()
    );
    query.filter_work_id = Some(f.work.id.clone());
    let filtered = capture(&f.db, query, &AtomicBool::new(false)).unwrap();
    assert!(
        filtered
            .hits
            .iter()
            .any(|h| h.target.id == pinned.asset_version_id)
    );
    assert!(
        !filtered
            .hits
            .iter()
            .any(|h| h.target.id == frame.asset_version_id)
    );
    for private in [".png", "assets/", "未公开草案标记"] {
        assert!(f.search(private, vec![]).hits.is_empty());
    }
    let literal = f.search("旧桥", vec![Kind::MapMarker]);
    let sel = literal.hits[0].target.selection.as_ref().unwrap();
    assert_eq!((sel.start, sel.end), (3, 5));
    f.db.execute(
        "UPDATE image_marker_story_event_links SET deleted_at=1 WHERE id=?1",
        [&link],
    )
    .unwrap();
    assert_eq!(resolve(&f.db, &data, &hop.id).unwrap_err(), STALE);
    f.db.execute(
        "UPDATE image_map_layers SET visible=0,revision=revision+1 WHERE id=?1",
        [layer],
    )
    .unwrap();
    assert!(resolve(&f.db, &literal, &literal.hits[0].id).is_err());
    assert!(f.search("蓝鹭栈口", vec![Kind::MapMarker]).hits.is_empty());
    f.db.execute(
        "UPDATE visual_boards SET status='archived',revision=revision+1 WHERE id=?1",
        [board],
    )
    .unwrap();
    assert!(f.search("校尺近景", vec![Kind::BoardCard]).hits.is_empty());
}
