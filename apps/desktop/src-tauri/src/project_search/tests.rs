//! Synthetic projects using the complete registered 001–012 SQLite chain.
use super::*;
use crate::{bootstrap, manuscripts::Work, save};
use serde_json::json;
use std::sync::Arc;
fn id() -> String {
    ids::new_id().unwrap()
}
struct Fixture {
    db: Connection,
    _root: tempfile::TempDir,
    project: String,
    actor: String,
    work: Work,
}
impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("search.sqlite");
        let project = id();
        let actor = id();
        bootstrap::initialize(root.path(), &path, &project, "合成搜索").unwrap();
        let mut db = crate::studio_tests::migrate_and_connect(root.path(), &path, &project);
        let work = save::create_work(&mut db, &project, &actor, "合成作品", &id()).unwrap();
        Self {
            db,
            _root: root,
            project,
            actor,
            work,
        }
    }
    fn query(&self, text: &str, kinds: Vec<Kind>) -> Query {
        Query {
            mode: Mode::Literal,
            project_id: self.project.clone(),
            document_id: self.work.document_id.clone(),
            work_id: self.work.id.clone(),
            request_id: id(),
            text: text.into(),
            filter_work_id: None,
            world_id: None,
            kinds,
        }
    }
    fn search(&self, text: &str, kinds: Vec<Kind>) -> Captured {
        capture(&self.db, self.query(text, kinds), &AtomicBool::new(false)).unwrap()
    }
    fn body(&mut self, text: &str) {
        let current =
            crate::manuscripts::get(&self.db, &self.project, &self.work.document_id).unwrap();
        save::save(
            &mut self.db,
            &self.project,
            &self.actor,
            save::Edit {
                document: &current.document_id,
                chapter: Some(&current.chapters[0].id),
                expected: current.revision,
                text,
                command: &id(),
            },
        )
        .unwrap();
        self.work =
            crate::manuscripts::get(&self.db, &self.project, &self.work.document_id).unwrap();
    }
    fn seed(&self) -> (String, String, String, String, String, String) {
        let world = id();
        let lore = id();
        let timeline = id();
        let rule = id();
        let event = id();
        let character = id();
        self.db.execute("INSERT INTO worlds(id,project_id,name,world_type,description,created_at,updated_at) VALUES(?1,?2,'共同灯塔世界','main','共同灯塔规则',0,0)",params![world,self.project]).unwrap();
        self.db.execute("INSERT INTO lore_entities(id,project_id,world_id,entity_type,name,description,metadata_json,created_at,updated_at) VALUES(?1,?2,?3,'地点','共同灯塔港','共同灯塔设定','{\"attributes\":{\"位置\":\"共同灯塔东\"}}',0,0)",params![lore,self.project,world]).unwrap();
        self.db.execute("INSERT INTO lore_work_usages(id,project_id,lore_entity_id,work_id,usage_role,context_note,created_at) VALUES(?1,?2,?3,?4,'setting','指向港口',0)",params![id(),self.project,lore,self.work.id]).unwrap();
        self.db.execute("INSERT INTO story_events(id,project_id,title,description,event_category,importance,narrative_functions_json,created_at,updated_at) VALUES(?1,?2,'共同灯塔来信','共同灯塔事件','发现',3,'[\"共同灯塔转折\"]',0,0)",params![event,self.project]).unwrap();
        self.db.execute("INSERT INTO event_work_links(id,project_id,event_id,work_id,usage_role,adaptation_note,created_at,updated_at) VALUES(?1,?2,?3,?4,'adapted','合成引用',0,0)",params![id(),self.project,event,self.work.id]).unwrap();
        self.db.execute("INSERT INTO characters(id,project_id,name,description,character_type,metadata_json,created_at,updated_at) VALUES(?1,?2,'共同灯塔守望者','共同灯塔人物','person','{\"aliases\":[\"共同灯塔别名\"],\"profile\":{\"愿望\":\"共同灯塔归来\"}}',0,0)",params![character,self.project]).unwrap();
        self.db.execute("INSERT INTO character_work_links(id,project_id,character_id,work_id,usage_role,created_at,updated_at) VALUES(?1,?2,?3,?4,'protagonist',0,0)",params![id(),self.project,character,self.work.id]).unwrap();
        self.db.execute("INSERT INTO lore_character_usages(id,project_id,lore_entity_id,character_id,usage_role,context_note,created_at) VALUES(?1,?2,?3,?4,'home','灯塔住所',0)",params![id(),self.project,lore,character]).unwrap();
        self.db.execute("INSERT INTO timelines(id,project_id,world_id,name,description,time_model,created_at,updated_at) VALUES(?1,?2,?3,'共同灯塔历','共同灯塔时间线','linear',0,0)",params![timeline,self.project,world]).unwrap();
        self.db.execute("INSERT INTO event_times(id,project_id,event_id,timeline_id,time_precision,local_time_label,created_at,updated_at) VALUES(?1,?2,?3,?4,'unknown','共同灯塔元年',0,0)",params![id(),self.project,event,timeline]).unwrap();
        self.db.execute("INSERT INTO setting_rules(id,project_id,rule_scope,rule_set_id,name,description,conditions_json,consequences_json,inheritance_mode,created_at,updated_at) VALUES(?1,?2,'project','physics','共同灯塔法则','共同灯塔规则','{\"if\":\"共同灯塔入夜\"}','{\"then\":\"共同灯塔点亮\"}','inherit',0,0)",params![rule,self.project]).unwrap();
        (world, lore, timeline, rule, event, character)
    }
}
#[test]
fn event_functions_have_independent_utf16_spans_and_reject_reordered_evidence() {
    let f = Fixture::new();
    let (_, _, _, _, event, _) = f.seed();
    let change = |values: Value| {
        f.db.execute(
            "UPDATE story_events SET narrative_functions_json=?1 WHERE id=?2",
            params![values.to_string(), event],
        )
        .unwrap();
    };
    change(json!(["转折引子", "🌊𠮷转折回收"]));
    let before = f.db.total_changes();
    let data = f.search("转折", vec![Kind::StoryEvent]);
    assert_eq!(data.hits.len(), 2);
    for (index, hit) in data.hits.iter().enumerate() {
        let target = resolve(&f.db, &data, &hit.id).unwrap().hit.target;
        let span = target.selection.unwrap();
        assert_eq!(target.id, event);
        assert_eq!(span.field, format!("functions/{index}"));
        assert_eq!((span.start, span.end), (index * 4, index * 4 + 2));
    }
    assert!(f.search("引子\n🌊", vec![Kind::StoryEvent]).hits.is_empty());
    assert_eq!(f.db.total_changes(), before);
    change(json!(["🌊𠮷转折回收", "转折引子"]));
    assert_eq!(resolve(&f.db, &data, &data.hits[1].id).unwrap_err(), STALE);
    // Exercise the largest list allowed by the project schema.
    let tags: Vec<_> = (1..=32).map(|i| format!("第{i}次转折")).collect();
    change(json!(tags));
    let full = f.search("转折", vec![Kind::StoryEvent]);
    assert_eq!(full.hits.len(), 32);
    assert!(
        full.hits
            .iter()
            .any(|hit| hit.field == "functions/31" && hit.before == "第32次")
    );
}

#[test]
fn timeline_model_labels_and_codes_resolve_only_in_their_original_world_and_revision() {
    let f = Fixture::new();
    let (world, _, timeline, _, _, _) = f.seed();
    for (code, label) in [
        ("linear", "线性"),
        ("branching", "分支"),
        ("self_consistent_loop", "自洽循环"),
        ("paradoxical", "悖论"),
        ("custom", "自定义"),
    ] {
        f.db.execute(
            "UPDATE timelines SET time_model=?1 WHERE id=?2",
            params![code, timeline],
        )
        .unwrap();
        for (term, field) in [(code, "timeModel"), (label, "timeModelLabel")] {
            let data = f.search(term, vec![Kind::Timeline]);
            assert_eq!(data.hits.len(), 1);
            let target = resolve(&f.db, &data, &data.hits[0].id).unwrap().hit.target;
            assert_eq!(target.id, timeline);
            assert_eq!(target.context.world_id.as_ref(), Some(&world));
            assert_eq!(target.selection.unwrap().field, field);
        }
    }
    let data = f.search("定义", vec![Kind::Timeline]);
    let hit = &data.hits[0];
    assert_eq!(hit.target.selection.as_ref().unwrap().start, 1);
    f.db.execute(
        "UPDATE timelines SET time_model='linear' WHERE id=?1",
        [&timeline],
    )
    .unwrap();
    assert_eq!(resolve(&f.db, &data, &hit.id).unwrap_err(), STALE);
}

#[test]
fn repeated_chapter_titles_use_native_placements_and_expire_after_reorder() {
    use crate::chapters::{self, ChapterAction, Request};
    let mut f = Fixture::new();
    let edit = |f: &mut Fixture, work: &Work, chapter: &str, action: ChapterAction| {
        chapters::edit(
            &mut f.db,
            &f.project,
            &f.actor,
            Request {
                document: &work.document_id,
                expected: work.revision,
                id: chapter,
                action: &action,
                command: &id(),
            },
        )
        .unwrap()
        .work
    };
    let original = f.work.clone();
    let first = &original.chapters[0].id;
    let title = "🌊𠮷返潮";
    let named = edit(
        &mut f,
        &original,
        first,
        ChapterAction::Rename {
            title: title.into(),
        },
    );
    let both = edit(
        &mut f,
        &named,
        first,
        ChapterAction::Create {
            title: title.into(),
        },
    );
    let second = &both.chapters[1].id;
    let captured = f.search("返潮", vec![Kind::Chapter]);
    assert_eq!(captured.hits.len(), 2);
    for chapter in &both.chapters {
        let hit = captured
            .hits
            .iter()
            .find(|h| Some(&h.target.id) == chapter.section_id.as_ref())
            .unwrap();
        let target = resolve(&f.db, &captured, &hit.id).unwrap().hit.target;
        assert_eq!(target.context.chapter_id.as_ref(), Some(&chapter.id));
        assert_ne!(target.id, chapter.id);
        assert_eq!(target.selection.unwrap().start, 4);
    }
    let moved = edit(&mut f, &both, second, ChapterAction::Move { index: 0 });
    for hit in &captured.hits {
        assert_eq!(resolve(&f.db, &captured, &hit.id).unwrap_err(), STALE);
    }
    edit(&mut f, &moved, second, ChapterAction::Archive);
    let live = f.search("返潮", vec![Kind::Chapter]);
    assert_eq!(live.hits.len(), 1);
    assert_eq!(live.hits[0].target.context.chapter_id.as_ref(), Some(first));
}

#[test]
fn screenplay_search_binds_the_exact_item_even_with_repeated_lines() {
    let mut f = Fixture::new();
    let script = crate::screenplay::create(
        &mut f.db,
        &f.project,
        &f.actor,
        &f.work.id,
        "合成台本",
        &id(),
    )
    .unwrap();
    let mut first = script.lines[0].clone();
    first.text = "🌊\r\n同一句台词".into();
    let mut second = first.clone();
    second.key = id();
    let request = crate::screenplay::Request {
        kind: script.kind,
        project_id: f.project.clone(),
        work_id: f.work.id.clone(),
        document_id: script.document_id.clone(),
        expected_revision: script.revision,
        command_id: id(),
        lines: vec![first, second.clone()],
    };
    crate::screenplay::save(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let before = f.db.total_changes();
    let data = f.search("同一句台词", vec![Kind::Text]);
    assert_eq!(data.hits.len(), 2);
    let hit = data
        .hits
        .iter()
        .find(|h| h.target.context.screenplay_key.as_deref() == Some(second.key.as_str()))
        .unwrap();
    let checked = resolve(&f.db, &data, &hit.id).unwrap().hit.target;
    let context = &checked.context;
    assert_eq!(context.screenplay_paragraph, Some(2));
    assert_eq!(context.chapter_id.as_ref(), Some(&checked.id));
    assert_eq!(context.document_id.as_ref(), Some(&script.document_id));
    assert_eq!(checked.selection.unwrap().start, 3);
    assert_eq!(f.db.total_changes(), before);
    // Unchanged words and revisions must not hide an occurrence substitution.
    assert_eq!(
        f.db.execute(
            "UPDATE content_blocks SET content_json=json_set(content_json,'$.key',?1) WHERE id=?2",
            params![id(), context.block_id],
        )
        .unwrap(),
        1
    );
    assert_eq!(resolve(&f.db, &data, &hit.id).unwrap_err(), STALE);
}
#[test]
fn resolves_exact_unicode_lf_identity_and_rejects_stale_projection() {
    let mut f = Fixture::new();
    f.body("🌊e\u{301}\r\n甲\r乙共同灯塔🌙尾");
    let before = f.db.total_changes();
    let data = f.search("共同灯塔", vec![Kind::Text]);
    assert_eq!(data.hits.len(), 1);
    let hit = &data.hits[0];
    let selection = hit.target.selection.as_ref().unwrap();
    assert_eq!((selection.start, selection.end), (8, 12));
    assert_eq!(hit.before, "🌊e\u{301}\n甲\n乙");
    let resolved = resolve(&f.db, &data, &hit.id).unwrap();
    assert_eq!(
        resolved.hit.target.context.document_id.as_deref(),
        Some(f.work.document_id.as_str())
    );
    assert_eq!(
        resolved.hit.target.context.block_id.as_deref(),
        Some(f.work.chapters[0].block_id.as_str())
    );
    assert_eq!(resolved.hit.target.sha256, hit.target.sha256);
    assert!(
        resolved
            .references
            .iter()
            .any(|r| r.target.kind == Kind::Document)
    );
    let doc = resolved
        .references
        .iter()
        .find(|r| r.target.kind == Kind::Document)
        .unwrap();
    assert_eq!(
        follow(&f.db, &data, &hit.id, &doc.id).unwrap().id,
        f.work.document_id
    );
    assert_eq!(origin(&f.db, &data).unwrap().id, f.work.document_id);
    assert_eq!(before, f.db.total_changes());
    // A malformed external writer that forgot to advance revision is still caught.
    f.db.execute(
        "UPDATE content_blocks SET content_json=?1 WHERE id=?2",
        params![
            json!({"text":"共同灯塔已移动"}).to_string(),
            f.work.chapters[0].block_id
        ],
    )
    .unwrap();
    assert_eq!(resolve(&f.db, &data, &hit.id).unwrap_err(), STALE);
    assert_eq!(data.page(0).unwrap().hits[0].before, "🌊e\u{301}\n甲\n乙");
}
#[test]
fn covers_canonical_domains_filters_and_live_reference_edges() {
    let mut f = Fixture::new();
    f.body("共同灯塔正文");
    let (world, lore, timeline, _, event, character) = f.seed();
    let before = f.db.total_changes();
    let data = f.search("共同灯塔", vec![]);
    for kind in [
        Kind::Text,
        Kind::StoryEvent,
        Kind::Character,
        Kind::LoreEntity,
        Kind::World,
        Kind::Timeline,
        Kind::SettingRule,
    ] {
        assert!(data.hits.iter().any(|h| h.target.kind == kind), "{kind:?}");
    }
    for hit in &data.hits {
        resolve(&f.db, &data, &hit.id).unwrap();
    }
    assert_eq!(before, f.db.total_changes());
    let hit = data.hits.iter().find(|h| h.target.id == lore).unwrap();
    let refs = resolve(&f.db, &data, &hit.id).unwrap().references;
    let link = refs.iter().find(|r| r.target.id == f.work.id).unwrap();
    assert_eq!(
        follow(&f.db, &data, &hit.id, &link.id).unwrap().id,
        f.work.id
    );
    f.db.execute(
        "UPDATE lore_work_usages SET context_note='改变的引用语境' WHERE lore_entity_id=?1",
        [&lore],
    )
    .unwrap();
    assert_eq!(
        follow(&f.db, &data, &hit.id, &link.id).unwrap_err(),
        MISSING
    );
    let mut query = f.query("共同灯塔", vec![]);
    query.filter_work_id = Some(f.work.id.clone());
    query.world_id = Some(world.clone());
    let selected = capture(&f.db, query, &AtomicBool::new(false)).unwrap();
    for target in [&timeline, &event, &character, &lore] {
        assert!(selected.hits.iter().any(|h| &h.target.id == target));
    }
    f.db.execute(
        "UPDATE story_events SET status='archived' WHERE id=?1",
        [&event],
    )
    .unwrap();
    let mut q = f.query("共同灯塔", vec![Kind::StoryEvent, Kind::Timeline]);
    q.filter_work_id = Some(f.work.id.clone());
    assert!(
        capture(&f.db, q, &AtomicBool::new(false))
            .unwrap()
            .hits
            .is_empty()
    );
    f.db.execute("UPDATE worlds SET status='archived' WHERE id=?1", [world])
        .unwrap();
    assert!(
        resolve(
            &f.db,
            &selected,
            &selected
                .hits
                .iter()
                .find(|h| h.target.id == lore)
                .unwrap()
                .id
        )
        .is_err()
    );
}
#[test]
fn bounded_pages_oversize_long_line_and_cancellation_release_text() {
    let mut f = Fixture::new();
    f.body(&format!(
        "{}共同灯塔{}",
        "🌊".repeat(150_000),
        "尾".repeat(150_000)
    ));
    let data = f.search("共同灯塔", vec![Kind::Text]);
    assert_eq!(data.hits[0].before.chars().count(), 80);
    assert_eq!(data.hits[0].after.chars().count(), 80);
    assert_eq!(
        data.hits[0].target.selection.as_ref().unwrap().start,
        300_000
    );
    resolve(&f.db, &data, &data.hits[0].id).unwrap();
    let state = runtime::SearchState::default();
    let ticket = state.begin(&f.project, &data.query.request_id).unwrap();
    let page = state.publish(&ticket, data).unwrap();
    let data = state.get(&f.project, &page.snapshot_id).unwrap();
    let weak = Arc::downgrade(&data);
    drop(data);
    state.cancel(&f.project, &page.request_id).unwrap();
    assert_eq!(state.cached(), 0);
    assert!(weak.upgrade().is_none());
    assert!(
        state
            .publish(&ticket, f.search("共同灯塔", vec![Kind::Text]))
            .is_err()
    );
    drop(ticket);
    assert_eq!(
        capture(&f.db, f.query("共同灯塔", vec![]), &AtomicBool::new(true))
            .err()
            .unwrap(),
        CANCELLED
    );
    f.db.execute(
        "UPDATE content_blocks SET content_json=?1 WHERE id=?2",
        params![
            json!({"text":"共同灯塔".repeat(800_000)}).to_string(),
            f.work.chapters[0].block_id
        ],
    )
    .unwrap();
    let data = f.search("共同灯塔", vec![Kind::Text]);
    assert!(data.hits.is_empty());
    assert_eq!(data.skipped, 1);
    let tx = f.db.unchecked_transaction().unwrap();
    for _ in 0..510 {
        tx.execute("INSERT INTO characters(id,project_id,name,character_type,created_at,updated_at) VALUES(?1,?2,'共同灯塔','person',0,0)",params![id(),f.project]).unwrap();
    }
    tx.commit().unwrap();
    let data = f.search("共同灯塔", vec![Kind::Character]);
    assert_eq!(data.hits.len(), MAX_HITS);
    assert!(data.limited);
    let mut count = 0;
    let mut offset = 0;
    loop {
        let page = data.page(offset).unwrap();
        assert!(page.hits.len() <= PAGE);
        count += page.hits.len();
        if let Some(next) = page.next_offset {
            offset = next
        } else {
            break;
        }
    }
    assert_eq!(count, MAX_HITS);
    assert!(data.page(1).is_err());
    let ticket = state.begin(&f.project, &data.query.request_id).unwrap();
    let page = state.publish(&ticket, data).unwrap();
    drop(ticket);
    assert_eq!(state.cached(), 1);
    state.release(&f.project, &page.snapshot_id).unwrap();
    assert_eq!(state.cached(), 0);
    let data = f.search("共同灯塔", vec![Kind::Character]);
    let ticket = state.begin(&f.project, &data.query.request_id).unwrap();
    state.publish(&ticket, data).unwrap();
    let other = state.begin(&id(), &id()).unwrap();
    assert_eq!(state.cached(), 0);
    assert!(ticket.flag.load(Ordering::Acquire));
    drop(other);
}
#[test]
fn searches_structure_empty_variants_screenplay_and_optional_annotations() {
    let mut f = Fixture::new();
    f.body("甲共同灯塔乙");
    let template = id();
    let level = id();
    let node = id();
    let variant = id();
    let empty = id();
    let block = id();
    let occurrence = id();
    let placement = id();
    let link = id();
    let section = id();
    f.db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?1,?2,'合成模板',0,0)",params![template,f.project]).unwrap();
    f.db.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,created_at,updated_at) VALUES(?1,?2,0,'场',0,0)",params![level,template]).unwrap();
    f.db.execute(
        "UPDATE works SET structure_template_id=?1 WHERE id=?2",
        params![template, f.work.id],
    )
    .unwrap();
    f.db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,metadata_json,created_at,updated_at) VALUES(?1,?2,?3,?4,'共同灯塔骨架','{\"attributes\":{\"视角\":\"共同灯塔船长\"},\"scene\":{\"goal\":\"共同灯塔求救\",\"clues\":[{\"id\":\"not-authored-id\",\"text\":\"共同灯塔伏笔\",\"targetId\":null}]}}',0,0)",params![node,f.work.id,template,level]).unwrap();
    for (i, v) in [&variant, &empty].into_iter().enumerate() {
        f.db.execute("INSERT INTO content_variants(id,node_id,name,created_at,updated_at) VALUES(?1,?2,?3,0,0)",params![v,node,if i==0{"剧本版"}else{"共同灯塔空变体"}]).unwrap();
    }
    f.db.execute("INSERT INTO content_block_types(type_key,display_name,created_at,updated_at) VALUES('vss.screenplay.dialogue.v1','对白',0,0)",[]).unwrap();
    f.db.execute("INSERT INTO content_blocks(id,origin_variant_id,owner_variant_id,block_type,content_json,created_at,updated_at) VALUES(?1,?2,?2,'vss.screenplay.dialogue.v1',?3,0,0)",params![block,variant,json!({"kind":"dialogue","text":"🌊共同灯塔对白","speech":{"characterId":id(),"characterNameSnapshot":"共同灯塔船长","parenthetical":"共同灯塔低声"}}).to_string()]).unwrap();
    f.db.execute("INSERT INTO content_variant_items(id,variant_id,content_block_id,inclusion_mode,created_at,updated_at) VALUES(?1,?2,?3,'owned',0,0)",params![occurrence,variant,block]).unwrap();
    f.db.execute("INSERT INTO document_sections(id,document_id,title,sort_order,created_at,updated_at) VALUES(?1,?2,'共同灯塔章节',1,0,0)",params![section,f.work.document_id]).unwrap();
    f.db.execute("INSERT INTO document_node_links(id,document_id,node_id,content_variant_id,created_at,updated_at) VALUES(?1,?2,?3,?4,0,0)",params![link,f.work.document_id,node,variant]).unwrap();
    f.db.execute("INSERT INTO document_items(id,document_id,section_id,item_type,variant_id,content_variant_item_id,document_node_link_id,sort_order,created_at,updated_at) VALUES(?1,?2,?3,'variant_content',?4,?5,?6,0,0,0)",params![placement,f.work.document_id,section,variant,occurrence,link]).unwrap();
    // Optional-provider fixture only on older baselines. Integrated 013+
    // projects exercise their actual registered Comment / ContentAnchor tables.
    if !providers::comments(&f.db).unwrap() {
        f.db.execute_batch("CREATE TABLE comments(id TEXT PRIMARY KEY,project_id TEXT,target_entity_type TEXT,target_entity_id TEXT,comment_type TEXT,body TEXT,status TEXT,source TEXT,author_id TEXT,created_at INTEGER,updated_at INTEGER,revision INTEGER);CREATE TABLE content_anchors(id TEXT PRIMARY KEY,comment_id TEXT,document_id TEXT,document_item_id TEXT,content_block_id TEXT,anchor_type TEXT,anchor_data_json TEXT,status TEXT,revision INTEGER,fingerprint_sha256 TEXT,context_snapshot TEXT,created_at INTEGER,updated_at INTEGER);").unwrap();
    }
    let comment = id();
    f.db.execute(
        "INSERT INTO comments(id,project_id,target_entity_type,target_entity_id,comment_type,body,status,source,author_id,created_at,updated_at,revision) VALUES(?1,?2,'document',?3,'author_note','共同灯塔批注','open','user',?4,0,0,1)",
        params![comment, f.project, f.work.document_id,f.actor],
    )
    .unwrap();
    let anchor = json!({"schema":1,"start":1,"quote":"共同灯塔","prefix":"甲","suffix":"乙","block_revision":f.work.chapters[0].block_revision,"body_sha256":digest("甲共同灯塔乙")});
    let fingerprint=digest(serde_jcs::to_vec(&json!({"chapter":f.work.chapters[0].id,"block":f.work.chapters[0].block_id,"anchor":anchor})).unwrap());
    f.db.execute(
        "INSERT INTO content_anchors(id,comment_id,document_id,document_item_id,content_block_id,anchor_type,anchor_data_json,status,revision,fingerprint_sha256,context_snapshot,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,'text_range',?6,'attached',1,?7,'甲共同灯塔乙',0,0)",
        params![
            id(),
            comment,
            f.work.document_id,
            f.work.chapters[0].id,
            f.work.chapters[0].block_id,
            anchor.to_string(),
            fingerprint
        ],
    )
    .unwrap();
    let before = f.db.total_changes();
    let data = f.search("共同灯塔", vec![]);
    for kind in [
        Kind::StoryNode,
        Kind::Chapter,
        Kind::ContentVariant,
        Kind::Text,
        Kind::Comment,
    ] {
        assert!(data.hits.iter().any(|h| h.target.kind == kind));
    }
    for hit in &data.hits {
        resolve(&f.db, &data, &hit.id).unwrap();
    }
    assert_eq!(before, f.db.total_changes());
    let comment_hit = data.hits.iter().find(|h| h.target.id == comment).unwrap();
    assert_eq!(
        comment_hit.target.context.chapter_id.as_ref(),
        Some(&f.work.chapters[0].id)
    );
    let comment_refs = resolve(&f.db, &data, &comment_hit.id).unwrap().references;
    let body_ref = comment_refs
        .iter()
        .find(|r| r.target.kind == Kind::Text)
        .unwrap();
    assert_eq!(body_ref.target.selection.as_ref().unwrap().start, 1);
    assert_eq!(
        follow(&f.db, &data, &comment_hit.id, &body_ref.id)
            .unwrap()
            .selection
            .unwrap()
            .text,
        "共同灯塔"
    );
    f.db.execute(
        "UPDATE content_anchors SET status='orphaned',revision=revision+1 WHERE comment_id=?1",
        [&comment],
    )
    .unwrap();
    assert_eq!(resolve(&f.db, &data, &comment_hit.id).unwrap_err(), STALE);
    assert!(
        data.hits
            .iter()
            .any(|h| h.target.id == empty && h.target.occurrence.is_none())
    );
    assert!(data.hits.iter().any(|h| h.target.id == variant
        && h.target.occurrence.as_ref() == Some(&occurrence)
        && h.field == "text"));
    assert!(
        data.hits
            .iter()
            .any(|h| h.target.id == placement && h.field == "speech/parenthetical")
    );
    assert!(
        f.search("not-authored-id", vec![Kind::StoryNode])
            .hits
            .is_empty()
    );
    let hit = data.hits.iter().find(|h| h.target.id == placement).unwrap();
    let refs = resolve(&f.db, &data, &hit.id).unwrap().references;
    let dest = refs.iter().find(|r| r.target.id == node).unwrap();
    f.db.execute(
        "UPDATE story_nodes SET title='更新骨架',revision=revision+1 WHERE id=?1",
        [&node],
    )
    .unwrap();
    assert_eq!(
        follow(&f.db, &data, &hit.id, &dest.id).unwrap_err(),
        MISSING
    );
}
/// Local stdio adapter for the actual-SQLite React test, deliberately ignored
/// in routine unit runs. It has no production command registration or listener.
#[test]
#[ignore]
fn bridge() {
    use std::io::{self, BufRead, Write};
    let mut f = Fixture::new();
    f.body("🌊甲\r\n共同灯塔正文尾");
    let (_, lore, _, _, _, character) = f.seed();
    let related_work =
        save::create_work(&mut f.db, &f.project, &f.actor, "异乡归途", &id()).unwrap();
    f.db.execute("INSERT INTO character_work_links(id,project_id,character_id,work_id,usage_role,display_name,role_description,created_at,updated_at) VALUES(?1,?2,?3,?4,'visitor','海上旅人','以别名出现的同一人物',0,0)",params![id(),f.project,character,related_work.id]).unwrap();
    let other_world = id();
    let other_lore = id();
    let semantic_edge = id();
    f.db.execute("INSERT INTO worlds(id,project_id,name,world_type,created_at,updated_at) VALUES(?1,?2,'平行海岸','parallel',0,0)",params![other_world,f.project]).unwrap();
    f.db.execute("INSERT INTO lore_entities(id,project_id,world_id,entity_type,name,created_at,updated_at) VALUES(?1,?2,?3,'地点','异乡港',0,0)",params![other_lore,f.project,other_world]).unwrap();
    f.db.execute("INSERT INTO lore_relations(id,project_id,source_entity_id,target_entity_id,relation_type,description,created_at,updated_at) VALUES(?1,?2,?3,?4,'对应地点','正式记录的跨世界对应',0,0)",params![semantic_edge,f.project,lore,other_lore]).unwrap();
    let state = runtime::SearchState::default();
    println!(
        "VSS_SEARCH_BRIDGE {}",
        json!({"ready":true,"scope":{"projectId":f.project,"documentId":f.work.document_id,"workId":f.work.id,"relatedWorkId":related_work.id,"otherWorldId":other_world,"characterId":character}})
    );
    io::stdout().flush().unwrap();
    for line in io::stdin().lock().lines() {
        let line = line.unwrap();
        let call: Value = serde_json::from_str(&line).unwrap();
        let args = &call["args"];
        let cmd = call["command"].as_str().unwrap();
        let result: Result<Value, String> = (|| {
            Ok(match cmd {
                "catalog" => serde_json::to_value(catalog(
                    &f.db,
                    &serde_json::from_value(args.clone()).unwrap(),
                )?)
                .unwrap(),
                "search" => {
                    let query: Query = serde_json::from_value(args.clone()).unwrap();
                    let ticket = state.begin(&query.project_id, &query.request_id)?;
                    let _guard = state.attach(&ticket, &f.db)?;
                    let data = capture(&f.db, query, &ticket.flag)?;
                    serde_json::to_value(state.publish(&ticket, data)?).unwrap()
                }
                "page" => {
                    let data = state.get(&f.project, args["snapshotId"].as_str().unwrap())?;
                    serde_json::to_value(data.page(args["offset"].as_u64().unwrap() as usize)?)
                        .unwrap()
                }
                "resolve" | "follow" | "origin" => {
                    let data = state.get(&f.project, args["snapshotId"].as_str().unwrap())?;
                    match cmd {
                        "resolve" => serde_json::to_value(resolve(
                            &f.db,
                            &data,
                            args["hitId"].as_str().unwrap(),
                        )?)
                        .unwrap(),
                        "follow" => serde_json::to_value(follow(
                            &f.db,
                            &data,
                            args["hitId"].as_str().unwrap(),
                            args["referenceId"].as_str().unwrap(),
                        )?)
                        .unwrap(),
                        _ => serde_json::to_value(origin(&f.db, &data)?).unwrap(),
                    }
                }
                "cancel" => json!(state.cancel(&f.project, args["requestId"].as_str().unwrap())?),
                "release" => {
                    state.release(&f.project, args["snapshotId"].as_str().unwrap())?;
                    Value::Null
                }
                "changeBody" => {
                    f.body("共同灯塔变化后的正文");
                    Value::Null
                }
                "changeSemanticEdge" => {
                    f.db.execute(
                        "UPDATE lore_relations SET status='archived' WHERE id=?1",
                        [&semantic_edge],
                    )
                    .unwrap();
                    Value::Null
                }
                "cacheCount" => json!(state.cached()),
                _ => return Err("UNSUPPORTED_TEST_COMMAND".into()),
            })
        })();
        let reply = match result {
            Ok(value) => json!({"id":call["id"],"value":value}),
            Err(error) => json!({"id":call["id"],"error":error}),
        };
        println!("VSS_SEARCH_BRIDGE {reply}");
        io::stdout().flush().unwrap();
    }
}
#[test]
fn cancellation_interrupts_only_attached_read_and_never_the_next_writer() {
    let db = Connection::open_in_memory().unwrap();
    let state = runtime::SearchState::default();
    let project = id();
    let request = id();
    let ticket = state.begin(&project, &request).unwrap();
    let attached = state.attach(&ticket, &db).unwrap();
    let other = state.clone();
    let project2 = project.clone();
    let request2 = request.clone();
    let canceller = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        other.cancel(&project2, &request2).unwrap();
    });
    let read=db.query_row("WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<1000000000) SELECT sum(x) FROM n",[],|row|row.get::<_,i64>(0));
    assert!(
        matches!(read,Err(rusqlite::Error::SqliteFailure(error,_)) if error.code==rusqlite::ErrorCode::OperationInterrupted)
    );
    canceller.join().unwrap();
    drop(attached);
    state.cancel(&project, &request).unwrap();
    db.execute_batch(
        "CREATE TABLE future_write(value TEXT);INSERT INTO future_write VALUES('合成后续写入');",
    )
    .unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM future_write", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}
#[test]
fn excessive_json_structure_is_reported_as_partial_before_projection() {
    let f = Fixture::new();
    let (_, _, _, _, _, character) = f.seed();
    let metadata = json!({"profile":{"large":vec!["共同灯塔";20000]}}).to_string();
    f.db.execute(
        "UPDATE characters SET metadata_json=?1 WHERE id=?2",
        params![metadata, character],
    )
    .unwrap();
    let data = f.search("共同灯塔", vec![Kind::Character]);
    assert!(data.hits.is_empty());
    assert_eq!(data.skipped, 1);
    assert!(!data.limited);
}
#[test]
fn references_include_direction_and_reject_changed_edge_semantics() {
    let f = Fixture::new();
    let (_, _, _, _, event, _) = f.seed();
    let other = id();
    let edge = id();
    f.db.execute("INSERT INTO story_events(id,project_id,title,description,event_category,importance,narrative_functions_json,created_at,updated_at) VALUES(?1,?2,'共同灯塔后续','后续事实','发现',3,'[]',0,0)",params![other,f.project]).unwrap();
    f.db.execute("INSERT INTO event_relations(id,project_id,source_event_id,target_event_id,relation_type,description,is_canonical,created_at,updated_at) VALUES(?1,?2,?3,?4,'causes','合成关系语境',0,0,0)",params![edge,f.project,event,other]).unwrap();
    let data = f.search("共同灯塔", vec![Kind::StoryEvent]);
    let hit = data.hits.iter().find(|h| h.target.id == event).unwrap();
    let refs = resolve(&f.db, &data, &hit.id).unwrap().references;
    let reference = refs.iter().find(|r| r.target.id == other).unwrap();
    assert_eq!(reference.context, "出向 causes · 合成关系语境");
    assert_eq!(
        follow(&f.db, &data, &hit.id, &reference.id).unwrap().id,
        other
    );
    f.db.execute(
        "UPDATE event_relations SET relation_type='contradicts' WHERE id=?1",
        [edge],
    )
    .unwrap();
    assert_eq!(
        follow(&f.db, &data, &hit.id, &reference.id).unwrap_err(),
        MISSING
    );
}
#[test]
fn semantic_alias_paths_cross_works_and_worlds_only_through_recorded_links() {
    let mut f = Fixture::new();
    let (world, lore, _, _, _, character) = f.seed();
    let second = save::create_work(&mut f.db, &f.project, &f.actor, "第二部异乡", &id()).unwrap();
    f.db.execute("INSERT INTO character_work_links(id,project_id,character_id,work_id,usage_role,role_description,created_at,updated_at) VALUES(?1,?2,?3,?4,'visitor','以别名出现的同一人物',0,0)",params![id(),f.project,character,second.id]).unwrap();
    let other_world = id();
    let other_lore = id();
    f.db.execute("INSERT INTO worlds(id,project_id,name,world_type,created_at,updated_at) VALUES(?1,?2,'异世界','parallel',0,0)",params![other_world,f.project]).unwrap();
    f.db.execute("INSERT INTO lore_entities(id,project_id,world_id,entity_type,name,created_at,updated_at) VALUES(?1,?2,?3,'地点','异乡港',0,0)",params![other_lore,f.project,other_world]).unwrap();
    f.db.execute("INSERT INTO lore_relations(id,project_id,source_entity_id,target_entity_id,relation_type,description,created_at,updated_at) VALUES(?1,?2,?3,?4,'对应地点','正式记录的跨世界对应',0,0)",params![id(),f.project,lore,other_lore]).unwrap();
    let mut query = f.query("共同灯塔别名", vec![]);
    query.mode = Mode::Semantic;
    let before = f.db.total_changes();
    let data = capture(&f.db, query, &AtomicBool::new(false)).unwrap();
    let hit = data.hits.iter().find(|h| h.target.id == second.id).unwrap();
    let evidence = hit.evidence.as_ref().unwrap();
    assert_eq!(evidence.seed.target.id, character);
    assert!(evidence.seed.field.starts_with("aliases/"));
    assert_eq!(evidence.steps.len(), 1);
    assert_eq!(evidence.steps[0].context, "以别名出现的同一人物");
    assert_eq!(
        resolve(&f.db, &data, &hit.id).unwrap().hit.target.id,
        second.id
    );
    assert_eq!(before, f.db.total_changes());
    let mut query = f.query("共同灯塔港", vec![Kind::LoreEntity, Kind::World]);
    query.mode = Mode::Semantic;
    let cross = capture(&f.db, query.clone(), &AtomicBool::new(false)).unwrap();
    let hit = cross
        .hits
        .iter()
        .find(|h| h.target.id == other_world)
        .unwrap();
    assert_eq!(hit.evidence.as_ref().unwrap().steps.len(), 2);
    resolve(&f.db, &cross, &hit.id).unwrap();
    query.world_id = Some(world);
    let filtered = capture(&f.db, query, &AtomicBool::new(false)).unwrap();
    assert!(
        !filtered
            .hits
            .iter()
            .any(|h| h.target.id == other_world || h.target.id == other_lore)
    );
    f.db.execute(
        "UPDATE characters SET metadata_json='{}',revision=revision+1 WHERE id=?1",
        [character],
    )
    .unwrap();
    assert_eq!(
        resolve(
            &f.db,
            &data,
            &data
                .hits
                .iter()
                .find(|h| h.target.id == second.id)
                .unwrap()
                .id
        )
        .unwrap_err(),
        STALE
    );
}
#[test]
fn semantic_paths_reject_changed_relations_and_do_not_invent_same_name_associations() {
    let f = Fixture::new();
    let (_, lore, _, _, _, _) = f.seed();
    let unrelated = id();
    f.db.execute("INSERT INTO characters(id,project_id,name,character_type,created_at,updated_at) VALUES(?1,?2,'共同灯塔港','person',0,0)",params![unrelated,f.project]).unwrap();
    let mut query = f.query("共同灯塔设定", vec![Kind::Character]);
    query.mode = Mode::Semantic;
    let data = capture(&f.db, query, &AtomicBool::new(false)).unwrap();
    assert!(!data.hits.iter().any(|h| h.target.id == unrelated));
    let hit = data
        .hits
        .iter()
        .find(|h| {
            h.evidence
                .as_ref()
                .is_some_and(|e| e.seed.target.id == lore)
        })
        .unwrap();
    let before = resolve(&f.db, &data, &hit.id).unwrap();
    assert!(before.hit.evidence.is_some());
    f.db.execute(
        "UPDATE lore_character_usages SET context_note='改变语境' WHERE lore_entity_id=?1",
        [lore],
    )
    .unwrap();
    assert_eq!(resolve(&f.db, &data, &hit.id).unwrap_err(), STALE);
}
#[test]
fn cancel_and_release_invalidate_inflight_snapshot_leases() {
    let f = Fixture::new();
    let state = runtime::SearchState::default();
    let data = f.search("合成", vec![Kind::Work]);
    let ticket = state.begin(&f.project, &data.query.request_id).unwrap();
    let page = state.publish(&ticket, data).unwrap();
    drop(ticket);
    let data = state.get(&f.project, &page.snapshot_id).unwrap();
    {
        let _reader = state.reader(&data, &f.db).unwrap();
    }
    assert!(!data.cancelled.load(Ordering::Acquire));
    assert!(data.page(0).is_ok());
    let reader = state.reader(&data, &f.db).unwrap();
    state.cancel(&f.project, &page.request_id).unwrap();
    assert_eq!(data.page(0).unwrap_err(), CANCELLED);
    assert_eq!(
        resolve(&f.db, &data, &data.hits[0].id).unwrap_err(),
        CANCELLED
    );
    drop(reader);
    assert!(state.reader(&data, &f.db).is_err());
    let data = f.search("合成", vec![Kind::Work]);
    let ticket = state.begin(&f.project, &data.query.request_id).unwrap();
    let page = state.publish(&ticket, data).unwrap();
    drop(ticket);
    let data = state.get(&f.project, &page.snapshot_id).unwrap();
    let _reader = state.reader(&data, &f.db).unwrap();
    state.release(&f.project, &page.snapshot_id).unwrap();
    assert!(data.cancelled.load(Ordering::Acquire));
    assert!(data.page(0).is_err());
}
#[test]
fn semantic_work_display_name_has_its_own_usage_evidence_and_scope() {
    let f = Fixture::new();
    let (_, _, _, _, _, character) = f.seed();
    let usage: String =
        f.db.query_row(
            "SELECT id FROM character_work_links WHERE character_id=?1",
            [&character],
            |row| row.get(0),
        )
        .unwrap();
    f.db.execute(
        "UPDATE character_work_links SET display_name='海上旅人' WHERE id=?1",
        [&usage],
    )
    .unwrap();
    let mut query = f.query("海上旅人", vec![Kind::Document]);
    query.mode = Mode::Semantic;
    let data = capture(&f.db, query, &AtomicBool::new(false)).unwrap();
    let hit = data
        .hits
        .iter()
        .find(|h| h.target.id == f.work.document_id)
        .unwrap();
    let seed = &hit.evidence.as_ref().unwrap().seed;
    assert_eq!(seed.target.id, character);
    assert_eq!(seed.target.occurrence.as_ref(), Some(&usage));
    assert_eq!(seed.target.context.usage_revision, Some(1));
    assert_eq!(seed.field, "workDisplayName");
    resolve(&f.db, &data, &hit.id).unwrap();
    f.db.execute("UPDATE character_work_links SET display_name='更新的作品别名',revision=revision+1 WHERE id=?1",[usage]).unwrap();
    assert_eq!(resolve(&f.db, &data, &hit.id).unwrap_err(), STALE);
}
#[test]
fn semantic_temporal_and_cross_world_paths_need_live_explicit_facts() {
    let f = Fixture::new();
    let (world, _, timeline, _, event, _) = f.seed();
    let other_world = id();
    let other_timeline = id();
    let other_event = id();
    let temporal = id();
    let transfer = id();
    f.db.execute("INSERT INTO worlds(id,project_id,name,world_type,created_at,updated_at) VALUES(?1,?2,'平行海岸','parallel',0,0)",params![other_world,f.project]).unwrap();
    f.db.execute("INSERT INTO timelines(id,project_id,world_id,name,time_model,created_at,updated_at) VALUES(?1,?2,?3,'海岸时间线','branching',0,0)",params![other_timeline,f.project,other_world]).unwrap();
    f.db.execute("INSERT INTO story_events(id,project_id,title,description,event_category,importance,narrative_functions_json,created_at,updated_at) VALUES(?1,?2,'抵达海岸','独立事件','抵达',1,'[]',0,0)",params![other_event,f.project]).unwrap();
    let mut query = f.query("共同灯塔来信", vec![Kind::StoryEvent]);
    query.mode = Mode::Semantic;
    let before = capture(&f.db, query.clone(), &AtomicBool::new(false)).unwrap();
    assert!(!before.hits.iter().any(|h| h.target.id == other_event));
    f.db.execute("INSERT INTO time_relations(id,project_id,source_event_id,target_event_id,timeline_id,relation_type,description,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,'before','有记录的先后',0,0)",params![temporal,f.project,event,other_event,timeline]).unwrap();
    f.db.execute("INSERT INTO timeline_transfers(id,project_id,source_world_id,source_timeline_id,target_world_id,target_timeline_id,trigger_event_id,transfer_type,description,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,'portal','有记录的穿越',0,0)",params![transfer,f.project,world,timeline,other_world,other_timeline,event]).unwrap();
    let data = capture(&f.db, query, &AtomicBool::new(false)).unwrap();
    let hit = data
        .hits
        .iter()
        .find(|h| h.target.id == other_event)
        .unwrap();
    assert_eq!(
        hit.evidence.as_ref().unwrap().steps[0].relation,
        "明确时间关系"
    );
    resolve(&f.db, &data, &hit.id).unwrap();
    f.db.execute(
        "UPDATE time_relations SET deleted_at=1 WHERE id=?1",
        [temporal],
    )
    .unwrap();
    assert_eq!(resolve(&f.db, &data, &hit.id).unwrap_err(), STALE);
    let mut query = f.query("共同灯塔世界", vec![Kind::World]);
    query.mode = Mode::Semantic;
    let data = capture(&f.db, query.clone(), &AtomicBool::new(false)).unwrap();
    let hit = data
        .hits
        .iter()
        .find(|h| h.target.id == other_world)
        .unwrap();
    assert_eq!(
        hit.evidence.as_ref().unwrap().steps[0].relation,
        "明确跨世界转移"
    );
    resolve(&f.db, &data, &hit.id).unwrap();
    f.db.execute(
        "UPDATE story_events SET status='archived' WHERE id=?1",
        [event],
    )
    .unwrap();
    assert_eq!(resolve(&f.db, &data, &hit.id).unwrap_err(), STALE);
    let next = capture(&f.db, query, &AtomicBool::new(false)).unwrap();
    assert!(!next.hits.iter().any(|h| h.target.id == other_world));
}
#[test]
fn semantic_scope_distinguishes_canonical_character_from_work_presentation() {
    let f = Fixture::new();
    let (world, _, _, _, _, character) = f.seed();
    f.db.execute(
        "DELETE FROM lore_character_usages WHERE character_id=?1",
        [&character],
    )
    .unwrap();
    f.db.execute(
        "UPDATE character_work_links SET display_name='海上旅人' WHERE character_id=?1",
        [&character],
    )
    .unwrap();
    let mut query = f.query("海上旅人", vec![Kind::Character]);
    query.mode = Mode::Semantic;
    query.world_id = Some(world);
    let data = capture(&f.db, query, &AtomicBool::new(false)).unwrap();
    assert!(
        data.hits
            .iter()
            .any(|h| h.target.id == character && h.target.occurrence.is_some())
    );
    assert!(
        !data
            .hits
            .iter()
            .any(|h| h.target.id == character && h.target.occurrence.is_none())
    );
    for hit in &data.hits {
        resolve(&f.db, &data, &hit.id).unwrap();
    }
}

#[test]
fn project_close_invalidates_cached_content_and_inflight_publish() {
    let f = Fixture::new();
    let state = runtime::SearchState::default();
    let data = f.search("合成", vec![Kind::Work]);
    let ticket = state.begin(&f.project, &data.query.request_id).unwrap();
    let page = state.publish(&ticket, data).unwrap();
    drop(ticket);
    let lease = state.get(&f.project, &page.snapshot_id).unwrap();
    let reader = state.reader(&lease, &f.db).unwrap();
    let pending = f.search("合成", vec![Kind::Work]);
    let ticket = state.begin(&f.project, &pending.query.request_id).unwrap();
    state.clear().unwrap();
    assert_eq!(state.cached(), 0);
    assert!(lease.cancelled.load(Ordering::Acquire));
    assert!(lease.page(0).is_err());
    assert!(state.get(&f.project, &page.snapshot_id).is_err());
    assert!(ticket.flag.load(Ordering::Acquire));
    assert_eq!(state.publish(&ticket, pending).unwrap_err(), CANCELLED);
    drop(reader);
    drop(ticket);
}

#[test]
fn retained_archived_document_hides_title_body_chapter_and_source_scope() {
    let mut f = Fixture::new();
    let target = save::create_work(&mut f.db, &f.project, &f.actor, "归档目标作品", &id()).unwrap();
    save::save(
        &mut f.db,
        &f.project,
        &f.actor,
        save::Edit {
            document: &target.document_id,
            chapter: Some(&target.chapters[0].id),
            expected: target.revision,
            text: "归档文稿标记正文",
            command: &id(),
        },
    )
    .unwrap();
    let current = crate::manuscripts::get(&f.db, &f.project, &target.document_id).unwrap();
    crate::chapters::edit(
        &mut f.db,
        &f.project,
        &f.actor,
        crate::chapters::Request {
            document: &target.document_id,
            expected: current.revision,
            id: &current.chapters[0].id,
            action: &crate::chapters::ChapterAction::Create {
                title: "归档文稿标记备用章".into(),
            },
            command: &id(),
        },
    )
    .unwrap();
    f.db.execute(
        "UPDATE documents SET title='归档文稿标记' WHERE id=?1",
        [&target.document_id],
    )
    .unwrap();
    let kinds = vec![Kind::Document, Kind::Text, Kind::Chapter];
    let captured = f.search("归档文稿标记", kinds.clone());
    for kind in &kinds {
        assert!(captured.hits.iter().any(|hit| &hit.target.kind == kind));
    }
    let hit = captured
        .hits
        .iter()
        .find(|hit| hit.target.kind == Kind::Document)
        .unwrap();
    let content = |db: &Connection| {
        db.prepare("SELECT content_json FROM content_blocks WHERE owner_document_id=?1 ORDER BY id")
            .unwrap()
            .query_map([&target.document_id], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap()
    };
    let before = content(&f.db);
    f.db.execute(
        "UPDATE documents SET status='archived',revision=revision+1 WHERE id=?1",
        [&target.document_id],
    )
    .unwrap();
    assert!(resolve(&f.db, &captured, &hit.id).is_err());
    let count = f.db.total_changes();
    assert!(f.search("归档文稿标记", kinds.clone()).hits.is_empty());
    assert_eq!(count, f.db.total_changes());
    let mut query = f.query("归档文稿标记", vec![Kind::Document]);
    query.work_id = target.id;
    query.document_id = target.document_id.clone();
    assert!(capture(&f.db, query, &AtomicBool::new(false)).is_err());
    f.db.execute(
        "UPDATE documents SET status='draft',revision=revision+1 WHERE id=?1",
        [&target.document_id],
    )
    .unwrap();
    assert!(!f.search("归档文稿标记", kinds).hits.is_empty());
    assert!(resolve(&f.db, &captured, &hit.id).is_err());
    assert_eq!(before, content(&f.db));
    assert!(
        f.db.query_row(
            "SELECT deleted_at IS NULL FROM documents WHERE id=?1",
            [&target.document_id],
            |row| row.get::<_, bool>(0)
        )
        .unwrap()
    );
}

#[path = "work_relation_tests.rs"]
mod work_relations;

#[path = "media_tests.rs"]
mod media_targets;
