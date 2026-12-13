use super::*;
use crate::{manuscripts::Work, save};
use tempfile::TempDir;

fn id() -> String {
    ids::new_id().unwrap()
}
struct Fixture {
    _temp: TempDir,
    path: std::path::PathBuf,
    db: Connection,
    project: String,
    actor: String,
    work: Work,
    template: String,
    levels: Vec<String>,
}
impl Fixture {
    fn new(depth: usize) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("synthetic-curves.sqlite");
        let mut db = Connection::open(&path).unwrap();
        db.execute_batch(
            "PRAGMA foreign_keys=ON;PRAGMA recursive_triggers=ON;PRAGMA trusted_schema=OFF;",
        )
        .unwrap();
        for script in [
            include_str!(
                "../../../../../crates/migration-runner/database/schema_vss_p0_baseline_retrieved_20261115.sql"
            ),
            "CREATE TEMP TABLE vss_migration_context(singleton INTEGER PRIMARY KEY,environment_id TEXT);INSERT INTO vss_migration_context VALUES(1,'development');",
            include_str!(
                "../../../../../crates/migration-runner/database/migrations/002_d10_history.sql"
            ),
            include_str!(
                "../../../../../crates/migration-runner/database/migrations/003_command_receipts.sql"
            ),
            include_str!(
                "../../../../../crates/migration-runner/database/migrations/004_document_work_scope.sql"
            ),
            include_str!(
                "../../../../../crates/migration-runner/database/migrations/006_work_metadata.sql"
            ),
            include_str!(
                "../../../../../crates/migration-runner/database/migrations/009_story_node_relations.sql"
            ),
            include_str!(
                "../../../../../crates/migration-runner/database/migrations/015_story_curves.sql"
            ),
        ] {
            db.execute_batch(script).unwrap()
        }
        let project = id();
        let actor = id();
        db.execute(
            "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,'合成曲线项目',1,1)",
            [&project],
        )
        .unwrap();
        let work = save::create_work(&mut db, &project, &actor, "真实骨架合成作品", &id()).unwrap();
        let template = id();
        db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?1,?2,'自定义层级',1,1)",params![template,project]).unwrap();
        let mut levels = vec![];
        for index in 1..=depth {
            let level = id();
            let terminal = index == depth;
            db.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,node_type,allow_children,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,1,1)",
            params![level,template,index as i64,format!("自定义{index}"),if terminal{"terminal"}else{"container"},!terminal]).unwrap();
            levels.push(level);
        }
        db.execute(
            "UPDATE works SET structure_template_id=?1 WHERE id=?2",
            params![template, work.id],
        )
        .unwrap();
        Self {
            _temp: temp,
            path,
            db,
            project,
            actor,
            work,
            template,
            levels,
        }
    }
    fn node(&self, level: usize, parent: Option<&str>, order: i64, title: &str) -> String {
        let node = id();
        self.db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,parent_id,title,sort_order,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,1,1)",params![node,self.work.id,self.template,self.levels[level],parent,title,order]).unwrap();
        node
    }
    fn view(&self) -> CurveView {
        read(
            &self.db,
            &self.project,
            &self.work.document_id,
            &self.work.id,
        )
        .unwrap()
    }
    fn request(&self, action: Value) -> Request {
        let view = self.view();
        serde_json::from_value(json!({"projectId":self.project,"documentId":self.work.document_id,"workId":self.work.id,
            "expectedRevision":view.revision,"expectedStructureRevision":view.structure_revision,"commandId":id(),"action":action})).unwrap()
    }
    fn run(&self, request: &Request) -> Result<CurveView, String> {
        mutate(&self.db, &self.project, &self.actor, request, || Ok(()))
    }
    fn apply(&self, action: Value) -> CurveView {
        self.run(&self.request(action)).unwrap()
    }
    fn definition(&self, method: &str) -> String {
        let before: HashSet<_> = self
            .view()
            .definitions
            .iter()
            .map(|d| d.id.clone())
            .collect();
        let view=self.apply(json!({"kind":"createDefinition","data":{
            "templateId":self.template,"name":format!("张力-{method}"),"metricType":"dramatic_tension","description":"人工评分量表","scaleMin":0.0,"scaleMax":10.0,
            "aggregationMethod":method,"direction":"higher","applicableLevelTypes":["container","terminal"]}}));
        view.definitions
            .iter()
            .find(|d| !before.contains(&d.id))
            .unwrap()
            .id
            .clone()
    }
    fn series(&self, parent: &str, definition: &str, name: &str) -> String {
        let before: HashSet<_> = self.view().series.iter().map(|s| s.id.clone()).collect();
        let view=self.apply(json!({"kind":"createSeries","parentNodeId":parent,"definitionId":definition,"name":name}));
        view.series
            .iter()
            .find(|s| !before.contains(&s.id))
            .unwrap()
            .id
            .clone()
    }
    fn points(&self, series: &str, values: &[(&str, f64, f64, bool)]) -> CurveView {
        self.apply(json!({"kind":"setPoints","seriesId":series,"points":values.iter().map(|(node,value,weight,locked)|json!({"nodeId":node,"value":value,"weight":weight,"locked":locked,"annotation":"合成采样𠮷","isTurningPoint":false})).collect::<Vec<_>>()}))
    }
    fn count(&self) -> i64 {
        self.db
            .query_row(
                "SELECT count(*) FROM command_receipts WHERE command_type='curves.edit'",
                [],
                |r| r.get(0),
            )
            .unwrap()
    }
}

#[test]
fn real_nodes_support_five_curve_levels_and_reopen_with_sealed_work_snapshots() {
    let f = Fixture::new(7);
    let mut parent = None;
    let mut nodes = vec![];
    for level in 0..7 {
        let node = f.node(level, parent.as_deref(), 0, &format!("第{level}级"));
        parent = Some(node.clone());
        nodes.push(node)
    }
    let definition = f.definition("mean");
    for level in 0..6 {
        let series = f.series(&nodes[level], &definition, "作者设计");
        f.points(
            &series,
            &[(&nodes[level + 1], (level + 1) as f64, 1.0, true)],
        );
    }
    let saved = f.view();
    assert_eq!(saved.series.len(), 6);
    assert_eq!(saved.analysis.len(), 6);
    assert!(saved.analysis.iter().all(|a| a.scored == 1));
    let work = crate::manuscripts::get(&f.db, &f.project, &f.work.document_id).unwrap();
    assert_eq!(work.chapters, f.work.chapters);
    assert_eq!(work.revision, f.work.revision);
    let db = Connection::open(&f.path).unwrap();
    assert_eq!(
        read(&db, &f.project, &f.work.document_id, &f.work.id).unwrap(),
        saved
    );
    for entry in &saved.history {
        let old = preview(&db, &f.project, &f.work.document_id, &f.work.id, &entry.id).unwrap();
        assert_eq!(old.revision, entry.revision)
    }
    let count:i64=db.query_row("SELECT count(*) FROM edit_operations o JOIN command_receipts r ON r.operation_id=o.id JOIN edit_sessions s ON s.id=r.session_id
        WHERE r.command_type='curves.edit' AND s.status='closed' AND s.document_id=?1 AND o.target_type IN ('curve_definition','curve_series')",[&f.work.document_id],|r|r.get(0)).unwrap();
    assert_eq!(count, f.count());
    assert!(
        !db.prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap()
    );
    let second_doc = id();
    f.db.execute("INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES(?1,?2,'另一文档',1,1)",params![second_doc,f.work.id]).unwrap();
    assert!(
        preview(
            &f.db,
            &f.project,
            &second_doc,
            &f.work.id,
            &saved.history[0].id
        )
        .is_ok(),
        "Document is an edit context, never the owner of the Work's curves"
    );
}

#[test]
fn weighted_aggregation_preserves_locked_manual_values_and_tracks_separate_candidates() {
    let f = Fixture::new(3);
    let root = f.node(0, None, 0, "全局");
    let a = f.node(1, Some(&root), 0, "甲");
    let b = f.node(1, Some(&root), 1, "乙");
    let a1 = f.node(2, Some(&a), 0, "甲1");
    let a2 = f.node(2, Some(&a), 1, "甲2");
    let b1 = f.node(2, Some(&b), 0, "乙1");
    let b2 = f.node(2, Some(&b), 1, "乙2");
    let d = f.definition("weighted_mean");
    let lower_a = f.series(&a, &d, "下级甲");
    let lower_b = f.series(&b, &d, "下级乙");
    let higher = f.series(&root, &d, "上级");
    f.points(&lower_a, &[(&a1, 2.0, 1.0, false), (&a2, 8.0, 3.0, false)]);
    f.points(&lower_b, &[(&b1, 4.0, 1.0, false), (&b2, 10.0, 1.0, false)]);
    f.points(&higher, &[(&a, 9.0, 1.0, true)]);
    let view =
        f.apply(json!({"kind":"aggregate","seriesId":higher,"sourceSeriesIds":[lower_a,lower_b]}));
    let manual = view
        .points
        .iter()
        .find(|p| p.series_id == higher && p.node_id == a)
        .unwrap();
    assert_eq!(manual.value, 9.0);
    assert!(manual.locked);
    assert_eq!(manual.source_type, "manual");
    assert_eq!(manual.derived_value, Some(6.5));
    let automatic = view
        .points
        .iter()
        .find(|p| p.series_id == higher && p.node_id == b)
        .unwrap();
    assert_eq!(automatic.value, 7.0);
    assert_eq!(automatic.source_type, "derived");
    let upper = view
        .analysis
        .iter()
        .find(|a| a.series_id == higher)
        .unwrap();
    assert_eq!(upper.mean, Some(8.0));
    assert!(
        upper
            .samples
            .iter()
            .all(|s| s.trusted && s.candidate_trusted)
    );
    let changed = f.points(&lower_a, &[(&a1, 10.0, 1.0, false)]);
    let upper = changed
        .analysis
        .iter()
        .find(|a| a.series_id == higher)
        .unwrap();
    let authored = upper.samples.iter().find(|s| s.node_id == a).unwrap();
    assert!(authored.trusted);
    assert!(!authored.candidate_trusted);
    assert_eq!(authored.point.as_ref().unwrap().value, 9.0);
    f.apply(json!({"kind":"removePoint","seriesId":lower_b,"nodeId":b1}));
    let before = f.view();
    let count = f.count();
    let req = f
        .request(json!({"kind":"aggregate","seriesId":higher,"sourceSeriesIds":[lower_a,lower_b]}));
    assert!(f.run(&req).unwrap_err().contains("不完整"));
    assert_eq!(f.view(), before);
    assert_eq!(f.count(), count);
}

#[test]
fn transitive_stale_derived_values_are_not_used_as_trusted_inputs() {
    let f = Fixture::new(4);
    let root = f.node(0, None, 0, "根");
    let a = f.node(1, Some(&root), 0, "上");
    let b = f.node(2, Some(&a), 0, "中");
    let c = f.node(3, Some(&b), 0, "下");
    let d = f.definition("mean");
    let bottom = f.series(&b, &d, "底");
    let middle = f.series(&a, &d, "中");
    let top = f.series(&root, &d, "顶");
    f.points(&bottom, &[(&c, 3.0, 1.0, false)]);
    f.apply(json!({"kind":"aggregate","seriesId":middle,"sourceSeriesIds":[bottom]}));
    f.apply(json!({"kind":"aggregate","seriesId":top,"sourceSeriesIds":[middle]}));
    let changed = f.points(&bottom, &[(&c, 8.0, 1.0, false)]);
    for series in [&middle, &top] {
        let a = changed
            .analysis
            .iter()
            .find(|a| &a.series_id == series)
            .unwrap();
        assert_eq!(a.stale, 1);
        assert_eq!(a.scored, 0);
        assert_eq!(a.mean, None)
    }
    let req = f.request(json!({"kind":"aggregate","seriesId":top,"sourceSeriesIds":[middle]}));
    assert!(f.run(&req).unwrap_err().contains("过期"));
    f.apply(json!({"kind":"aggregate","seriesId":middle,"sourceSeriesIds":[bottom]}));
    let final_view = f.apply(json!({"kind":"aggregate","seriesId":top,"sourceSeriesIds":[middle]}));
    assert_eq!(
        final_view
            .analysis
            .iter()
            .find(|a| a.series_id == top)
            .unwrap()
            .mean,
        Some(8.0)
    );
}

#[test]
fn rejects_non_children_scope_conflicts_and_idempotency_key_reuse() {
    let mut f = Fixture::new(3);
    let root = f.node(0, None, 0, "根");
    let child = f.node(1, Some(&root), 0, "子");
    let grand = f.node(2, Some(&child), 0, "孙");
    let d = f.definition("mean");
    let series = f.series(&root, &d, "作者");
    let req=f.request(json!({"kind":"setPoints","seriesId":series,"points":[{"nodeId":child,"value":3.0,"weight":1.0,"locked":true,"annotation":"","isTurningPoint":true}]}));
    let stale = f.request(json!({"kind":"removePoint","seriesId":series,"nodeId":child}));
    let saved = f.run(&req).unwrap();
    assert_eq!(f.run(&req).unwrap(), saved);
    assert_eq!(f.run(&stale).unwrap_err(), CONFLICT);
    let newer = f.points(&series, &[(&child, 5.0, 1.0, true)]);
    assert_eq!(f.run(&req).unwrap(), newer);
    let mut bad = f.request(json!({"kind":"removePoint","seriesId":series,"nodeId":child}));
    bad.command_id = req.command_id.clone();
    assert_eq!(f.run(&bad).unwrap_err(), "IDEMPOTENCY_KEY_REUSED");
    let other = save::create_work(&mut f.db, &f.project, &f.actor, "另一作品", &id()).unwrap();
    let mut wrong = f.request(json!({"kind":"removePoint","seriesId":series,"nodeId":child}));
    wrong.document_id = other.document_id;
    assert_eq!(f.run(&wrong).unwrap_err(), MISSING);
    let invalid=f.request(json!({"kind":"setPoints","seriesId":series,"points":[{"nodeId":grand,"value":3.0,"weight":1.0,"locked":false,"annotation":"","isTurningPoint":false}]}));
    assert_eq!(f.run(&invalid).unwrap_err(), MISSING);
    f.db.execute(
        "UPDATE works SET revision=revision+1 WHERE id=?1",
        [&f.work.id],
    )
    .unwrap();
    let req_stale = stale;
    assert_eq!(f.run(&req_stale).unwrap_err(), CONFLICT);
}

#[test]
fn direct_sql_scope_guards_and_late_failure_roll_back_all_curve_state() {
    let f = Fixture::new(3);
    let root = f.node(0, None, 0, "根");
    let child = f.node(1, Some(&root), 0, "子");
    let grand = f.node(2, Some(&child), 0, "孙");
    let d = f.definition("mean");
    let s = f.series(&root, &d, "作者");
    f.points(&s, &[(&child, 4.0, 1.0, true)]);
    assert!(f.db.execute("INSERT INTO curve_points(id,series_id,work_id,node_id,value,source_type,created_at,updated_at) VALUES(?1,?2,?3,?4,1,'manual',1,1)",params![id(),s,f.work.id,grand]).is_err());
    assert!(
        f.db.execute("UPDATE curve_definitions SET scale_max=3 WHERE id=?1", [&d])
            .is_err()
    );
    assert!(
        f.db.execute(
            "UPDATE story_nodes SET parent_id=NULL WHERE id=?1",
            [&child]
        )
        .is_err()
    );
    let before = f.view();
    let count = f.count();
    let req=f.request(json!({"kind":"setPoints","seriesId":s,"points":[{"nodeId":child,"value":9.0,"weight":1.0,"locked":true,"annotation":"新值","isTurningPoint":false}]}));
    f.db.execute_batch("CREATE TEMP TRIGGER synthetic_abort BEFORE INSERT ON edit_operations WHEN NEW.operation_type='curves.edit' BEGIN SELECT RAISE(ABORT,'synthetic fault'); END;").unwrap();
    assert!(f.run(&req).is_err());
    assert_eq!(f.view(), before);
    assert_eq!(f.count(), count);
    f.db.execute_batch("DROP TRIGGER synthetic_abort").unwrap();
    let calls = std::cell::Cell::new(0);
    assert_eq!(
        mutate(&f.db, &f.project, &f.actor, &req, || {
            calls.set(calls.get() + 1);
            if calls.get() > 1 {
                Err("IDENTITY_CHANGED".into())
            } else {
                Ok(())
            }
        })
        .unwrap_err(),
        "IDENTITY_CHANGED"
    );
    assert_eq!(f.view(), before);
    assert_eq!(f.count(), count);
    assert_eq!(
        f.run(&req)
            .unwrap()
            .points
            .iter()
            .find(|p| p.series_id == s)
            .unwrap()
            .value,
        9.0
    );
}

#[test]
fn foreign_projects_cannot_supply_definitions_points_or_edit_contexts() {
    let f = Fixture::new(2);
    let root = f.node(0, None, 0, "根");
    let child = f.node(1, Some(&root), 0, "子");
    let d = f.definition("mean");
    let s = f.series(&root, &d, "作者");
    let foreign = id();
    f.db.execute(
        "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,'外部',1,1)",
        [&foreign],
    )
    .unwrap();
    let foreign_def = id();
    f.db.execute("INSERT INTO curve_definitions(id,project_id,name,metric_type,scale_min,scale_max,aggregation_method,direction,created_at,updated_at) VALUES(?1,?2,'外部','custom',0,10,'mean','neutral',1,1)",params![foreign_def,foreign]).unwrap();
    assert!(f.db.execute("INSERT INTO curve_series(id,project_id,work_id,parent_node_id,curve_definition_id,name,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,'不可混用',1,1)",params![id(),f.project,f.work.id,root,foreign_def]).is_err());
    let mut bad=f.request(json!({"kind":"createSeries","parentNodeId":root,"definitionId":foreign_def,"name":"不可混用"}));
    assert_eq!(f.run(&bad).unwrap_err(), MISSING);
    bad.project_id = foreign.clone();
    assert_eq!(f.run(&bad).unwrap_err(), INVALID);
    assert_eq!(
        read(&f.db, &foreign, &f.work.document_id, &f.work.id).unwrap_err(),
        MISSING
    );
    assert!(f.view().points.is_empty());
    assert_eq!(f.view().series[0].id, s);
    assert!(!child.is_empty());
}

#[test]
fn malformed_history_payload_is_rejected_without_touching_scores() {
    let f = Fixture::new(2);
    let root = f.node(0, None, 0, "根");
    let child = f.node(1, Some(&root), 0, "子");
    let d = f.definition("mean");
    let s = f.series(&root, &d, "作者");
    f.points(&s, &[(&child, 5.0, 1.0, true)]);
    let saved = f.view();
    let snapshot = &saved.history[0].id;
    f.db.execute("UPDATE edit_operations SET operation_data_json='{}' WHERE id=(SELECT operation_id FROM command_receipts WHERE json_extract(result_json,'$.snapshotId')=?1)",[snapshot]).unwrap();
    assert_eq!(
        read(&f.db, &f.project, &f.work.document_id, &f.work.id).unwrap_err(),
        "HISTORY_INVALID"
    );
    let value: f64 =
        f.db.query_row(
            "SELECT value FROM curve_points WHERE series_id=?1",
            [&s],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(value, 5.0);
}

#[test]
fn migration_and_lifecycle_guards_preserve_live_owners_and_existing_data() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("../../../../../crates/migration-runner/database/schema_vss_p0_baseline_retrieved_20261115.sql")).unwrap();
    let tx = db.transaction().unwrap();
    tx.execute_batch(include_str!(
        "../../../../../crates/migration-runner/database/migrations/015_story_curves.sql"
    ))
    .unwrap();
    assert!(tx.prepare("SELECT * FROM curve_points").is_ok());
    tx.rollback().unwrap();
    assert!(
        !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='curve_points')",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap()
    );
    assert!(!db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('projects') WHERE name='curve_revision')",[],|r|r.get::<_,bool>(0)).unwrap());
    let f = Fixture::new(2);
    let root = f.node(0, None, 0, "根");
    let child = f.node(1, Some(&root), 0, "子");
    let d = f.definition("mean");
    let s = f.series(&root, &d, "作者");
    f.points(&s, &[(&child, 4.0, 1.0, true)]);
    let before = f.view();
    assert!(
        f.db.execute(
            "UPDATE curve_definitions SET deleted_at=updated_at WHERE id=?1",
            [&d]
        )
        .is_err()
    );
    assert!(
        f.db.execute(
            "UPDATE curve_series SET deleted_at=updated_at WHERE id=?1",
            [&s]
        )
        .is_err()
    );
    assert!(
        f.db.execute(
            "UPDATE structure_templates SET deleted_at=updated_at WHERE id=?1",
            [&f.template]
        )
        .is_err()
    );
    assert_eq!(f.view(), before);
}

#[test]
fn finite_extreme_values_and_weights_are_aggregated_without_infinity_or_zero_filling() {
    let f = Fixture::new(3);
    let root = f.node(0, None, 0, "根");
    let a = f.node(1, Some(&root), 0, "中");
    let low = f.node(2, Some(&a), 0, "低");
    let high = f.node(2, Some(&a), 1, "高");
    let d = f.definition("weighted_mean");
    let old = f
        .view()
        .definitions
        .into_iter()
        .find(|d0| d0.id == d)
        .unwrap();
    let mut data = old.data.clone();
    data.scale_min = -1e308;
    data.scale_max = 1e308;
    f.apply(json!({"kind":"editDefinition","id":d,"expectedRevision":old.revision,"data":data}));
    let bottom = f.series(&a, &d, "下级");
    let top = f.series(&root, &d, "上级");
    f.points(
        &bottom,
        &[(&low, -1e308, 1e308, false), (&high, 1e308, 1e308, false)],
    );
    let view = f.apply(json!({"kind":"aggregate","seriesId":top,"sourceSeriesIds":[bottom]}));
    assert_eq!(
        view.points
            .iter()
            .find(|p| p.series_id == top)
            .unwrap()
            .value,
        0.0
    );
    assert_eq!(
        view.analysis
            .iter()
            .find(|a| a.series_id == top)
            .unwrap()
            .scored,
        1
    );
}
