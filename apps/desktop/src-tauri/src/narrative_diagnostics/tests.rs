mod clue_paths;
use super::*;
use crate::{bootstrap, manuscripts::Work, save};
use std::path::PathBuf;
use tempfile::TempDir;
fn id() -> String {
    ids::new_id().unwrap()
}
struct Fixture {
    _root: TempDir,
    path: PathBuf,
    db: Connection,
    project: String,
    actor: String,
    work: Work,
    other: Work,
    parent: String,
    nodes: Vec<String>,
    level: String,
}
impl Fixture {
    fn new() -> Self {
        Self::levels(vec!["幕", "场"])
    }
    fn levels(levels: Vec<&str>) -> Self {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("synthetic.sqlite");
        let project = id();
        let actor = id();
        bootstrap::initialize(root.path(), &path, &project, "合成诊断项目").unwrap();
        let mut db = crate::studio_tests::migrate_and_connect(root.path(), &path, &project);
        let work = save::create_work(&mut db, &project, &actor, "渡口叙事", &id()).unwrap();
        let other = save::create_work(&mut db, &project, &actor, "其他作品", &id()).unwrap();
        let mut f = Self {
            _root: root,
            path,
            db,
            project,
            actor,
            work,
            other,
            parent: String::new(),
            nodes: vec![],
            level: String::new(),
        };
        let template = f.structure(
            json!({"kind":"createTemplate","name":"幕场","description":"","levels":levels}),
        );
        let t = template["templates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == template["templateId"])
            .unwrap();
        let rootlevel = t["levels"][0]["id"].clone();
        f.level = t["levels"][1]["id"].as_str().unwrap().into();
        f.parent = f.node(rootlevel, None, "第一幕");
        for name in ["失物", "来信", "停航"] {
            let n = f.node(json!(f.level), Some(&f.parent), name);
            f.nodes.push(n)
        }
        f
    }
    fn view(&self) -> Value {
        crate::project::structure::test_dispatch(
            &self.db,
            &self.project,
            &self.actor,
            "structure_read",
            &json!({"workId":self.work.id,"documentId":self.work.document_id}),
        )
        .unwrap()
    }
    fn structure(&self, action: Value) -> Value {
        self.structure_at(&self.work.document_id, action)
    }
    fn structure_at(&self, document: &str, action: Value) -> Value {
        let view = crate::project::structure::test_dispatch(
            &self.db,
            &self.project,
            &self.actor,
            "structure_read",
            &json!({"workId":self.work.id,"documentId":document}),
        )
        .unwrap();
        crate::project::structure::test_dispatch(&self.db,&self.project,&self.actor,"structure_edit",&json!({"request":{"workId":self.work.id,"documentId":document,"expectedRevision":view["revision"],"commandId":id(),"action":action}})).unwrap()
    }
    fn node(&self, level: Value, parent: Option<&str>, title: &str) -> String {
        self.structure(json!({"kind":"create","levelId":level,"parentId":parent,"data":{"title":title,"summary":"","notes":"作者备注","attributes":{}}}))["selectedId"].as_str().unwrap().into()
    }
    fn scene(&self, index: usize, change: Value) -> Value {
        let mut c = change;
        let view = self.view();
        let n = view["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == self.nodes[index])
            .unwrap();
        c["nodeId"] = json!(self.nodes[index]);
        c["revision"] = n["revision"].clone();
        self.structure(json!({"kind":"scene","sceneLevelId":self.level,"change":c}))
    }
    fn report(&self) -> Report {
        read(
            &self.db,
            &self.project,
            &self.work.document_id,
            &self.work.id,
        )
        .unwrap()
    }
    fn event(&mut self, title: &str, work: bool) -> String {
        let eid = id();
        self.event_action(json!({"kind":"putEvent","event":{"id":eid,"title":title,"description":"规范事实","eventCategory":"发现","importance":3,"narrativeFunctions":[]}}));
        if work {
            self.event_action(json!({"kind":"putWorkLink","link":{"eventId":eid,"workId":self.work.id,"usageRole":"primary","adaptationNote":""}}));
        }
        eid
    }
    fn event_action(&mut self, action: Value) {
        let g =
            serde_json::to_value(crate::events::read(&self.db, &self.project).unwrap()).unwrap();
        let r=serde_json::from_value(json!({"projectId":self.project,"documentId":self.work.document_id,"commandId":id(),"expectedRevision":g["revision"],"action":action})).unwrap();
        crate::events::mutate(&mut self.db, &self.project, &self.actor, &r).unwrap();
    }
    fn curve(&self, action: Value) -> Value {
        let v = serde_json::to_value(
            crate::curves::read(
                &self.db,
                &self.project,
                &self.work.document_id,
                &self.work.id,
            )
            .unwrap(),
        )
        .unwrap();
        let r=serde_json::from_value(json!({"projectId":self.project,"documentId":self.work.document_id,"workId":self.work.id,"commandId":id(),"expectedRevision":v["revision"],"expectedStructureRevision":v["structureRevision"],"action":action})).unwrap();
        serde_json::to_value(
            crate::curves::mutate(&self.db, &self.project, &self.actor, &r, || Ok(())).unwrap(),
        )
        .unwrap()
    }
    fn series(&self) -> String {
        let v=self.curve(json!({"kind":"createDefinition","data":{"templateId":null,"name":"作者张力量表","metricType":"tension","description":"作者自定义","scaleMin":0.0,"scaleMax":10.0,"aggregationMethod":"mean","direction":"higher","applicableLevelTypes":["container","terminal"]}}));
        let d = v["definitions"].as_array().unwrap().last().unwrap()["id"].clone();
        let out=self.curve(json!({"kind":"createSeries","parentNodeId":self.parent,"definitionId":d,"name":"幕中各场"}));
        out["series"][0]["id"].as_str().unwrap().into()
    }
    fn points(&self, series: &str, values: &[(usize, f64)]) {
        self.curve(json!({"kind":"setPoints","seriesId":series,"points":values.iter().map(|(index,value)|json!({"nodeId":self.nodes[*index],"value":value,"weight":1,"locked":true,"annotation":"作者分值","isTurningPoint":false})).collect::<Vec<_>>()}));
    }
    fn recheck(&self, report: &Report, finding: &Finding, index: usize) -> Checked {
        let r:Recheck=serde_json::from_value(json!({"projectId":self.project,"documentId":self.work.document_id,"workId":self.work.id,"snapshot":report.snapshot,"findingId":finding.id,"targetKey":finding.evidence[index].key})).unwrap();
        recheck(&self.db, &self.project, &r).unwrap()
    }
}
#[test]
fn saved_clues_are_precise_read_only_and_stale_targets_require_a_fresh_check() {
    let f = Fixture::new();
    f.scene(0, json!({"kind":"addClue","text":"钥匙带海盐"}));
    f.scene(0, json!({"kind":"addClue","text":"信封上的门牌"}));
    let before = f.view();
    let prose = crate::manuscripts::get(&f.db, &f.project, &f.work.document_id).unwrap();
    let changes = f.db.total_changes();
    let report = f.report();
    assert_eq!(f.db.total_changes(), changes);
    assert!(report.sources.iter().all(|s| s.status == "ready"));
    let findings: Vec<_> = report
        .findings
        .iter()
        .filter(|r| r.rule == "clue_open")
        .collect();
    assert_eq!(findings.len(), 2);
    assert_ne!(
        findings[0].evidence[0].location.clue_id,
        findings[1].evidence[0].location.clue_id
    );
    let located = f.recheck(&report, findings[0], 0);
    assert_eq!(located.status, "current");
    assert_eq!(located.location.unwrap().node_id, Some(f.nodes[0].clone()));
    assert_eq!(f.db.total_changes(), changes);
    f.scene(0,json!({"kind":"resolveClue","clueId":findings[0].evidence[0].location.id,"targetId":f.nodes[2],"targetRevision":1}));
    let checked = f.recheck(&report, findings[0], 0);
    assert_eq!(checked.status, "resolved");
    assert!(checked.location.is_none());
    let still_open = checked
        .report
        .findings
        .iter()
        .find(|v| v.id == findings[1].id)
        .unwrap();
    let changed = f.recheck(&report, findings[1], 0);
    assert_eq!(changed.status, "changed");
    assert!(changed.location.is_none());
    let fresh = f.recheck(&checked.report, still_open, 0);
    assert_eq!(fresh.status, "current");
    assert_eq!(
        crate::manuscripts::get(&f.db, &f.project, &f.work.document_id)
            .unwrap()
            .chapters,
        prose.chapters
    );
    assert_eq!(before["nodes"][0]["notes"], f.view()["nodes"][0]["notes"]);
}
#[test]
fn archived_payoffs_and_earlier_siblings_are_observed_without_rewriting_edges() {
    let f = Fixture::new();
    let v = f.scene(2, json!({"kind":"addClue","text":"先见回声"}));
    let node = v["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == f.nodes[2])
        .unwrap();
    let clue = node["scene"]["clues"][0]["id"].clone();
    f.scene(
        2,
        json!({"kind":"resolveClue","clueId":clue,"targetId":f.nodes[0],"targetRevision":1}),
    );
    let r = f.report();
    assert!(r.findings.iter().any(|x| x.rule == "clue_earlier_payoff"));
    f.structure(json!({"kind":"archive","nodeId":f.nodes[0]}));
    let r = f.report();
    assert!(r.findings.iter().any(|x| x.rule == "clue_archived_payoff"));
    assert!(!r.findings.iter().any(|x| x.rule == "clue_earlier_payoff"));
}
#[test]
fn permitted_cycles_are_work_scoped_and_do_not_become_time_validation_errors() {
    let mut f = Fixture::new();
    let a = f.event("匿名来信", true);
    let b = f.event("远方回声", true);
    let foreign = f.event("另作独有", false);
    for (source, target) in [(&a, &b), (&b, &a), (&a, &foreign)] {
        f.event_action(json!({"kind":"putRelation","relation":{"id":id(),"sourceEventId":source,"targetEventId":target,"relationType":"causes","description":"规范因果","isCanonical":true}}));
    }
    let report = f.report();
    let cycle = report
        .findings
        .iter()
        .find(|x| x.rule == "event_causal_cycle")
        .unwrap();
    assert_eq!(cycle.evidence.len(), 2);
    assert!(cycle.observation.contains("允许存在"));
    assert!(!serde_json::to_string(&report).unwrap().contains("另作独有"));
    assert!(
        report
            .findings
            .iter()
            .all(|x| x.rule != "event_unconnected")
    );
    assert_eq!(f.recheck(&report, cycle, 1).status, "current");
}
#[test]
fn missing_curve_samples_are_not_zero_and_each_missing_node_has_an_exact_location() {
    let f = Fixture::new();
    let s = f.series();
    f.points(&s, &[(0, 0.0), (2, 10.0)]);
    let r = f.report();
    assert!(
        !r.findings
            .iter()
            .any(|f| f.rule == "curve_adjacent_movement")
    );
    let missing = r
        .findings
        .iter()
        .find(|f| f.rule == "curve_missing_samples")
        .unwrap();
    assert_eq!(missing.evidence.len(), 1);
    assert_eq!(
        f.recheck(&r, missing, 0).location.unwrap().node_id,
        Some(f.nodes[1].clone())
    );
    f.curve(json!({"kind":"removePoint","seriesId":s,"nodeId":f.nodes[0]}));
    let r = f.report();
    let missing = r
        .findings
        .iter()
        .find(|f| f.rule == "curve_missing_samples")
        .unwrap();
    assert_eq!(missing.evidence.len(), 2);
    assert_ne!(missing.evidence[0].key, missing.evidence[1].key);
    assert_eq!(
        f.recheck(&r, missing, 1).location.unwrap().node_id,
        Some(f.nodes[1].clone())
    );
    f.points(&s, &[(0, 0.0), (1, 5.0)]);
    let r = f.report();
    let movement = r
        .findings
        .iter()
        .find(|f| f.rule == "curve_adjacent_movement")
        .unwrap();
    assert!(movement.observation.contains("50.00%"));
    assert_eq!(movement.evidence.len(), 2);
}
#[test]
fn arc_evidence_uses_only_explicit_work_events_and_preserves_project_state_facts() {
    let mut f = Fixture::new();
    let character = id();
    f.db.execute("INSERT INTO characters(id,project_id,name,character_type,created_at,updated_at) VALUES(?1,?2,'阿宁','人物',1,1)",params![character,f.project]).unwrap();
    let event = f.event("外作触发事件", false);
    let state = id();
    let arc = id();
    let apply = |f: &mut Fixture, action: Value| {
        let g = serde_json::to_value(
            crate::character_arcs::read(&f.db, &f.project, &f.work.id).unwrap(),
        )
        .unwrap();
        let r=serde_json::from_value(json!({"projectId":f.project,"documentId":f.work.document_id,"workId":f.work.id,"commandId":id(),"expectedRevision":g["revision"],"action":action})).unwrap();
        crate::character_arcs::mutate(&mut f.db, &f.actor, &r).unwrap();
    };
    apply(
        &mut f,
        json!({"kind":"putState","state":{"id":state,"characterId":character,"stateCategory":"信念","stateName":"信任","description":"作者定义","valueType":"boolean"}}),
    );
    apply(
        &mut f,
        json!({"kind":"appendChange","change":{"id":id(),"characterId":character,"stateId":state,"eventId":event,"beforeValue":false,"afterValue":true,"changeDescription":"选择信任","importance":3,"effectiveEventTimeId":null,"transferId":null}}),
    );
    apply(
        &mut f,
        json!({"kind":"putArc","arc":{"id":arc,"characterId":character,"initialState":"怀疑","coreBelief":"孤身","centralConflict":"合作","transformationDirection":"信任","finalState":"接纳","arcType":"positive"}}),
    );
    let r = f.report();
    assert!(
        r.findings
            .iter()
            .any(|x| x.rule == "arc_no_work_state_evidence")
    );
    assert!(
        !r.findings
            .iter()
            .any(|x| x.rule == "arc_saved_state_evidence")
    );
    let before = f.db.total_changes();
    f.report();
    assert_eq!(f.db.total_changes(), before);
    f.event_action(json!({"kind":"putWorkLink","link":{"eventId":event,"workId":f.work.id,"usageRole":"primary","adaptationNote":"明确用于本作"}}));
    let r = f.report();
    let finding = r
        .findings
        .iter()
        .find(|x| x.rule == "arc_saved_state_evidence")
        .unwrap();
    assert_eq!(finding.evidence.len(), 2);
    assert!(
        finding.evidence[1]
            .facts
            .iter()
            .any(|v| v.contains("false"))
    );
    assert_eq!(
        f.recheck(&r, finding, 1).location.unwrap().event_id,
        Some(event)
    );
}
#[test]
fn foreign_contexts_forged_targets_and_archived_documents_do_not_grant_navigation() {
    let f = Fixture::new();
    assert_eq!(
        read(&f.db, &f.project, &f.other.document_id, &f.work.id).unwrap_err(),
        MISSING
    );
    assert!(read(&f.db, &id(), &f.work.document_id, &f.work.id).is_err());
    let s = f.series();
    let r = f.report();
    let finding = r
        .findings
        .iter()
        .find(|v| v.rule == "curve_missing_samples")
        .unwrap();
    let mut request:Recheck=serde_json::from_value(json!({"projectId":f.project,"documentId":f.work.document_id,"workId":f.work.id,"snapshot":r.snapshot,"findingId":finding.id,"targetKey":format!("node:{}",id())})).unwrap();
    assert_eq!(recheck(&f.db, &f.project, &request).err().unwrap(), INVALID);
    request.project_id = id();
    assert_eq!(recheck(&f.db, &f.project, &request).err().unwrap(), INVALID);
    assert!(!s.is_empty());
    f.db.execute(
        "UPDATE documents SET status='archived' WHERE id=?1",
        [&f.work.document_id],
    )
    .unwrap();
    assert_eq!(
        read(&f.db, &f.project, &f.work.document_id, &f.work.id).unwrap_err(),
        MISSING
    );
}
#[test]
fn report_reopens_read_only_with_identical_input_digest_and_no_d10_or_content_writes() {
    let f = Fixture::new();
    f.scene(0, json!({"kind":"addClue","text":"保存的伏笔𠮷"}));
    let r = f.report();
    let receipts: i64 =
        f.db.query_row("SELECT count(*) FROM command_receipts", [], |r| r.get(0))
            .unwrap();
    drop(f.db);
    let db =
        Connection::open_with_flags(&f.path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let next = read(&db, &f.project, &f.work.document_id, &f.work.id).unwrap();
    assert_eq!(r.snapshot, next.snapshot);
    assert_eq!(r.findings, next.findings);
    assert_eq!(db.total_changes(), 0);
    assert_eq!(
        db.query_row("SELECT count(*) FROM command_receipts", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        receipts
    );
}

#[test]
fn stale_derived_scores_are_excluded_using_the_real_provenance_service() {
    let f = Fixture::levels(vec!["卷", "幕", "场"]);
    let view = f.view();
    let t = view["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == view["templateId"])
        .unwrap();
    let level = t["levels"][2]["id"].clone();
    let mut children = vec![];
    for n in &f.nodes {
        children.push(f.node(level.clone(), Some(n), "幕内一场"));
    }
    let upper = f.series();
    let cv = serde_json::to_value(
        crate::curves::read(&f.db, &f.project, &f.work.document_id, &f.work.id).unwrap(),
    )
    .unwrap();
    let definition = cv["series"][0]["definitionId"].clone();
    let mut sources = vec![];
    for (i, n) in f.nodes.iter().enumerate() {
        let out=f.curve(json!({"kind":"createSeries","parentNodeId":n,"definitionId":definition,"name":format!("下级{i}")}));
        let series = out["series"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["parentNodeId"] == *n)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        f.curve(json!({"kind":"setPoints","seriesId":series,"points":[{"nodeId":children[i],"value":i+2,"weight":1,"locked":false,"annotation":"明确下级采样","isTurningPoint":false}]}));
        sources.push(series)
    }
    f.curve(json!({"kind":"aggregate","seriesId":upper,"sourceSeriesIds":sources}));
    assert!(
        !f.report()
            .findings
            .iter()
            .any(|f| f.rule == "curve_stale_samples")
    );
    f.curve(json!({"kind":"setPoints","seriesId":sources[0],"points":[{"nodeId":children[0],"value":9,"weight":1,"locked":false,"annotation":"已更新下级","isTurningPoint":false}]}));
    let report = f.report();
    let stale = report
        .findings
        .iter()
        .find(|f| f.rule == "curve_stale_samples")
        .unwrap();
    assert_eq!(stale.evidence.len(), 1);
    assert_eq!(stale.evidence[0].location.node_id, Some(f.nodes[0].clone()));
    let movement = report
        .findings
        .iter()
        .find(|f| f.rule == "curve_adjacent_movement" && f.id.ends_with(&upper))
        .unwrap();
    assert!(
        movement
            .evidence
            .iter()
            .all(|e| e.location.node_id != Some(f.nodes[0].clone()))
    );
}
#[test]
fn multi_document_and_screenplay_contexts_do_not_remove_work_owned_structure_facts() {
    let f = Fixture::new();
    f.scene(0, json!({"kind":"addClue","text":"不属于正文的伏笔"}));
    let other = id();
    f.db.execute("INSERT INTO documents(id,work_id,title,document_type,format,editor_type,assembly_mode,created_at,updated_at) VALUES(?1,?2,'同作品第二正文','notes','prose','novel','custom',1,1)",params![other,f.work.id]).unwrap();
    let report = read(&f.db, &f.project, &other, &f.work.id).unwrap();
    assert_eq!(report.sources[0].status, "ready");
    assert!(report.findings.iter().any(|v| v.rule == "clue_open"));
    let script = id();
    f.db.execute("INSERT INTO documents(id,work_id,title,document_type,format,editor_type,assembly_mode,created_at,updated_at) VALUES(?1,?2,'同作品剧本','screenplay','screenplay','screenplay','custom',1,1)",params![script,f.work.id]).unwrap();
    let report = read(&f.db, &f.project, &script, &f.work.id).unwrap();
    assert_eq!(report.sources[0].status, "ready");
    assert!(report.findings.iter().any(|v| v.rule == "clue_open"));
    assert_eq!(
        f.db.query_row(
            "SELECT count(*) FROM document_items WHERE document_id IN (?1,?2)",
            params![other, script],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}
#[test]
fn unavailable_and_invalid_sources_are_explicit_and_never_summarized_as_empty_success() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("old.sqlite");
    let project = id();
    bootstrap::initialize(root.path(), &path, &project, "旧格式合成项目").unwrap();
    let db = Connection::open(&path).unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON").unwrap();
    let work = id();
    let document = id();
    db.execute("INSERT INTO works(id,project_id,name,created_at,updated_at) VALUES(?1,?2,'旧格式作品',1,1)",params![work,project]).unwrap();
    db.execute("INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES(?1,?2,'旧格式正文',1,1)",params![document,work]).unwrap();
    let report = read(&db, &project, &document, &work).unwrap();
    assert!(report.sources.iter().all(|s| s.status == "unavailable"));
    assert!(report.summary.is_empty());
    assert!(report.findings.is_empty());
    let f = Fixture::new();
    f.db.execute(
        "UPDATE story_nodes SET metadata_json='{\"schema\":\"unrecognized\"}' WHERE id=?1",
        [&f.nodes[0]],
    )
    .unwrap();
    let report = f.report();
    assert_eq!(report.sources[0].status, "invalid");
    assert!(!report.summary.iter().any(|c| c.label == "活动结构节点"));
    assert_eq!(report.sources[1].status, "ready");
}

#[test]
#[ignore = "interactive real Rust/SQLite transport driven by tests/narrative-diagnostics-flow.mjs"]
fn chromium_transport() {
    use std::io::{self, BufRead, Write};
    let mut f = Fixture::new();
    f.scene(0, json!({"kind":"addClue","text":"钥匙带海盐𠮷"}));
    f.scene(0, json!({"kind":"addClue","text":"信封上的门牌"}));
    let a = f.event("收到匿名信", true);
    let c = f.event("寄出匿名信", true);
    for (source, target) in [(&a, &c), (&c, &a)] {
        f.event_action(json!({"kind":"putRelation","relation":{"id":id(),"sourceEventId":source,"targetEventId":target,"relationType":"causes","description":"已保存的循环事实","isCanonical":true}}));
    }
    let series = f.series();
    f.points(&series, &[(0, 0.0), (2, 10.0)]);
    let presentation_a = f.present(&a, &f.nodes[0], &f.work.id, "独立呈现一");
    let presentation_b = f.present(&a, &f.nodes[0], &f.work.id, "独立呈现二");
    let reply = |v: Value| {
        println!("VSS_NARRATIVE {v}");
        io::stdout().flush().unwrap();
    };
    reply(json!({"ready":true}));
    for input in io::stdin().lock().lines() {
        let m: Value = serde_json::from_str(&input.unwrap()).unwrap();
        let args = &m["args"];
        let command = m["command"].as_str().unwrap();
        let before = f.db.total_changes();
        let result: Result<Value, String> = (|| match command {
            "diagnostic_fixture" => Ok(
                json!({"projectId":f.project,"documentId":f.work.document_id,"workId":f.work.id,"sourceId":f.nodes[0],"missingId":f.nodes[1],"seriesId":series,"presentationIds":[presentation_a,presentation_b]}),
            ),
            "read_narrative_diagnostics" => {
                if args["projectId"] != f.project {
                    return Err(INVALID.into());
                }
                Ok(json!(read(
                    &f.db,
                    &f.project,
                    args["documentId"].as_str().ok_or(INVALID)?,
                    args["workId"].as_str().ok_or(INVALID)?
                )?))
            }
            "recheck_narrative_diagnostic" => {
                let r = serde_json::from_value(args["request"].clone()).map_err(|_| INVALID)?;
                Ok(json!(recheck(&f.db, &f.project, &r)?))
            }
            "fixture_resolve_first" => {
                let v = f.view();
                let n = v["nodes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|n| n["id"] == f.nodes[0])
                    .unwrap();
                let clue = n["scene"]["clues"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|c| c["text"] == "钥匙带海盐𠮷")
                    .unwrap()["id"]
                    .clone();
                let revision = v["nodes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|n| n["id"] == f.nodes[2])
                    .unwrap()["revision"]
                    .clone();
                f.scene(0,json!({"kind":"resolveClue","clueId":clue,"targetId":f.nodes[2],"targetRevision":revision}));
                Ok(Value::Null)
            }
            "fixture_reopen" => {
                f.db = Connection::open(&f.path).unwrap();
                f.db.execute_batch("PRAGMA foreign_keys=ON;PRAGMA trusted_schema=OFF")
                    .unwrap();
                let ctx = bootstrap::context(f._root.path(), &f.path, &f.project).unwrap();
                let r = vss_migration_runner::desktop_development::verify(&ctx, || Ok(())).unwrap();
                assert_eq!(
                    r.version,
                    vss_migration_runner::desktop_development::MAXIMUM_SCHEMA
                );
                Ok(Value::Null)
            }
            _ => Err("UNSUPPORTED_TEST_COMMAND".into()),
        })();
        if matches!(
            command,
            "read_narrative_diagnostics" | "recheck_narrative_diagnostic"
        ) {
            assert_eq!(f.db.total_changes(), before, "diagnosis must not write")
        }
        let mut response = match result {
            Ok(v) => json!({"value":v}),
            Err(e) => json!({"error":e}),
        };
        response["id"] = m["id"].clone();
        reply(response);
    }
    assert_eq!(
        f.db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    assert!(
        !f.db
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
}

#[test]
fn authored_extreme_finite_scales_do_not_overflow_relative_movement() {
    let f = Fixture::new();
    let view=f.curve(json!({"kind":"createDefinition","data":{"templateId":null,"name":"极大量表","metricType":"author_metric","description":"有限范围","scaleMin":-f64::MAX,"scaleMax":f64::MAX,"aggregationMethod":"mean","direction":"neutral","applicableLevelTypes":["container","terminal"]}}));
    let definition = &view["definitions"][0]["id"];
    let series=f.curve(json!({"kind":"createSeries","parentNodeId":f.parent,"definitionId":definition,"name":"极大评分"}))["series"][0]["id"].as_str().unwrap().to_owned();
    f.points(&series, &[(0, -f64::MAX), (1, 0.0), (2, f64::MAX)]);
    let report = f.report();
    let movement = report
        .findings
        .iter()
        .find(|f| f.rule == "curve_adjacent_movement")
        .unwrap();
    assert!(movement.observation.contains("50.00%"));
    assert!(report.sources.iter().all(|s| s.status == "ready"));
    assert!(!movement.observation.contains("inf"));
}

impl Fixture {
    fn usage(&self, action: Value) -> Value {
        let catalog = serde_json::to_value(
            crate::presentations::load(&self.db, &self.project, &self.work.document_id).unwrap(),
        )
        .unwrap();
        let request=serde_json::from_value(json!({"projectId":self.project,"documentId":self.work.document_id,"expectedSnapshot":catalog["snapshot"],"commandId":id(),"action":action})).unwrap();
        serde_json::to_value(
            crate::presentations::mutate(&self.db, &self.project, &self.actor, &request, || Ok(()))
                .unwrap(),
        )
        .unwrap()
    }
    fn present(&self, event: &str, node: &str, work: &str, description: &str) -> String {
        let link:String=self.db.query_row("SELECT id FROM event_work_links WHERE project_id=?1 AND event_id=?2 AND work_id=?3 AND status='active'",params![self.project,event,work],|r|r.get(0)).unwrap();
        self.usage(json!({"kind":"createPresentation","eventWorkLinkId":link,"nodeId":node,"fields":{"presentationType":"现场","viewpointCharacterId":null,"revealOrder":0,"isPrimary":false,"description":description}}))["recordId"].as_str().unwrap().into()
    }
    fn arc(&mut self, action: Value) {
        let graph = serde_json::to_value(
            crate::character_arcs::read(&self.db, &self.project, &self.work.id).unwrap(),
        )
        .unwrap();
        let request=serde_json::from_value(json!({"projectId":self.project,"documentId":self.work.document_id,"workId":self.work.id,"expectedRevision":graph["revision"],"commandId":id(),"action":action})).unwrap();
        crate::character_arcs::mutate(&mut self.db, &self.actor, &request).unwrap();
    }
}
#[test]
fn real_presentations_cast_incident_arc_and_curve_join_by_identity_without_collapsing_instances() {
    let mut f = Fixture::new();
    let event = f.event("触发转变", true);
    let person = id();
    let cwl = id();
    f.db.execute("INSERT INTO characters(id,project_id,name,character_type,created_at,updated_at) VALUES(?1,?2,'阿宁','人物',1,1)",params![person,f.project]).unwrap();
    f.db.execute("INSERT INTO character_work_links(id,project_id,character_id,work_id,usage_role,created_at,updated_at) VALUES(?1,?2,?3,?4,'主角',1,1)",params![cwl,f.project,person,f.work.id]).unwrap();
    let state = id();
    f.arc(json!({"kind":"putState","state":{"id":state,"characterId":person,"stateCategory":"信念","stateName":"信任","description":"作者定义","valueType":"boolean"}}));
    f.arc(json!({"kind":"appendChange","change":{"id":id(),"characterId":person,"stateId":state,"eventId":event,"beforeValue":false,"afterValue":true,"changeDescription":"决定同行","importance":3,"effectiveEventTimeId":null,"transferId":null}}));
    f.arc(json!({"kind":"putArc","arc":{"id":id(),"characterId":person,"initialState":"怀疑","coreBelief":"孤身","centralConflict":"合作","transformationDirection":"信任","finalState":"接纳","arcType":"positive"}}));
    let series = f.series();
    f.points(&series, &[(0, 5.0)]);
    let a = f.present(&event, &f.nodes[0], &f.work.id, "第一独立呈现");
    let c = f.present(&event, &f.nodes[0], &f.work.id, "第二独立呈现");
    let cast=f.usage(json!({"kind":"addCharacter","characterWorkLinkId":cwl,"nodeId":f.nodes[0],"description":"明确出场"}))["recordId"].as_str().unwrap().to_owned();
    f.usage(json!({"kind":"saveIncident","eventId":event,"expectedRevision":null,"fields":{"protagonistId":person,"initialEquilibrium":"守夜","disruption":"来信","newDesire":"渡河","dramaticQuestion":"能否抵达","initialObstacle":"停航","lifeChangeDescription":"重拾信任"}}));
    let report = f.report();
    let linked = report
        .findings
        .iter()
        .find(|v| v.rule == "saved_node_alignment")
        .unwrap();
    assert_eq!(
        linked
            .evidence
            .iter()
            .filter(|e| e.location.kind == "eventPresentation")
            .count(),
        2
    );
    for kind in [
        "sceneCharacter",
        "stateChange",
        "characterArc",
        "curvePoint",
        "incitingIncident",
    ] {
        assert_eq!(
            linked
                .evidence
                .iter()
                .filter(|e| e.location.kind == kind)
                .count(),
            1,
            "{kind}"
        );
    }
    let ids: HashSet<_> = linked
        .evidence
        .iter()
        .filter(|e| e.location.kind == "eventPresentation")
        .map(|e| e.location.id.as_str())
        .collect();
    assert_eq!(ids, HashSet::from([a.as_str(), c.as_str()]));
    for i in 0..linked.evidence.len() {
        assert_eq!(f.recheck(&report, linked, i).status, "current");
    }
    f.usage(json!({"kind":"archivePresentation","id":a,"revision":1}));
    let stale = f.recheck(&report, linked, 1);
    assert_eq!(stale.status, "changed");
    assert!(stale.location.is_none());
    f.usage(json!({"kind":"archiveCharacterLink","id":cast,"revision":1}));
    let r = f.report();
    let linked = r
        .findings
        .iter()
        .find(|v| v.rule == "saved_node_alignment")
        .unwrap();
    assert_eq!(
        linked
            .evidence
            .iter()
            .filter(|e| e.location.kind == "eventPresentation")
            .count(),
        1
    );
    assert!(
        linked
            .evidence
            .iter()
            .all(|e| e.location.kind != "sceneCharacter")
    );
    assert!(
        linked
            .evidence
            .iter()
            .any(|e| e.location.kind == "stateChange")
    );
    assert_eq!(
        f.db.query_row("SELECT count(*) FROM event_presentations", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
}
#[test]
fn formal_usage_from_another_work_never_leaks_into_this_works_observations() {
    let mut f = Fixture::new();
    let event = f.event("共享规范事件", true);
    f.present(&event, &f.nodes[0], &f.work.id, "本作呈现");
    f.event_action(json!({"kind":"putWorkLink","link":{"eventId":event,"workId":f.other.id,"usageRole":"adapted","adaptationNote":"另一作品"}}));
    let v = f.view();
    let template = v["templateId"].as_str().unwrap();
    let level = v["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == template)
        .unwrap()["levels"][0]["id"]
        .as_str()
        .unwrap();
    f.db.execute(
        "UPDATE works SET structure_template_id=?1 WHERE id=?2",
        params![template, f.other.id],
    )
    .unwrap();
    let node = id();
    f.db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at) VALUES(?1,?2,?3,?4,'外作品节点',0,1,1)",params![node,f.other.id,template,level]).unwrap();
    let foreign = f.present(&event, &node, &f.other.id, "外作品单独呈现不得泄漏");
    let report = f.report();
    let raw = serde_json::to_string(&report).unwrap();
    assert!(!raw.contains(&foreign));
    assert!(!raw.contains("外作品单独呈现不得泄漏"));
    assert!(!raw.contains(&node));
    let linked = report
        .findings
        .iter()
        .find(|v| v.rule == "saved_node_alignment")
        .unwrap();
    assert!(
        linked
            .evidence
            .iter()
            .all(|e| e.location.work_id == f.work.id)
    );
}

#[test]
fn state_evidence_preserves_separate_world_and_timeline_contexts_for_one_event() {
    let mut f = Fixture::new();
    let event = f.event("同一个规范事件", true);
    let person = id();
    let state = id();
    f.db.execute("INSERT INTO characters(id,project_id,name,character_type,created_at,updated_at) VALUES(?1,?2,'阿宁','人物',1,1)",params![person,f.project]).unwrap();
    f.arc(json!({"kind":"putState","state":{"id":state,"characterId":person,"stateCategory":"信念","stateName":"信任","description":"作者定义","valueType":"integer"}}));
    f.arc(json!({"kind":"putArc","arc":{"id":id(),"characterId":person,"initialState":"怀疑","coreBelief":"孤身","centralConflict":"合作","transformationDirection":"信任","finalState":"接纳","arcType":"positive"}}));
    for name in ["东世界", "西世界"] {
        let world = id();
        let line = id();
        let time = id();
        f.db.execute("INSERT INTO worlds(id,project_id,name,world_type,created_at,updated_at) VALUES(?1,?2,?3,'custom',1,1)",params![world,f.project,name]).unwrap();
        f.db.execute("INSERT INTO timelines(id,project_id,world_id,name,time_model,created_at,updated_at) VALUES(?1,?2,?3,'分支','branching',1,1)",params![line,f.project,world]).unwrap();
        f.db.execute("INSERT INTO event_times(id,project_id,event_id,timeline_id,time_precision,local_time_label,created_at,updated_at) VALUES(?1,?2,?3,?4,'unknown','隔日清晨',1,1)",params![time,f.project,event,line]).unwrap();
        f.arc(json!({"kind":"appendChange","change":{"id":id(),"characterId":person,"stateId":state,"eventId":event,"beforeValue":0,"afterValue":1,"changeDescription":"此世界中的变化","importance":3,"effectiveEventTimeId":time,"transferId":null}}));
    }
    let report = f.report();
    let finding = report
        .findings
        .iter()
        .find(|f| f.rule == "arc_saved_state_evidence")
        .unwrap();
    let changes: Vec<_> = finding
        .evidence
        .iter()
        .filter(|e| e.location.kind == "stateChange")
        .collect();
    assert_eq!(changes.len(), 2);
    assert_ne!(changes[0].location.id, changes[1].location.id);
    let facts = changes
        .iter()
        .flat_map(|e| &e.facts)
        .cloned()
        .collect::<Vec<_>>()
        .join("\n");
    assert!(facts.contains("东世界 / 分支 / 隔日清晨"));
    assert!(facts.contains("西世界 / 分支 / 隔日清晨"));
}

impl Fixture {
    fn studio_facts(&mut self) -> Value {
        let event = self.event("选择信任", true);
        let person = id();
        let cwl = id();
        self.db.execute("INSERT INTO characters(id,project_id,name,character_type,created_at,updated_at) VALUES(?1,?2,'阿宁','人物',1,1)",params![person,self.project]).unwrap();
        self.db.execute("INSERT INTO character_work_links(id,project_id,character_id,work_id,usage_role,created_at,updated_at) VALUES(?1,?2,?3,?4,'主角',1,1)",params![cwl,self.project,person,self.work.id]).unwrap();
        let state = id();
        let change = id();
        let arc = id();
        self.arc(json!({"kind":"putState","state":{"id":state,"characterId":person,"stateCategory":"信念","stateName":"信任","description":"作者定义","valueType":"boolean"}}));
        self.arc(json!({"kind":"appendChange","change":{"id":change,"characterId":person,"stateId":state,"eventId":event,"beforeValue":false,"afterValue":true,"changeDescription":"决定同行","importance":3,"effectiveEventTimeId":null,"transferId":null}}));
        self.arc(json!({"kind":"putArc","arc":{"id":arc,"characterId":person,"initialState":"怀疑","coreBelief":"孤身","centralConflict":"合作","transformationDirection":"信任","finalState":"接纳","arcType":"positive"}}));
        let series = self.series();
        self.points(&series, &[(0, 5.0), (2, 8.0)]);
        let first = self.present(&event, &self.nodes[0], &self.work.id, "独立呈现一");
        let second = self.present(&event, &self.nodes[0], &self.work.id, "独立呈现二");
        let cast=self.usage(json!({"kind":"addCharacter","characterWorkLinkId":cwl,"nodeId":self.nodes[0],"description":"正式守夜人"}))["recordId"].as_str().unwrap().to_owned();
        self.usage(json!({"kind":"saveIncident","eventId":event,"expectedRevision":null,"fields":{"protagonistId":person,"initialEquilibrium":"守夜","disruption":"匿名来信","newDesire":"渡河","dramaticQuestion":"能否渡河","initialObstacle":"停航","lifeChangeDescription":"重拾信任"}}));
        let clue_view = self.scene(0, json!({"kind":"addClue","text":"钥匙带海盐𠮷"}));
        let clue = clue_view["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == self.nodes[0])
            .unwrap()["scene"]["clues"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let extra = self.node(json!(self.level), Some(&self.parent), "归档回收节点");
        let v = self.scene(0, json!({"kind":"addClue","text":"旧码头的回声"}));
        let archived_clue = v["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == self.nodes[0])
            .unwrap()["scene"]["clues"][1]["id"]
            .clone();
        self.scene(0,json!({"kind":"resolveClue","clueId":archived_clue,"targetId":extra,"targetRevision":1}));
        self.structure(json!({"kind":"archive","nodeId":extra}));
        let curves = serde_json::to_value(
            crate::curves::read(
                &self.db,
                &self.project,
                &self.work.document_id,
                &self.work.id,
            )
            .unwrap(),
        )
        .unwrap();
        let point = curves["points"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["nodeId"] == self.nodes[0])
            .unwrap()["id"]
            .clone();
        json!({"projectId":self.project,"documentId":self.work.document_id,"workId":self.work.id,"sourceId":self.nodes[0],"missingId":self.nodes[1],"seriesId":series,"pointId":point,"clueId":clue,"presentationIds":[first,second],"eventId":event,"personId":person,"arcId":arc,"changeId":change,"castId":cast,"archivedId":extra})
    }
}
#[test]
#[ignore = "full Studio flow driven by tests/narrative-diagnostics-studio.mjs"]
fn studio_transport() {
    studio_transport_at(false)
}
#[test]
#[ignore = "exact manuscript Studio flow driven by tests/narrative-diagnostics-documents.mjs"]
fn studio_documents_transport() {
    studio_transport_at(true)
}
fn studio_transport_at(multiple_documents: bool) {
    use std::io::{self, BufRead, Write};
    let mut f = Fixture::new();
    let mut fixture = f.studio_facts();
    if multiple_documents {
        let document = id();
        let item = id();
        let block = id();
        // Imported prose placement, using the frozen standalone shape also
        // exercised by D02's own multi-document history regression.
        f.db.execute("INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES(?1,?2,'乙稿',1,1)", params![document,f.work.id]).unwrap();
        f.db.execute("INSERT INTO content_blocks(id,origin_document_id,owner_document_id,block_type,content_json,created_at,updated_at) VALUES(?1,?2,?2,'vss.plain_text.v1',?3,1,1)", params![block,document,json!({"text":"乙稿独立正文。"}).to_string()]).unwrap();
        f.db.execute("INSERT INTO document_items(id,document_id,item_type,standalone_content_block_id,created_at,updated_at) VALUES(?1,?2,'standalone_content',?3,1,1)",params![item,document,block]).unwrap();
        for document in [&f.work.document_id, &document] {
            let manuscript = crate::manuscripts::get(&f.db, &f.project, document).unwrap();
            let current = f.view();
            let primary = current["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|n| n["id"] == f.nodes[0])
                .unwrap()["primaryVariantId"]
                .clone();
            let create_variant = primary.is_null();
            f.structure_at(document,json!({"kind":"link","nodeId":f.nodes[0],"documentId":document,"chapterId":manuscript.chapters[0].id,"expectedDocumentRevision":manuscript.revision,"variantId":primary,"createVariant":create_variant}));
        }
        fixture["otherDocumentId"] = json!(document);
        fixture["otherChapterId"] = json!(item);
    }
    let mut picker = crate::asset_library::fixture::Picker::default();
    save::save(
        &mut f.db,
        &f.project,
        &f.actor,
        save::Edit {
            document: &f.work.document_id,
            chapter: Some(&f.work.chapters[0].id),
            expected: f.work.revision,
            text: "合成初稿",
            command: &id(),
        },
    )
    .unwrap();
    let reply = |v: Value| {
        println!("VSS_TEST {v}");
        io::stdout().flush().unwrap();
    };
    reply(json!({"ready":true,"schema":vss_migration_runner::desktop_development::MAXIMUM_SCHEMA}));
    let verify = |f: &Fixture| {
        let ctx = bootstrap::context(f._root.path(), &f.path, &f.project).unwrap();
        assert_eq!(
            vss_migration_runner::desktop_development::verify(&ctx, || Ok(()))
                .unwrap()
                .version,
            vss_migration_runner::desktop_development::MAXIMUM_SCHEMA
        );
    };
    for input in io::stdin().lock().lines() {
        let m: Value = serde_json::from_str(&input.unwrap()).unwrap();
        let command = m["command"].as_str().unwrap();
        if command == "open_recent" {
            f.db = Connection::open(&f.path).unwrap();
            f.db.execute_batch(
                "PRAGMA foreign_keys=ON;PRAGMA recursive_triggers=ON;PRAGMA trusted_schema=OFF;",
            )
            .unwrap();
            verify(&f);
        }
        let result = if command == "diagnostic_fixture" {
            Ok(fixture.clone())
        } else if command == "fixture_document_snapshots" && multiple_documents {
            Ok(
                json!({"primary":crate::manuscripts::get(&f.db,&f.project,&f.work.document_id).unwrap(),"other":crate::manuscripts::get(&f.db,&f.project,fixture["otherDocumentId"].as_str().unwrap()).unwrap()}),
            )
        } else if command == "fixture_resolve_first" {
            f.scene(0,json!({"kind":"resolveClue","clueId":fixture["clueId"],"targetId":f.nodes[2],"targetRevision":1}));
            Ok(Value::Null)
        } else {
            crate::studio_tests::invoke(
                f._root.path(),
                &mut picker,
                &mut f.db,
                &f.project,
                &f.actor,
                command,
                &m["args"],
            )
        };
        let mut response = match result {
            Ok(v) => json!({"value":v}),
            Err(e) => json!({"error":e}),
        };
        response["id"] = m["id"].clone();
        reply(response);
    }
    verify(&f);
    assert_eq!(
        f.db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
}
