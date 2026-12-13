use super::*;

fn work(f: &mut Fixture, name: &str) -> String {
    save::create_work(&mut f.db, &f.project, &f.actor, name, &id())
        .unwrap()
        .id
}
fn add(f: &Fixture, from: &str, to: &str, label: &str) -> String {
    let relation = id();
    f.db.execute("INSERT INTO work_relations(id,project_id,source_work_id,target_work_id,relation_type,description,created_at,updated_at)
        VALUES (?1,?2,?3,?4,?5,'沿用测线',0,0)",params![relation,f.project,from,to,label]).unwrap();
    relation
}
fn run(f: &Fixture, text: &str, filter: Option<&str>, mode: Mode) -> Captured {
    let mut query = f.query(text, vec![Kind::Work]);
    query.mode = mode;
    query.filter_work_id = filter.map(str::to_owned);
    capture(&f.db, query, &AtomicBool::new(false)).unwrap()
}

#[test]
fn verifies_both_directions_each_version_and_scoped_two_step_paths() {
    let mut f = Fixture::new();
    let seed = f.work.id.clone();
    let middle = work(&mut f, "测绘回函");
    let last = work(&mut f, "北汊书简");
    let unrelated = work(&mut f, "北汊纪行");
    let first = add(&f, &seed, &middle, "平行叙述");
    let second = add(&f, &last, &middle, "后记");
    let data = run(&f, "合成作品", None, Mode::Semantic);
    let hit = data.hits.iter().find(|h| h.target.id == last).unwrap();
    assert!(!data.hits.iter().any(|h| h.target.id == unrelated));
    let detail = resolve(&f.db, &data, &hit.id).unwrap();
    let steps = &detail.hit.evidence.as_ref().unwrap().steps;
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].relation, "作品关系（出向）");
    assert_eq!(steps[1].relation, "作品关系（入向）");
    assert_eq!(steps[0].work_relation.as_ref().unwrap().id, first);
    let p = steps[1].work_relation.as_ref().unwrap();
    assert_eq!(
        (&p.id, &p.source_work_id, &p.target_work_id, p.revision),
        (&second, &last, &middle, 1)
    );
    assert!(steps[1].context.contains("后记"));
    let direct = f.search("合成作品", vec![Kind::Work]);
    let root = direct.hits.iter().find(|h| h.target.id == seed).unwrap();
    let reference = resolve(&f.db, &direct, &root.id)
        .unwrap()
        .references
        .into_iter()
        .find(|r| r.work_relation.is_some())
        .unwrap();
    assert_eq!(
        follow(&f.db, &direct, &root.id, &reference.id).unwrap().id,
        middle
    );
    for mode in [Mode::Semantic, Mode::Literal] {
        let filtered = run(&f, "合成作品", Some(&seed), mode);
        let root = filtered.hits.iter().find(|h| h.target.id == seed).unwrap();
        assert!(
            !filtered
                .hits
                .iter()
                .any(|h| h.target.id == middle || h.target.id == last)
        );
        assert!(
            resolve(&f.db, &filtered, &root.id)
                .unwrap()
                .references
                .iter()
                .all(|r| r.work_relation.is_none())
        );
        assert_eq!(
            follow(&f.db, &filtered, &root.id, &reference.id).unwrap_err(),
            MISSING
        );
    }
    // Identical author prose after retirement and restoration is still a new revision.
    f.db.execute(
        "UPDATE work_relations SET deleted_at=1,updated_at=1,revision=2 WHERE id=?1",
        [&first],
    )
    .unwrap();
    assert_eq!(resolve(&f.db, &data, &hit.id).unwrap_err(), STALE);
    f.db.execute(
        "UPDATE work_relations SET deleted_at=NULL,updated_at=2,revision=3 WHERE id=?1",
        [&first],
    )
    .unwrap();
    assert_eq!(resolve(&f.db, &data, &hit.id).unwrap_err(), STALE);
    assert_eq!(
        follow(&f.db, &direct, &root.id, &reference.id).unwrap_err(),
        MISSING
    );
    let fresh = run(&f, "合成作品", None, Mode::Semantic);
    let dest = fresh.hits.iter().find(|h| h.target.id == last).unwrap();
    assert_eq!(
        dest.evidence.as_ref().unwrap().steps[0]
            .work_relation
            .as_ref()
            .unwrap()
            .revision,
        3
    );
    f.db.execute("UPDATE works SET archived_at=3 WHERE id=?1", [&middle])
        .unwrap();
    assert_eq!(resolve(&f.db, &fresh, &dest.id).unwrap_err(), STALE);
    assert!(
        !run(&f, "合成作品", None, Mode::Semantic)
            .hits
            .iter()
            .any(|h| h.target.id == last)
    );
}

#[test]
fn bounds_parallel_relations_excludes_private_material_and_handles_older_projects() {
    let mut f = Fixture::new();
    let other = work(&mut f, "测绘回函");
    let private = "潮位铅笔暗记";
    f.db.execute("INSERT INTO prompt_tasks(id,project_id,work_id,document_id,task_type,prompt_text,selection_snapshot_json,created_at)
        VALUES(?1,?2,?3,?4,'合成提示任务',?5,'{}',0)",params![id(),f.project,f.work.id,f.work.document_id,private]).unwrap();
    for i in 0..105 {
        add(&f, &f.work.id, &other, &format!("区域联注{i}"));
    }
    let data = f.search("合成作品", vec![Kind::Work]);
    let root = data.hits.iter().find(|h| h.target.id == f.work.id).unwrap();
    let detail = resolve(&f.db, &data, &root.id).unwrap();
    assert!(detail.references_limited);
    assert_eq!(detail.references.len(), 100);
    let work_key = Key {
        kind: Kind::Work,
        id: f.work.id.clone(),
        occurrence: None,
    };
    let mut budget = MAX_BYTES - 1;
    let (partial, limited) =
        references::read_budget(&f.db, &f.project, &work_key, &mut budget).unwrap();
    assert!(partial.is_empty() && limited);
    let ids = detail
        .references
        .iter()
        .map(|r| &r.id)
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(ids.len(), 100);
    for mode in [Mode::Literal, Mode::Semantic] {
        let mut q = f.query(private, vec![]);
        q.mode = mode;
        assert!(
            capture(&f.db, q, &AtomicBool::new(false))
                .unwrap()
                .hits
                .is_empty()
        );
    }
    assert!(!serde_json::to_string(&detail).unwrap().contains(private));
    f.db.execute_batch("ALTER TABLE work_relations RENAME TO not_in_older_schema")
        .unwrap();
    let result = resolve(&f.db, &data, &root.id).unwrap();
    assert!(result.references.iter().all(|r| r.work_relation.is_none()));
    assert!(
        result
            .references
            .iter()
            .any(|r| r.target.kind == Kind::Document)
    );
}
