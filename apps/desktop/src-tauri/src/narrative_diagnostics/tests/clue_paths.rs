//! Saved domain producers, real SQLite and exact recheck identities.
use super::*;
const RULE: &str = "clue_closed_payoff_path";
impl Fixture {
    fn clue(&self, index: usize, text: &str) -> String {
        let view = self.scene(index, json!({"kind":"addClue","text":text}));
        view["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == self.nodes[index])
            .unwrap()["scene"]["clues"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .into()
    }
    fn payoff(&self, index: usize, clue: &str, target: usize, reopen: bool) {
        let view = self.view();
        let revision = view["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == self.nodes[target])
            .unwrap()["revision"]
            .clone();
        self.scene(index,json!({"kind":if reopen {"reopenClue"}else{"resolveClue"},"clueId":clue,"targetId":self.nodes[target],"targetRevision":revision}));
    }
    fn circle(&self) -> Vec<String> {
        let clues: Vec<_> = ["钟面停在黎明𠮷", "倒叙中的来信", "回声回到钟面"]
            .iter()
            .enumerate()
            .map(|(i, text)| self.clue(i, text))
            .collect();
        for (i, clue) in clues.iter().enumerate() {
            self.payoff(i, clue, (i + 1) % 3, false);
        }
        clues
    }
}
fn closed(report: &Report) -> Vec<&Finding> {
    report.findings.iter().filter(|f| f.rule == RULE).collect()
}
#[test]
fn explicit_cross_branch_payoff_path_is_readonly_precise_and_reopens_with_original_prose() {
    let mut f = Fixture::new();
    let view = f.view();
    let root = view["templates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == view["templateId"])
        .unwrap()["levels"][0]["id"]
        .clone();
    let branch = f.node(root, None, "有意倒叙的另一幕");
    f.structure(json!({"kind":"move","nodeId":f.nodes[1],"parentId":branch,"index":0}));
    let clues = f.circle();
    let before = f.view();
    let prose = crate::manuscripts::get(&f.db, &f.project, &f.work.document_id).unwrap();
    let changes = f.db.total_changes();
    let report = f.report();
    let finding = closed(&report)[0];
    assert_eq!(closed(&report).len(), 1);
    assert!(finding.observation.contains("不代表事件发生时间或阅读先后"));
    assert!(finding.question.contains("可保持原样"));
    assert!(finding.question.contains("倒叙"));
    assert_eq!(finding.evidence.len(), 6);
    let sources: BTreeSet<_> = finding
        .evidence
        .iter()
        .filter_map(|e| e.location.clue_id.as_ref())
        .collect();
    assert_eq!(sources, clues.iter().collect());
    for (i, e) in finding.evidence.iter().enumerate() {
        let checked = f.recheck(&report, finding, i);
        assert_eq!(checked.status, "current");
        assert_eq!(checked.location, Some(e.location.clone()));
        assert_eq!(e.location.project_id, f.project);
        assert_eq!(e.location.work_id, f.work.id);
        assert!(f.nodes.contains(e.location.node_id.as_ref().unwrap()));
    }
    assert_eq!(f.db.total_changes(), changes);
    assert_eq!(f.view(), before);
    assert_eq!(
        crate::manuscripts::get(&f.db, &f.project, &f.work.document_id)
            .unwrap()
            .chapters,
        prose.chapters
    );
    f.db = Connection::open(&f.path).unwrap();
    f.db.execute_batch(
        "PRAGMA foreign_keys=ON;PRAGMA recursive_triggers=ON;PRAGMA trusted_schema=OFF;",
    )
    .unwrap();
    let reopened = f.report();
    assert_eq!(reopened.snapshot, report.snapshot);
    assert_eq!(closed(&reopened)[0].evidence, finding.evidence);
    assert_eq!(
        f.db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
}
#[test]
fn reversed_structure_order_without_closed_references_is_not_a_closed_path() {
    let f = Fixture::new();
    let first = f.clue(2, "作者有意倒叙的回声");
    f.payoff(2, &first, 1, false);
    let second = f.clue(1, "提前揭示，不是错误");
    f.payoff(1, &second, 0, false);
    let report = f.report();
    assert!(closed(&report).is_empty());
    assert!(
        report
            .findings
            .iter()
            .any(|x| x.rule == "clue_earlier_payoff")
    );
    assert_eq!(
        report
            .summary
            .iter()
            .find(|s| s.label == "伏笔闭合关联组")
            .unwrap()
            .value,
        0
    );
}
#[test]
fn parallel_clues_keep_their_own_identity_and_breaking_one_does_not_erase_the_other() {
    let f = Fixture::new();
    let clues = f.circle();
    let parallel = f.clue(0, "同一回收边上的第二条独立伏笔");
    f.payoff(0, &parallel, 1, false);
    let before = f.report();
    let original = closed(&before)[0].id.clone();
    f.payoff(0, &clues[0], 1, true);
    let one = f.report();
    assert_eq!(closed(&one).len(), 1);
    assert_eq!(closed(&one)[0].id, original);
    assert!(
        closed(&one)[0]
            .evidence
            .iter()
            .any(|e| e.location.clue_id.as_deref() == Some(parallel.as_str()))
    );
    assert!(
        !closed(&one)[0]
            .evidence
            .iter()
            .any(|e| e.location.clue_id.as_deref() == Some(clues[0].as_str()))
    );
    let changed = f.recheck(&before, closed(&before)[0], 0);
    assert_eq!(changed.status, "changed");
    assert!(changed.location.is_none());
    f.payoff(0, &parallel, 1, true);
    let removed = f.recheck(&one, closed(&one)[0], 0);
    assert_eq!(removed.status, "resolved");
    assert!(removed.location.is_none());
    assert!(closed(&removed.report).is_empty());
}
#[test]
fn archived_links_are_retained_but_not_invented_as_an_active_closed_path() {
    let f = Fixture::new();
    f.circle();
    let active = f.report();
    assert_eq!(closed(&active).len(), 1);
    f.structure(json!({"kind":"archive","nodeId":f.nodes[1]}));
    let archived = f.recheck(&active, closed(&active)[0], 0);
    assert_eq!(archived.status, "resolved");
    assert!(archived.location.is_none());
    assert!(closed(&archived.report).is_empty());
    assert!(
        archived
            .report
            .findings
            .iter()
            .any(|x| x.rule == "clue_archived_payoff")
    );
    f.structure(json!({"kind":"restore","nodeId":f.nodes[1]}));
    assert_eq!(closed(&f.report()).len(), 1);
}
#[test]
fn latest_saved_order_requires_a_new_proof_without_reclassifying_a_deliberate_loop() {
    let f = Fixture::new();
    f.circle();
    let before = f.report();
    let finding = closed(&before)[0];
    f.structure(json!({"kind":"move","nodeId":f.nodes[2],"parentId":f.parent,"index":0}));
    let checked = f.recheck(&before, finding, 0);
    assert_eq!(checked.status, "changed");
    assert!(checked.location.is_none());
    let fresh = closed(&checked.report)[0];
    assert_eq!(fresh.id, finding.id);
    assert_eq!(fresh.observation, finding.observation);
    assert_eq!(f.recheck(&checked.report, fresh, 0).status, "current");
    let other = read(&f.db, &f.project, &f.other.document_id, &f.other.id).unwrap();
    assert!(closed(&other).is_empty());
    assert!(read(&f.db, &id(), &f.work.document_id, &f.work.id).is_err());
}
#[test]
fn deep_saved_reference_paths_use_bounded_iterative_traversal() {
    let count = 4096usize;
    let data = facts::Structure {
        scene_available: true,
        nodes: (0..count)
            .map(|i| facts::Node {
                id: format!("node-{i:05}"),
                title: format!("第{i}场"),
                revision: 1,
                archived: false,
                parent_id: None,
                order: i,
                scene: Some(facts::Scene {
                    goal: String::new(),
                    conflict: String::new(),
                    outcome: String::new(),
                    clues: vec![facts::Clue {
                        id: format!("clue-{i:05}"),
                        text: "明确保存的回收指向".into(),
                        target_id: Some(format!("node-{:05}", (i + 1) % count)),
                    }],
                }),
            })
            .collect(),
    };
    let mut builder = Builder {
        project: id(),
        work: id(),
        findings: vec![],
        summary: vec![],
    };
    super::super::clue_sequences::observe(&mut builder, &data).unwrap();
    assert_eq!(builder.findings.len(), 1);
    assert_eq!(builder.findings[0].evidence.len(), count * 2);
    let keys: HashSet<_> = builder.findings[0]
        .evidence
        .iter()
        .map(|e| &e.key)
        .collect();
    assert_eq!(keys.len(), count * 2);
}
#[test]
fn separate_closed_groups_have_stable_witnesses_and_do_not_absorb_one_way_bridges() {
    let mut data: facts::Structure = facts::decode(&json!({"sceneAvailable":true,"nodes":(0..5).map(|i|json!({"id":format!("n-{i}"),"title":format!("场{i}"),"revision":1,"archived":false,"parentId":null,"order":i,"scene":{"goal":"","conflict":"","outcome":"","clues":[{"id":format!("c-{i}"),"text":"保存的指向","targetId":format!("n-{}",match i {0=>1,1=>0,2=>3,3=>2,_=>0})}]}})).collect::<Vec<_>>()})).unwrap();
    data.nodes[0]
        .scene
        .as_mut()
        .unwrap()
        .clues
        .push(facts::Clue {
            id: "bridge".into(),
            text: "单向跨组联系".into(),
            target_id: Some("n-2".into()),
        });
    let build = |data: &facts::Structure| {
        let mut b = Builder {
            project: "p".into(),
            work: "w".into(),
            findings: vec![],
            summary: vec![],
        };
        super::super::clue_sequences::observe(&mut b, data).unwrap();
        b
    };
    let before = build(&data);
    assert_eq!(before.findings.len(), 2);
    assert!(before.findings.iter().all(|f| f.evidence.len() == 4));
    data.nodes.reverse();
    for n in &mut data.nodes {
        n.scene.as_mut().unwrap().clues.reverse();
    }
    assert_eq!(build(&data).findings, before.findings);
    data.nodes
        .iter_mut()
        .find(|n| n.id == "n-3")
        .unwrap()
        .archived = true;
    assert_eq!(build(&data).findings.len(), 1);
    data.scene_available = false;
    let unavailable = build(&data);
    assert!(unavailable.findings.is_empty());
    assert!(unavailable.summary.is_empty());
}
