//! Real D08 writes and sealed historical reads; no comparison write authority.
use super::*;
use crate::{manuscripts::Work, project::structure, save, studio_tests};

fn edit(db: &Connection, p: &str, a: &str, w: &Work, action: Value) -> CurveView {
    let v = read(db, p, &w.document_id, &w.id).unwrap();
    let req=serde_json::from_value(json!({"projectId":p,"documentId":w.document_id,"workId":w.id,"commandId":ids::new_id().unwrap(),"expectedRevision":v.revision,"expectedStructureRevision":v.structure_revision,"action":action})).unwrap();
    mutate(db, p, a, &req, || Ok(())).unwrap()
}
fn points(db: &Connection, p: &str, a: &str, w: &Work, series: &str, values: &[(&str, f64)]) {
    edit(
        db,
        p,
        a,
        w,
        json!({"kind":"setPoints","seriesId":series,"points":values.iter().map(|(node,value)|json!({"nodeId":node,"value":value,"weight":1,"locked":false,"annotation":"合成量表事实","isTurningPoint":false})).collect::<Vec<_>>()}),
    );
}
fn series(
    db: &Connection,
    p: &str,
    a: &str,
    w: &Work,
    parent: &str,
    definition: &str,
    name: &str,
) -> String {
    let v = edit(
        db,
        p,
        a,
        w,
        json!({"kind":"createSeries","parentNodeId":parent,"definitionId":definition,"name":name}),
    );
    v.series.iter().find(|s| s.name == name).unwrap().id.clone()
}
fn seed(db: &mut Connection, p: &str, a: &str, w: &Work) {
    evidence_tests::seed(db, p, a, w);
    let v = read(db, p, &w.document_id, &w.id).unwrap();
    let main = v.series[0].clone();
    let first = v.analysis[0].samples[0].node_id.clone();
    let gap = v.analysis[0].samples[1].node_id.clone();
    let child = v
        .nodes
        .iter()
        .find(|n| n.parent_id.as_deref() == Some(&first))
        .unwrap()
        .id
        .clone();
    let base = structure::test_dispatch(
        db,
        p,
        a,
        "structure_read",
        &json!({"workId":w.id,"documentId":w.document_id}),
    )
    .unwrap();
    let level = v
        .nodes
        .iter()
        .find(|n| n.id == child)
        .unwrap()
        .level_id
        .clone();
    let created=structure::test_dispatch(db,p,a,"structure_edit",&json!({"request":{"workId":w.id,"documentId":w.document_id,"expectedRevision":base["revision"],"commandId":ids::new_id().unwrap(),"action":{"kind":"create","parentId":gap,"levelId":level,"data":{"title":"后桅交接","summary":"","notes":"","attributes":{}}}}})).unwrap();
    let other = created["selectedId"].as_str().unwrap();
    let v = edit(
        db,
        p,
        a,
        w,
        json!({"kind":"createDefinition","data":{"templateId":null,"name":"时长（分钟）","metricType":"duration_minutes","description":"作者登记的场景时长","scaleMin":0,"scaleMax":180,"aggregationMethod":"mean","direction":"neutral","applicableLevelTypes":["container","terminal"]}}),
    );
    let duration = v
        .definitions
        .iter()
        .find(|d| d.data.metric_type == "duration_minutes")
        .unwrap()
        .id
        .clone();
    let time = series(db, p, a, w, &main.parent_node_id, &duration, "现场时长");
    points(db, p, a, w, &time, &[(&first, 30.0), (&gap, 90.0)]);
    let lower_a = series(db, p, a, w, &first, &main.definition_id, "验灯下级");
    let lower_b = series(db, p, a, w, &gap, &main.definition_id, "空泊下级");
    points(db, p, a, w, &lower_a, &[(&child, 6.5)]);
    points(db, p, a, w, &lower_b, &[(other, 2.5)]);
    // This sealed revision contains trusted automatic candidates and both units.
    edit(
        db,
        p,
        a,
        w,
        json!({"kind":"aggregate","seriesId":main.id,"sourceSeriesIds":[lower_a,lower_b]}),
    );
    // Existing manual+lock remains effective while only its candidate expires;
    // the other sample is derived, so its effective score must become stale.
    points(db, p, a, w, &lower_a, &[(&child, 8.0)]);
    points(db, p, a, w, &lower_b, &[(other, 3.5)]);
    points(db, p, a, w, &time, &[(&first, 40.0)]);
    edit(
        db,
        p,
        a,
        w,
        json!({"kind":"removePoint","seriesId":time,"nodeId":gap}),
    );
}
#[test]
fn sealed_cross_metric_history_keeps_units_missing_scores_and_manual_candidate_trust_distinct() {
    let (mut db, p) = studio_tests::migrated_memory();
    let a = ids::new_id().unwrap();
    let w = save::create_work(&mut db, &p, &a, "量表对读", &ids::new_id().unwrap()).unwrap();
    seed(&mut db, &p, &a, &w);
    let current = read(&db, &p, &w.document_id, &w.id).unwrap();
    let main = current
        .series
        .iter()
        .find(|s| s.name == "夜航记录")
        .unwrap();
    let now = current
        .analysis
        .iter()
        .find(|a| a.series_id == main.id)
        .unwrap();
    let first = &now.samples[0];
    assert!(first.trusted);
    assert!(!first.candidate_trusted);
    let point = first.point.as_ref().unwrap();
    assert_eq!(point.value, 4.25);
    assert!(point.locked);
    assert_eq!(point.derived_value, Some(6.5));
    assert!(!now.samples[1].trusted);
    assert_eq!(now.samples[1].point.as_ref().unwrap().value, 2.5);
    assert_eq!(now.scored, 1);
    let time = current
        .series
        .iter()
        .find(|s| s.name == "现场时长")
        .unwrap();
    let duration = current
        .analysis
        .iter()
        .find(|a| a.series_id == time.id)
        .unwrap();
    assert_eq!(duration.samples[0].point.as_ref().unwrap().value, 40.0);
    assert!(duration.samples[1].point.is_none());
    assert_eq!(duration.missing, 1);
    let entry = current
        .history
        .iter()
        .find(|h| h.name == "更新自动曲线候选")
        .unwrap();
    let before = db.total_changes();
    let old = preview(&db, &p, &w.document_id, &w.id, &entry.id).unwrap();
    assert_eq!(db.total_changes(), before);
    let was = old
        .analysis
        .iter()
        .find(|a| a.series_id == main.id)
        .unwrap();
    assert!(was.samples.iter().all(|s| s.trusted && s.candidate_trusted));
    assert_eq!(old.definitions.len(), 2);
    let prior = old
        .analysis
        .iter()
        .find(|a| a.series_id == time.id)
        .unwrap();
    assert_eq!(prior.samples[0].point.as_ref().unwrap().value, 30.0);
    assert_eq!(prior.samples[1].point.as_ref().unwrap().value, 90.0);
    assert_eq!(
        crate::manuscripts::get(&db, &p, &w.document_id)
            .unwrap()
            .chapters,
        w.chapters
    );
    let foreign =
        save::create_work(&mut db, &p, &a, "不属该作品", &ids::new_id().unwrap()).unwrap();
    assert!(preview(&db, &p, &foreign.document_id, &foreign.id, &entry.id).is_err());
    assert!(read(&db, &p, &foreign.document_id, &w.id).is_err());
}
#[test]
fn definition_change_does_not_reinterpret_old_curve_snapshot() {
    let (mut db, p) = studio_tests::migrated_memory();
    let a = ids::new_id().unwrap();
    let w = save::create_work(&mut db, &p, &a, "量表版本", &ids::new_id().unwrap()).unwrap();
    seed(&mut db, &p, &a, &w);
    let v = read(&db, &p, &w.document_id, &w.id).unwrap();
    let d = v
        .definitions
        .iter()
        .find(|d| d.data.metric_type == "duration_minutes")
        .unwrap();
    let entry = v.history[0].id.clone();
    let mut data = d.data.clone();
    data.description = "重新确认量表说明".into();
    let next = edit(
        &db,
        &p,
        &a,
        &w,
        json!({"kind":"editDefinition","id":d.id,"expectedRevision":d.revision,"data":data}),
    );
    let current = next.definitions.iter().find(|n| n.id == d.id).unwrap();
    assert_eq!(current.revision, d.revision + 1);
    let old = preview(&db, &p, &w.document_id, &w.id, &entry).unwrap();
    let old_d = old.definitions.iter().find(|n| n.id == d.id).unwrap();
    assert_eq!(old_d.revision, d.revision);
    assert_ne!(old_d.data.description, current.data.description);
}
#[test]
#[ignore = "synthetic real Studio transport for tests/studio-curve-comparison.mjs"]
fn chromium_transport() {
    studio_tests::serve_seeded(seed)
}
