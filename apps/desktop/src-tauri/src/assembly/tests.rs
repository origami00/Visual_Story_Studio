use super::*;

fn id() -> String {
    ids::new_id().unwrap()
}
struct Fixture {
    db: Connection,
    project: String,
    actor: String,
    work: String,
    original: String,
    first: variants::Variant,
    second: variants::Variant,
}
fn edit(v: &variants::Variant, text: &str) -> variants::Edit {
    variants::Edit {
        project_id: v.project_id.clone(),
        work_id: v.work_id.clone(),
        node_id: v.node_id.clone(),
        variant_id: v.id.clone(),
        expected_revision: v.revision,
        expected_block_revision: v.block_revision,
        text: text.into(),
        copy_on_write: v.reference,
        restore_revision_id: None,
        command_id: id(),
    }
}
fn fixture() -> Fixture {
    let (mut db, project) = crate::studio_tests::migrated_memory();
    let actor = id();
    let prose = crate::save::create_work(&mut db, &project, &actor, "合成作品", &id()).unwrap();
    let work = prose.id;
    let template = id();
    let level = id();
    db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?1,?2,'合成模板',1,1)",params![template,project]).unwrap();
    db.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,node_type,allow_children,created_at,updated_at) VALUES(?1,?2,0,'章','terminal',0,1,1)",params![level,template]).unwrap();
    db.execute(
        "UPDATE works SET structure_template_id=?1 WHERE id=?2",
        params![template, work],
    )
    .unwrap();
    let mut make = |order: i64, text: &str| {
        let node = id();
        db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at) VALUES(?1,?2,?3,?4,'同名节点',?5,1,1)",params![node,work,template,level,order]).unwrap();
        let req = variants::Create {
            project_id: project.clone(),
            work_id: work.clone(),
            node_id: node,
            expected_node_revision: 1,
            name: "同名版本".into(),
            mode: "blank".into(),
            source_variant_id: None,
            expected_source_revision: None,
            expected_source_block_revision: None,
            relation_type: None,
            command_id: id(),
        };
        let v = variants::create(&mut db, &project, &actor, &req).unwrap();
        variants::save(&mut db, &project, &actor, &edit(&v, text)).unwrap()
    };
    let first = make(0, "甲\n第一稿");
    let second = make(1, "乙\n第二稿");
    Fixture {
        db,
        project,
        actor,
        work,
        original: prose.document_id,
        first,
        second,
    }
}
impl Fixture {
    fn list(&self) -> Catalog {
        list(&self.db, &self.project, &self.work).unwrap()
    }
    fn request(&self) -> Request {
        let catalog = self.list();
        let doc = catalog.documents.first();
        let choices = match doc {
            Some(doc) => doc
                .placements
                .iter()
                .map(|p| Choice {
                    link_id: Some(p.link_id.clone()),
                    variant_id: p.variant_id.clone(),
                    include_title: p.title_item_id.is_some(),
                })
                .collect(),
            None => [&self.first, &self.second, &self.first]
                .iter()
                .enumerate()
                .map(|(i, v)| Choice {
                    variant_id: v.id.clone(),
                    link_id: None,
                    include_title: i != 2,
                })
                .collect(),
        };
        Request {
            project_id: self.project.clone(),
            work_id: self.work.clone(),
            document_id: doc.map(|d| d.document_id.clone()),
            expected_revision: doc.map_or(0, |d| d.revision),
            source_hash: catalog.source_hash,
            title: "合成选编".into(),
            choices,
            command_id: id(),
        }
    }
    fn run(&mut self, r: &Request) -> Result<Saved, String> {
        save(&mut self.db, &self.project, &self.actor, r)
    }
}
#[test]
fn stable_independent_occurrences_reorder_titles_and_remove_without_deleting_sources() {
    let mut f = fixture();
    let create = f.request();
    let saved = f.run(&create).unwrap();
    let initial = &saved.catalog.documents[0];
    assert_eq!(
        initial.placements[0].source_item_id,
        initial.placements[2].source_item_id
    );
    assert_ne!(
        initial.placements[0].body_item_id,
        initial.placements[2].body_item_id
    );
    assert_ne!(initial.placements[0].link_id, initial.placements[2].link_id);
    assert!(crate::manuscripts::get(&f.db, &f.project, &saved.document_id).is_err());
    let (novels, all) = crate::manuscripts::list(&f.db, &f.project).unwrap();
    assert_eq!(novels.len(), 1);
    assert_eq!(novels[0].document_id, f.original);
    assert_eq!(all.len(), 2);
    let mut change = f.request();
    change.choices.swap(0, 2);
    change.choices.remove(1);
    change.choices[0].include_title = true;
    change.choices[1].include_title = false;
    let updated = f.run(&change).unwrap();
    let current = &updated.catalog.documents[0];
    assert_eq!(current.revision, 2);
    assert_eq!(
        current.placements[0].body_item_id,
        initial.placements[2].body_item_id
    );
    assert_eq!(
        current.placements[1].body_item_id,
        initial.placements[0].body_item_id
    );
    assert!(current.placements[0].title_item_id.is_some());
    assert!(current.placements[1].title_item_id.is_none());
    let replay = f.run(&create).unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.catalog.documents, updated.catalog.documents);
    assert_eq!(
        history::list(&f.db, &f.project, &f.work, &saved.document_id)
            .unwrap()
            .len(),
        2
    );
    let mut clear = f.request();
    clear.choices.clear();
    assert!(
        f.run(&clear).unwrap().catalog.documents[0]
            .placements
            .is_empty()
    );
    assert_eq!(f.list().source_hash, saved.catalog.source_hash);
    assert_eq!(
        f.db.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
            .get::<_, i64>(
            0
        ))
        .unwrap(),
        0
    );
}
#[test]
fn rejects_cross_work_foreign_reuse_stale_source_and_ambiguous_replays() {
    let mut f = fixture();
    let request = f.request();
    let saved = f.run(&request).unwrap();
    let mut invalid = request.clone();
    invalid.title = "另一份".into();
    assert_eq!(
        f.run(&invalid).err().as_deref(),
        Some("IDEMPOTENCY_KEY_REUSED")
    );
    let mut invalid = f.request();
    invalid.choices[0].variant_id = f.second.id.clone();
    assert!(f.run(&invalid).is_err());
    let mut invalid = f.request();
    invalid.choices.push(invalid.choices[0].clone());
    assert!(f.run(&invalid).is_err());
    let other = crate::save::create_work(&mut f.db, &f.project, &f.actor, "另一部", &id()).unwrap();
    let mut foreign = request.clone();
    foreign.work_id = other.id.clone();
    foreign.command_id = id();
    foreign.source_hash = list(&f.db, &f.project, &other.id).unwrap().source_hash;
    assert!(f.run(&foreign).is_err());
    let mut stale = f.request();
    stale.choices.reverse();
    let changed =
        variants::save(&mut f.db, &f.project, &f.actor, &edit(&f.first, "修订稿")).unwrap();
    assert_eq!(f.run(&stale).err().as_deref(), Some(CHANGED));
    let current = f.list();
    assert_eq!(current.documents, saved.catalog.documents);
    assert!(
        current
            .sources
            .iter()
            .any(|s| s.variant.id == changed.id && s.variant.text == "修订稿")
    );
    let mut update = f.request();
    update.choices.reverse();
    let mut concurrent = update.clone();
    concurrent.command_id = id();
    f.run(&update).unwrap();
    assert_eq!(f.run(&concurrent).err().as_deref(), Some(CHANGED));
}
#[test]
fn late_abort_rolls_back_native_links_history_and_receipts_and_corruption_fails_closed() {
    let mut f = fixture();
    let created = f.run(&f.request()).unwrap();
    let mut change = f.request();
    change.choices.remove(0);
    f.db.execute_batch("CREATE TEMP TRIGGER abort_assembly BEFORE INSERT ON edit_operations WHEN NEW.operation_type='assembly.edit' BEGIN SELECT RAISE(ABORT,'late'); END;").unwrap();
    assert!(f.run(&change).is_err());
    assert_eq!(f.list().documents, created.catalog.documents);
    assert_eq!(
        history::list(&f.db, &f.project, &f.work, &created.document_id)
            .unwrap()
            .len(),
        1
    );
    f.db.execute_batch("DROP TRIGGER abort_assembly").unwrap();
    f.run(&change).unwrap();
    f.db.execute(
        "UPDATE document_items SET display_settings_json='{\"unknown\":true}' WHERE document_id=?1",
        [&created.document_id],
    )
    .unwrap();
    assert!(crate::manuscripts::list(&f.db, &f.project).is_err());
    assert!(f.run(&change).is_err());
}

#[test]
fn export_reads_only_verified_placements_in_requested_order_and_rechecks_sources() {
    let mut f = fixture();
    let saved = f.run(&f.request()).unwrap();
    let layout = &saved.catalog.documents[0];
    let ids: Vec<_> = layout
        .placements
        .iter()
        .rev()
        .map(|p| &p.body_item_id)
        .collect();
    let mut request: crate::export::Request = serde_json::from_value(json!({
        "projectId":f.project,"workId":f.work,"documentId":layout.document_id,
        "revision":layout.revision,"chapterIds":ids,"assemblySourceHash":saved.catalog.source_hash,
        "options":{"format":"txt","split":false,"includeWork":false,"includeChapter":true,
            "separation":"blank","indent":false,"lineEnding":"original","bom":false,"fileStem":""}
    }))
    .unwrap();
    let output = export::project(&f.db, &f.project, &request).unwrap();
    assert_eq!(output.chapters.len(), 3);
    assert_eq!(output.chapters[0].title, "");
    assert_eq!(output.chapters[1].title, "同名节点");
    assert_eq!(output.chapters[0].text, f.first.text);
    assert_eq!(output.chapters[1].text, f.second.text);
    assert_eq!(output.chapters[2].text, f.first.text);
    let preview = json!(crate::export::preview(&output, &request.options, None).unwrap());
    assert!(
        preview["sample"]
            .as_str()
            .unwrap()
            .starts_with(&f.first.text)
    );
    assert_eq!(
        preview["sample"]
            .as_str()
            .unwrap()
            .matches("同名节点")
            .count(),
        2
    );
    request.chapter_ids.push(request.chapter_ids[0].clone());
    assert!(export::project(&f.db, &f.project, &request).is_err());
    request.chapter_ids.pop();
    variants::save(&mut f.db, &f.project, &f.actor, &edit(&f.second, "已修改")).unwrap();
    assert_eq!(
        export::project(&f.db, &f.project, &request)
            .err()
            .as_deref(),
        Some(CHANGED)
    );
}
