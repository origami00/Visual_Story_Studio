use super::*;
use crate::{assembly, screenplay, screenplay_history};
fn flag() -> AtomicBool {
    AtomicBool::new(false)
}
fn id() -> String {
    ids::new_id().unwrap()
}
fn rows(db: &Connection) -> String {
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
fn node_screenplay_archives_aggregate_secondary_evidence_and_same_transaction_references() {
    let (mut db, project, actor, initial, _) = screenplay::node::cli_fixture();
    let mut lines = initial.lines.clone();
    lines[0].text = "节点台词\r\n🎬保留".into();
    screenplay::save(
        &mut db,
        &project,
        &actor,
        &screenplay::Request {
            kind: "screenplay".into(),
            project_id: project.clone(),
            work_id: initial.work_id.clone(),
            document_id: initial.document_id.clone(),
            expected_revision: initial.revision,
            command_id: id(),
            lines,
        },
    )
    .unwrap();
    let prior =
        screenplay_history::list(&db, &project, &initial.work_id, &initial.document_id).unwrap();
    let current = screenplay::get(&db, &project, &initial.document_id).unwrap();
    screenplay_history::restore(
        &mut db,
        &project,
        &actor,
        &screenplay_history::Restore {
            project_id: project.clone(),
            work_id: initial.work_id.clone(),
            document_id: initial.document_id.clone(),
            expected_revision: current.revision,
            version_id: prior.last().unwrap().id.clone(),
            command_id: id(),
        },
    )
    .unwrap();
    let versions =
        screenplay_history::list(&db, &project, &initial.work_id, &initial.document_id).unwrap();
    let pre = versions.iter().find(|v| v.kind == "pre_restore").unwrap();
    let request = Request {
        project_id: project.clone(),
        target: Target::Screenplay {
            work_id: initial.work_id,
            document_id: initial.document_id,
        },
        version_ids: vec![pre.id.clone()],
    };
    let old = rows(&db);
    let changes = db.total_changes();
    let p = build(&db, &project, &request, &flag()).unwrap();
    assert!(p.rows.iter().any(|r| r.table == "variant_relations"));
    assert!(p.versions.iter().any(|v| v.number > pre.number));
    let read = decode(&encode(&p, &flag()).unwrap(), &flag()).unwrap();
    assert!(compare(&db, &project, &read, &flag()).unwrap().all_equal);
    let v = read.versions.iter().find(|v| v.selected).unwrap();
    assert_eq!(
        read.text_page(&v.id, &v.units[0].id, 0).unwrap().text,
        pre.snapshot.lines[0].text
    );
    assert_eq!(db.total_changes(), changes);
    assert_eq!(rows(&db), old);
    // An older aggregate from another transaction cannot satisfy a node
    // operation's aggregateRevisionId merely because it is also in the package.
    let mut cross_transaction = read.clone();
    let secondary = cross_transaction
        .rows
        .iter()
        .position(|r| {
            r.table == "edit_operations"
                && cross_transaction.text(r, "operation_type").ok()
                    == Some("screenplay.variant_content")
                && cross_transaction.text(r, "transaction_id").ok()
                    == Some(
                        cross_transaction
                            .text(
                                cross_transaction
                                    .rows
                                    .iter()
                                    .find(|r| {
                                        r.table == "revisions"
                                            && cross_transaction.text(r, "id").ok()
                                                == Some(pre.id.as_str())
                                    })
                                    .unwrap(),
                                "transaction_id",
                            )
                            .unwrap(),
                    )
        })
        .unwrap();
    let transaction = cross_transaction
        .text(&cross_transaction.rows[secondary], "transaction_id")
        .unwrap();
    let foreign = cross_transaction
        .rows
        .iter()
        .find(|r| {
            r.table == "revisions"
                && cross_transaction.text(r, "transaction_id").ok() != Some(transaction)
        })
        .unwrap();
    let foreign_id = cross_transaction.text(foreign, "id").unwrap().to_owned();
    let mut payload = limits::value(
        cross_transaction
            .text(&cross_transaction.rows[secondary], "operation_data_json")
            .unwrap(),
    )
    .unwrap();
    payload["aggregateRevisionId"] = serde_json::json!(foreign_id);
    let key = hash(payload.to_string().as_bytes());
    cross_transaction
        .blobs
        .insert(key.clone(), payload.to_string());
    let column = cross_transaction.rows[secondary]
        .columns
        .iter()
        .position(|c| c == "operation_data_json")
        .unwrap();
    let old_key = match &cross_transaction.rows[secondary].cells[column] {
        Cell::Text(key) => key.clone(),
        _ => unreachable!(),
    };
    cross_transaction.rows[secondary].cells[column] = Cell::Text(key);
    if !cross_transaction.rows.iter().any(|r| {
        r.cells
            .iter()
            .any(|c| matches!(c, Cell::Text(key) if key == &old_key))
    }) && !cross_transaction
        .versions
        .iter()
        .any(|v| v.units.iter().any(|u| u.text_hash == old_key))
    {
        cross_transaction.blobs.remove(&old_key);
    }
    let selected = cross_transaction
        .versions
        .iter()
        .find(|v| v.id == pre.id)
        .unwrap();
    let selected_row = cross_transaction
        .rows
        .iter()
        .find(|r| {
            r.table == "revisions" && cross_transaction.text(r, "id").ok() == Some(pre.id.as_str())
        })
        .unwrap();
    let snapshot = limits::value(
        cross_transaction
            .text(selected_row, "snapshot_json")
            .unwrap(),
    )
    .unwrap();
    assert!(
        validate_script_snapshot(&cross_transaction, selected_row, selected, &snapshot).is_err()
    );
    assert!(cross_transaction.validate().is_err());
    let mut bad = read.clone();
    bad.rows.retain(|r| r.table != "variant_relations");
    assert!(encode(&bad, &flag()).is_err());
}
#[test]
fn assembly_archive_retains_arrangement_without_inventing_historical_text() {
    let (mut db, project, actor, script, creation) = screenplay::node::cli_fixture();
    let catalog =
        serde_json::to_value(assembly::list(&db, &project, &script.work_id).unwrap()).unwrap();
    let create:assembly::Request=serde_json::from_value(serde_json::json!({"projectId":project,"workId":script.work_id,"documentId":null,"expectedRevision":0,"sourceHash":catalog["sourceHash"],"title":"合成编排","choices":[{"linkId":null,"variantId":creation.source_variant_id,"includeTitle":true},{"linkId":null,"variantId":creation.source_variant_id,"includeTitle":false}],"commandId":id()})).unwrap();
    let result =
        serde_json::to_value(assembly::save(&mut db, &project, &actor, &create).unwrap()).unwrap();
    let document = result["documentId"].as_str().unwrap().to_owned();
    let target = Target::Assembly {
        work_id: script.work_id.clone(),
        document_id: document.clone(),
    };
    let listed = list(&db, &project, &target, None).unwrap();
    let request = Request {
        project_id: project.clone(),
        target,
        version_ids: vec![listed.items[0].id.clone()],
    };
    let before = rows(&db);
    let changes = db.total_changes();
    let p = build(&db, &project, &request, &flag()).unwrap();
    let read = decode(&encode(&p, &flag()).unwrap(), &flag()).unwrap();
    let v = read.versions.iter().find(|v| v.selected).unwrap();
    assert!(v.units.is_empty());
    assert_eq!(v.arrangement.as_ref().unwrap().placements.len(), 2);
    assert!(read.text_page(&v.id, &id(), 0).is_err());
    assert!(compare(&db, &project, &read, &flag()).unwrap().all_equal);
    assert_eq!(rows(&db), before);
    assert_eq!(db.total_changes(), changes);
    let wrong = Request {
        target: Target::Novel {
            work_id: script.work_id,
            document_id: document,
        },
        ..request
    };
    assert_eq!(
        build(&db, &project, &wrong, &flag()).unwrap_err(),
        "HISTORY_PACK_UNSUPPORTED"
    );
}
#[test]
fn legacy_v1_is_still_readonly_and_metadata_arrays_fail_before_materialisation() {
    let (db, project, request, _) = super::tests::fixture();
    let mut p = build(&db, &project, &request, &flag()).unwrap();
    p.schema = "vss.history-pack.v1".into();
    p.limitations.clear();
    let bytes = encode(&p, &flag()).unwrap();
    let read = decode(&bytes, &flag()).unwrap();
    assert_eq!(read.schema, "vss.history-pack.v1");
    assert!(compare(&db, &project, &read, &flag()).unwrap().all_equal);
    let mut value = serde_json::to_value(p).unwrap();
    value["rows"][0]["columns"] = serde_json::json!(vec!["x"; 100_000]);
    let raw = serde_jcs::to_vec(&value).unwrap();
    let forged = frame(&raw);
    assert_eq!(decode(&forged, &flag()).unwrap_err(), BUDGET);
    let raw = format!("[{}]", vec!["null"; 2_000_001].join(","));
    assert_eq!(
        limits::inspect(raw.as_bytes(), &limits::Budget::new(None)).unwrap_err(),
        BUDGET
    );
}
fn frame(raw: &[u8]) -> Vec<u8> {
    let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
    e.write_all(raw).unwrap();
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&(raw.len() as u64).to_le_bytes());
    out.extend_from_slice(&Sha256::digest(raw));
    out.extend(e.finish().unwrap());
    out
}
#[test]
#[ignore = "independent synthetic elapsed/RSS oracle; run explicitly under an external process monitor"]
fn resource_oracle() {
    let (mut db, project, mut request, _) = super::tests::fixture();
    let document = subject(&request.target).1.to_owned();
    let w = manuscripts::get(&db, &project, &document).unwrap();
    for n in 0..30 {
        request.version_ids.push(
            crate::history::name_version(
                &mut db,
                &project,
                &id(),
                crate::history::Named {
                    document: &document,
                    chapter: &w.chapters[0].id,
                    expected: w.revision,
                    name: &format!("合成资源检查点{n}"),
                    note: "合成",
                    command: &id(),
                },
            )
            .unwrap(),
        )
    }
    let timed = |name: &str, start: std::time::Instant| {
        let elapsed = start.elapsed();
        println!("HISTORY_RESOURCE {name} {}ms", elapsed.as_millis());
        assert!(elapsed.as_secs() < 30)
    };
    let start = std::time::Instant::now();
    let p = build(&db, &project, &request, &flag()).unwrap();
    timed("build", start);
    let start = std::time::Instant::now();
    let bytes = encode(&p, &flag()).unwrap();
    timed("encode", start);
    let start = std::time::Instant::now();
    let decoded = decode(&bytes, &flag()).unwrap();
    timed("decode", start);
    let start = std::time::Instant::now();
    assert!(compare(&db, &project, &decoded, &flag()).unwrap().all_equal);
    timed("compare", start);
    println!(
        "HISTORY_RESOURCE json={} package={} evidence={}",
        p.summary(&bytes).unwrap().json_bytes,
        bytes.len(),
        p.rows.len()
    );
}
#[test]
fn annotation_adjustments_remain_exact_evidence_without_becoming_a_historical_notes_snapshot() {
    let (mut db, project, request, text) = super::tests::fixture();
    let actor = id();
    let document = subject(&request.target).1.to_owned();
    let mut work = manuscripts::get(&db, &project, &document).unwrap();
    let chapter = work.chapters[0].id.clone();
    let created = crate::annotations::change(
        &mut db,
        &project,
        &actor,
        crate::annotations::ChangeRequest {
            work_id: work.id.clone(),
            document_id: document.clone(),
            expected_revision: work.revision,
            command_id: id(),
            action: crate::annotations::Action::Create {
                kind: "author_note".into(),
                body: "合成批注".into(),
                target: crate::annotations::Selection {
                    chapter_id: chapter.clone(),
                    start: 0,
                    quote: "归档 🎬".into(),
                },
            },
        },
    )
    .unwrap();
    crate::save::save(
        &mut db,
        &project,
        &actor,
        crate::save::Edit {
            document: &document,
            chapter: Some(&chapter),
            expected: work.revision,
            text: &(text + "追加"),
            command: &id(),
        },
    )
    .unwrap();
    work = manuscripts::get(&db, &project, &document).unwrap();
    let command = id();
    crate::save::save(
        &mut db,
        &project,
        &actor,
        crate::save::Edit {
            document: &document,
            chapter: Some(&chapter),
            expected: work.revision,
            text: "新的合成正文",
            command: &command,
        },
    )
    .unwrap();
    let selected:String=db.query_row("SELECT v.id FROM revisions v JOIN command_receipts r ON r.transaction_id=v.transaction_id WHERE r.command_id=?1 AND v.subject_type='document' AND v.subject_id=?2",params![command,document],|r|r.get(0)).unwrap();
    let request = Request {
        version_ids: vec![selected],
        ..request
    };
    let before = rows(&db);
    let p = build(&db, &project, &request, &flag()).unwrap();
    let operation = p
        .rows
        .iter()
        .find(|r| {
            r.table == "edit_operations"
                && p.text(r, "operation_type").ok() == Some("comment.anchor_adjust")
        })
        .unwrap();
    let original = p.text(operation, "operation_data_json").unwrap().to_owned();
    let read = decode(&encode(&p, &flag()).unwrap(), &flag()).unwrap();
    let preserved = read
        .rows
        .iter()
        .find(|r| {
            r.table == "edit_operations"
                && read.text(r, "operation_type").ok() == Some("comment.anchor_adjust")
        })
        .unwrap();
    assert_eq!(
        read.text(preserved, "operation_data_json").unwrap(),
        original
    );
    assert!(
        read.limitations
            .iter()
            .any(|s| s.contains("没有完整批注快照"))
    );
    assert_eq!(rows(&db), before);
    let work = manuscripts::get(&db, &project, &document).unwrap();
    let note_revision: i64 = db
        .query_row(
            "SELECT revision FROM comments WHERE id=?1",
            [&created.id],
            |r| r.get(0),
        )
        .unwrap();
    crate::annotations::change(
        &mut db,
        &project,
        &actor,
        crate::annotations::ChangeRequest {
            work_id: work.id,
            document_id: document,
            expected_revision: work.revision,
            command_id: id(),
            action: crate::annotations::Action::Edit {
                id: created.id,
                version: note_revision,
                body: "当前批注改变了".into(),
            },
        },
    )
    .unwrap();
    assert!(compare(&db, &project, &read, &flag()).unwrap().all_equal);
    let mut bad = read;
    let index = bad
        .rows
        .iter()
        .position(|r| {
            r.table == "edit_operations"
                && bad.text(r, "operation_type").ok() == Some("comment.anchor_adjust")
        })
        .unwrap();
    let mut data = limits::value(&original).unwrap();
    assert!(data["anchor"]["block_revision"].is_i64());
    data["anchor"]["block_revision"] = serde_json::json!(0);
    let raw = serde_json::to_string(&data).unwrap();
    let h = hash(raw.as_bytes());
    bad.blobs.insert(h.clone(), raw);
    let cell = bad.rows[index]
        .columns
        .iter()
        .position(|s| s == "operation_data_json")
        .unwrap();
    bad.rows[index].cells[cell] = Cell::Text(h);
    let used = bad
        .rows
        .iter()
        .flat_map(|r| r.cells.iter())
        .filter_map(|c| {
            if let Cell::Text(k) = c {
                Some(k.clone())
            } else {
                None
            }
        })
        .chain(
            bad.versions
                .iter()
                .flat_map(|v| v.units.iter().map(|u| u.text_hash.clone())),
        )
        .collect::<BTreeSet<_>>();
    bad.blobs.retain(|k, _| used.contains(k));
    assert!(encode(&bad, &flag()).is_err());
}
