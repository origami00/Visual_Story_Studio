use super::*;
use crate::{history, save};
fn flag() -> AtomicBool {
    AtomicBool::new(false)
}
fn id() -> String {
    ids::new_id().unwrap()
}
fn fixture() -> (Connection, String, Request, String) {
    let (mut db, project) = crate::studio_tests::migrated_memory();
    let actor = id();
    let mut w = save::create_work(&mut db, &project, &actor, "合成归档作品", &id()).unwrap();
    let chapter = w.chapters[0].id.clone();
    let text = "归档 🎬\r\n混合\n尾\r".repeat(4096);
    let mut marks = vec![];
    for name in ["检查点甲", "检查点乙"] {
        save::save(
            &mut db,
            &project,
            &actor,
            save::Edit {
                document: &w.document_id,
                chapter: Some(&chapter),
                expected: w.revision,
                text: &text,
                command: &id(),
            },
        )
        .unwrap();
        w = manuscripts::get(&db, &project, &w.document_id).unwrap();
        marks.push(
            history::name_version(
                &mut db,
                &project,
                &actor,
                history::Named {
                    document: &w.document_id,
                    chapter: &chapter,
                    expected: w.revision,
                    name,
                    note: "合成资料",
                    command: &id(),
                },
            )
            .unwrap(),
        );
    }
    let request = Request {
        project_id: project.clone(),
        target: Target::Novel {
            work_id: w.id,
            document_id: w.document_id,
        },
        version_ids: marks,
    };
    (db, project, request, text)
}
fn snapshot(db: &Connection) -> String {
    let mut q = db
        .prepare("SELECT id,snapshot_json,snapshot_hash FROM revisions ORDER BY id")
        .unwrap();
    format!(
        "{:?}",
        q.query_map([], |r| Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?
        )))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
    )
}
#[test]
fn selected_revisions_roundtrip_with_exact_raw_rows_ancestry_and_text() {
    let (db, project, request, text) = fixture();
    let original = snapshot(&db);
    let before = db.total_changes();
    let p = build(&db, &project, &request, &flag()).unwrap();
    let bytes = encode(&p, &flag()).unwrap();
    let reopened = decode(&bytes, &flag()).unwrap();
    assert!(bytes.len() < text.len() / 4);
    assert_eq!(reopened.rows, p.rows);
    assert_eq!(db.total_changes(), before);
    assert_eq!(snapshot(&db), original);
    assert!(
        compare(&db, &project, &reopened, &flag())
            .unwrap()
            .all_equal
    );
    let v = reopened.versions.iter().find(|v| v.selected).unwrap();
    let mut joined = String::new();
    let mut start = 0;
    loop {
        let page = reopened.text_page(&v.id, &v.units[0].id, start).unwrap();
        assert!(!page.text.ends_with('\r') || page.next_start.is_none());
        joined.push_str(&page.text);
        if let Some(next) = page.next_start {
            assert!(next > start);
            start = next
        } else {
            break;
        }
    }
    assert_eq!(joined, text);
    let summary = p.summary(&bytes).unwrap();
    assert!(!summary.source_authenticated);
    assert!(summary.read_only);
    assert!(summary.source_bytes > summary.unique_bytes);
}
#[test]
fn malformed_truncated_extra_stream_wrong_header_and_hash_fail_closed() {
    let (db, project, request, _) = fixture();
    let bytes = encode(&build(&db, &project, &request, &flag()).unwrap(), &flag()).unwrap();
    for len in [0, 1, 7, 8, 15, 47, 48, 49, bytes.len() - 1] {
        assert!(decode(&bytes[..len], &flag()).is_err(), "{len}")
    }
    for pos in [0, 8, 16, 47, 48, bytes.len() - 1] {
        let mut b = bytes.clone();
        b[pos] ^= 1;
        assert!(decode(&b, &flag()).is_err(), "{pos}")
    }
    let mut extra = bytes.clone();
    extra.extend_from_slice(&bytes[48..]);
    assert!(decode(&extra, &flag()).is_err());
    let mut oversized = bytes;
    oversized[8..16].copy_from_slice(&((MAX_RAW + 1) as u64).to_le_bytes());
    assert_eq!(decode(&oversized, &flag()).unwrap_err(), BUDGET);
}
#[test]
fn advertised_decompression_budget_is_enforced_before_output_is_extended() {
    let (db, project, request, _) = fixture();
    let mut bytes = encode(&build(&db, &project, &request, &flag()).unwrap(), &flag()).unwrap();
    bytes[8..16].copy_from_slice(&1u64.to_le_bytes());
    assert_eq!(decode(&bytes, &flag()).unwrap_err(), BUDGET);
    assert_eq!(
        decode(&bytes, &AtomicBool::new(true)).unwrap_err(),
        "HISTORY_PACK_CANCELLED"
    );
}
#[test]
fn counterfeit_projection_missing_parent_or_audit_row_duplicates_are_rejected() {
    let (db, project, request, _) = fixture();
    let p = build(&db, &project, &request, &flag()).unwrap();
    let mut fake = p.clone();
    let v = fake.versions.iter_mut().find(|v| v.selected).unwrap();
    v.units[0].text_hash = hash(b"forged");
    fake.blobs.insert(hash(b"forged"), "forged".into());
    assert!(encode(&fake, &flag()).is_err());
    let mut missing = p.clone();
    let ancestor = missing
        .versions
        .iter()
        .find(|v| !v.selected)
        .unwrap()
        .id
        .clone();
    missing.versions.retain(|v| v.id != ancestor);
    assert!(encode(&missing, &flag()).is_err());
    let mut duplicate = p.clone();
    duplicate.rows.push(duplicate.rows[0].clone());
    assert!(encode(&duplicate, &flag()).is_err());
    let mut scope = p;
    scope.request.project_id = id();
    assert!(encode(&scope, &flag()).is_err());
}
#[test]
fn archive_is_not_a_write_capability_and_wrong_scope_selection_is_refused() {
    let (db, project, request, _) = fixture();
    let before = db.total_changes();
    let mut wrong = request.clone();
    wrong.project_id = id();
    assert!(build(&db, &project, &wrong, &flag()).is_err());
    wrong = request.clone();
    wrong.version_ids.push(wrong.version_ids[0].clone());
    assert!(build(&db, &project, &wrong, &flag()).is_err());
    wrong = request.clone();
    wrong.version_ids = vec![id()];
    assert!(build(&db, &project, &wrong, &flag()).is_err());
    wrong = request;
    wrong.target = Target::Novel {
        work_id: id(),
        document_id: subject(&wrong.target).1.into(),
    };
    assert!(build(&db, &project, &wrong, &flag()).is_err());
    assert_eq!(db.total_changes(), before);
}
#[test]
fn comparing_requires_the_actual_registered_project_and_unmodified_source() {
    let (db, project, request, _) = fixture();
    let p = build(&db, &project, &request, &flag()).unwrap();
    assert!(compare(&db, &id(), &p, &flag()).is_err());
    let mut changed = p.clone();
    let row = changed
        .rows
        .iter_mut()
        .find(|r| r.table == "command_receipts")
        .unwrap();
    let index = row
        .columns
        .iter()
        .position(|c| c == "request_hash")
        .unwrap();
    let text = "a".repeat(64);
    row.cells[index] = Cell::Text(hash(text.as_bytes()));
    changed.blobs.insert(hash(text.as_bytes()), text);
    let used = changed
        .rows
        .iter()
        .flat_map(|r| &r.cells)
        .filter_map(|c| {
            if let Cell::Text(h) = c {
                Some(h.clone())
            } else {
                None
            }
        })
        .chain(
            changed
                .versions
                .iter()
                .flat_map(|v| v.units.iter().map(|u| u.text_hash.clone())),
        )
        .collect::<BTreeSet<_>>();
    changed.blobs.retain(|k, _| used.contains(k));
    assert!(!compare(&db, &project, &changed, &flag()).unwrap().all_equal);
    assert_eq!(snapshot(&db), snapshot(&db));
}
#[test]
fn missing_receipt_and_invalid_text_offsets_are_rejected() {
    let (db, project, request, _) = fixture();
    let p = build(&db, &project, &request, &flag()).unwrap();
    let v = p.versions.iter().find(|v| v.selected).unwrap();
    let u = &v.units[0];
    assert!(p.text_page(&v.id, &u.id, 4).is_err());
    assert!(p.text_page(&v.id, &id(), 0).is_err());
    let mut missing = p;
    missing.rows.retain(|r| r.table != "command_receipts");
    assert!(encode(&missing, &flag()).is_err());
}
#[test]
fn compressed_eof_requires_a_complete_checksum_and_rejects_trailing_junk() {
    let (db, project, request, _) = fixture();
    let bytes = encode(&build(&db, &project, &request, &flag()).unwrap(), &flag()).unwrap();
    for removed in 1..=8 {
        assert!(decode(&bytes[..bytes.len() - removed], &flag()).is_err())
    }
    let mut extra = bytes;
    extra.push(0);
    assert!(decode(&extra, &flag()).is_err());
}
#[test]
fn row_reference_expansion_has_an_independent_budget() {
    let (db, project, request, _) = fixture();
    let mut p = build(&db, &project, &request, &flag()).unwrap();
    let text = "合成".repeat(256 * 1024);
    let h = hash(text.as_bytes());
    p.blobs.insert(h.clone(), text);
    let base = p.rows[0].clone();
    p.rows.clear();
    for n in 0..90 {
        let mut r = base.clone();
        r.columns.push(format!("synthetic_{n}"));
        r.cells.push(Cell::Text(h.clone()));
        p.rows.push(r);
    }
    assert_eq!(p.validate().unwrap_err(), BUDGET);
}
#[test]
fn screenplay_aggregate_projection_keeps_element_ids_and_original_body() {
    let (mut db, project, request, _) = fixture();
    let actor = id();
    let work = subject(&request.target).2.to_owned();
    let script =
        crate::screenplay::create(&mut db, &project, &actor, &work, "合成剧本归档", &id()).unwrap();
    let mut lines = script.lines.clone();
    lines[0].key = "opaque-script-key:合成".into();
    lines[0].text = "剧本 🎬\r\n原行\r".into();
    crate::screenplay::save(
        &mut db,
        &project,
        &actor,
        &crate::screenplay::Request {
            kind: "screenplay".into(),
            project_id: project.clone(),
            work_id: work.clone(),
            document_id: script.document_id.clone(),
            expected_revision: script.revision,
            command_id: id(),
            lines: lines.clone(),
        },
    )
    .unwrap();
    let target = Target::Screenplay {
        work_id: work,
        document_id: script.document_id,
    };
    let versions = list(&db, &project, &target, None).unwrap();
    let request = Request {
        project_id: project.clone(),
        target,
        version_ids: vec![versions.items[0].id.clone()],
    };
    let p = build(&db, &project, &request, &flag()).unwrap();
    let reopened = decode(&encode(&p, &flag()).unwrap(), &flag()).unwrap();
    assert!(
        compare(&db, &project, &reopened, &flag())
            .unwrap()
            .all_equal
    );
    let v = reopened.versions.iter().find(|v| v.selected).unwrap();
    assert_eq!(v.units[0].id, lines[0].key);
    assert_eq!(
        reopened.text_page(&v.id, &lines[0].key, 0).unwrap().text,
        lines[0].text
    );
}
#[test]
fn variant_identity_lineage_and_history_are_preserved_without_touching_source() {
    use rusqlite::OptionalExtension;
    let (mut db, project, request, _) = fixture();
    let actor = id();
    let work = subject(&request.target).2.to_owned();
    let existing:Option<(String,i64)>=db.query_row("SELECT id,revision FROM story_nodes WHERE work_id=?1 AND deleted_at IS NULL ORDER BY id LIMIT 1",[&work],|r|Ok((r.get(0)?,r.get(1)?))).optional().unwrap();
    let (node, revision) = if let Some(existing) = existing {
        existing
    } else {
        let template = id();
        let level = id();
        let node = id();
        db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at)VALUES(?1,?2,'合成归档模板',1,1)",params![template,project]).unwrap();
        db.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,node_type,allow_children,created_at,updated_at)VALUES(?1,?2,0,'章','terminal',0,1,1)",params![level,template]).unwrap();
        db.execute(
            "UPDATE works SET structure_template_id=?1 WHERE id=?2",
            params![template, work],
        )
        .unwrap();
        db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,created_at,updated_at)VALUES(?1,?2,?3,?4,'合成归档节点',1,1)",params![node,work,template,level]).unwrap();
        (node, 1)
    };
    let source = variants::create(
        &mut db,
        &project,
        &actor,
        &variants::Create {
            project_id: project.clone(),
            work_id: work.clone(),
            node_id: node.clone(),
            expected_node_revision: revision,
            name: "合成源稿".into(),
            mode: "blank".into(),
            source_variant_id: None,
            expected_source_revision: None,
            expected_source_block_revision: None,
            relation_type: None,
            command_id: id(),
        },
    )
    .unwrap();
    let source = variants::save(
        &mut db,
        &project,
        &actor,
        &variants::Edit {
            project_id: project.clone(),
            work_id: work.clone(),
            node_id: node.clone(),
            variant_id: source.id.clone(),
            expected_revision: source.revision,
            expected_block_revision: source.block_revision,
            text: "变体 🎬\r\n原文".into(),
            copy_on_write: false,
            restore_revision_id: None,
            command_id: id(),
        },
    )
    .unwrap();
    let derived = variants::create(
        &mut db,
        &project,
        &actor,
        &variants::Create {
            project_id: project.clone(),
            work_id: work.clone(),
            node_id: node.clone(),
            expected_node_revision: source.node_revision,
            name: "合成派生稿".into(),
            mode: "copy".into(),
            source_variant_id: Some(source.id.clone()),
            expected_source_revision: Some(source.revision),
            expected_source_block_revision: Some(source.block_revision),
            relation_type: Some("derived_from".into()),
            command_id: id(),
        },
    )
    .unwrap();
    let target = Target::Variant {
        work_id: work.clone(),
        node_id: node.clone(),
        variant_id: derived.id.clone(),
    };
    let versions = list(&db, &project, &target, None).unwrap();
    let req = Request {
        project_id: project.clone(),
        target,
        version_ids: vec![versions.items[0].id.clone()],
    };
    let before = snapshot(&db);
    let p = build(&db, &project, &req, &flag()).unwrap();
    assert!(p.rows.iter().any(|r| r.table == "variant_relations"));
    let reopened = decode(&encode(&p, &flag()).unwrap(), &flag()).unwrap();
    assert!(
        compare(&db, &project, &reopened, &flag())
            .unwrap()
            .all_equal
    );
    assert_eq!(snapshot(&db), before);
    assert_eq!(
        variants::get(&db, &project, &work, &source.id)
            .unwrap()
            .text,
        source.text
    );
    let v = reopened.versions.iter().find(|v| v.selected).unwrap();
    assert_eq!(
        reopened.text_page(&v.id, &derived.id, 0).unwrap().text,
        source.text
    );
    let mut wrong = req;
    wrong.target = Target::Variant {
        work_id: work,
        node_id: id(),
        variant_id: derived.id,
    };
    assert!(build(&db, &project, &wrong, &flag()).is_err());
}
#[test]
fn unknown_node_screenplay_snapshot_is_explicitly_refused_without_flattening() {
    let (mut db, project, request, _) = fixture();
    let actor = id();
    let work = subject(&request.target).2.to_owned();
    let script =
        crate::screenplay::create(&mut db, &project, &actor, &work, "合成未知格式", &id()).unwrap();
    let target = Target::Screenplay {
        work_id: work,
        document_id: script.document_id.clone(),
    };
    let prior = list(&db, &project, &target, None).unwrap();
    let id = id();
    let raw = r#"{"schema":"vss.node_screenplay_snapshot.v1","syntheticUnknown":true}"#;
    db.execute("INSERT INTO revisions(id,environment_id,project_id,subject_type,subject_id,revision_number,parent_revision_id,transaction_id,revision_kind,snapshot_scope,snapshot_schema_version,snapshot_json,snapshot_hash,integrity_status,source,created_at)VALUES(?1,'development',?2,'document',?3,?4,?5,?6,'manual','aggregate',1,?7,?8,'verified','user',1)",params![id,project,script.document_id,prior.items[0].number+1,prior.items[0].id,ids::new_id().unwrap(),raw,hash(raw.as_bytes())]).unwrap();
    let req = Request {
        project_id: project.clone(),
        target,
        version_ids: vec![id],
    };
    let before = snapshot(&db);
    let changes = db.total_changes();
    assert_eq!(
        build(&db, &project, &req, &flag()).unwrap_err(),
        "HISTORY_PACK_UNSUPPORTED"
    );
    assert_eq!(db.total_changes(), changes);
    assert_eq!(snapshot(&db), before);
}
