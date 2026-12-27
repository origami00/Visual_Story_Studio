use super::*;
use crate::variants::test_support::*;
fn inspection(current: &Variant, source: &Variant, derived: &Variant, relation: &str) -> Request {
    Request {
        project_id: current.project_id.clone(),
        work_id: current.work_id.clone(),
        node_id: current.node_id.clone(),
        current_variant_id: current.id.clone(),
        expected_revision: current.revision,
        expected_block_revision: current.block_revision,
        source_variant_id: source.id.clone(),
        derived_variant_id: derived.id.clone(),
        relation_type: relation.into(),
    }
}
fn available(value: Inspection) -> Box<Verified> {
    match value {
        Inspection::Verified { proof } => proof,
        other => panic!("expected proven origin: {other:?}"),
    }
}
fn unavailable(value: Inspection, reason: &str) {
    match value {
        Inspection::Unavailable { reason: actual } => assert_eq!(actual, reason),
        other => panic!("must not expose a body: {other:?}"),
    }
}
fn copy(f: &mut Fixture, source: &Variant, node_id: &str, relation: &str) -> (Create, Variant) {
    let mut request = derived(f, source, "copy");
    request.node_id = node_id.into();
    request.expected_node_revision = node(&f.db, &f.project, &f.work, node_id).unwrap();
    request.relation_type = Some(relation.into());
    let child = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    (request, child)
}
fn source(f: &mut Fixture, text: &str) -> Variant {
    let request = blank(f);
    let v = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    save(&mut f.db, &f.project, &f.actor, &edit(&v, text)).unwrap()
}
#[test]
fn exact_cross_chapter_forks_keep_each_recorded_source_after_edits_and_read_only_reopen() {
    let mut f = fixture();
    let a = source(&mut f, "旧来源\r\n🌊👩‍👩‍👧");
    let other = id();
    f.db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at) SELECT ?1,work_id,template_id,level_id,'跨章派生',sort_order+1,1,1 FROM story_nodes WHERE id=?2",params![other,f.node]).unwrap();
    let (b_request, b) = copy(&mut f, &a, &other, "derived_from");
    let b = save(&mut f.db, &f.project, &f.actor, &edit(&b, "B改稿\n🎬")).unwrap();
    let a2 = save(&mut f.db, &f.project, &f.actor, &edit(&a, "新来源\r\n🌊")).unwrap();
    let original_node = f.node.clone();
    let (_, fork) = copy(&mut f, &a2, &original_node, "copied_from");
    let (_, d) = copy(&mut f, &b, &other, "translated_from");
    let d = save(&mut f.db, &f.project, &f.actor, &edit(&d, "当前终稿\n🎬")).unwrap();
    let _a3 = save(&mut f.db, &f.project, &f.actor, &edit(&a2, "来源再次修改")).unwrap();
    let request = inspection(&d, &a, &b, "derived_from");
    let changes = f.db.total_changes();
    let old: Vec<(String, String)> =
        f.db.prepare("SELECT snapshot_json,snapshot_hash FROM revisions ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
    let proof = available(inspect(&f.db, &f.project, &request).unwrap());
    assert_eq!(proof.source.snapshot.text, a.text);
    assert_eq!(proof.source.snapshot.revision, 2);
    assert_eq!(proof.source.snapshot.block_id, a.block_id);
    assert_eq!(proof.current.text, d.text);
    let other_proof = available(
        inspect(
            &f.db,
            &f.project,
            &inspection(&fork, &a, &fork, "copied_from"),
        )
        .unwrap(),
    );
    assert_eq!(other_proof.source.snapshot.text, a2.text);
    assert_ne!(proof.source.id, other_proof.source.id);
    unavailable(
        inspect(&f.db, &f.project, &inspection(&d, &a, &fork, "copied_from")).unwrap(),
        "invalidEvidence",
    );
    assert_eq!(f.db.total_changes(), changes);
    let after: Vec<(String, String)> =
        f.db.prepare("SELECT snapshot_json,snapshot_hash FROM revisions ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
    assert_eq!(old, after);
    // Original command still replays its own receipt after source/target edits.
    assert!(same_state(
        &create(&mut f.db, &f.project, &f.actor, &b_request).unwrap(),
        &b
    ));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("synthetic-origins.sqlite3");
    f.db.backup(
        rusqlite::MAIN_DB,
        &path,
        None::<fn(rusqlite::backup::Progress)>,
    )
    .unwrap();
    let db =
        Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let reopened = available(inspect(&db, &f.project, &request).unwrap());
    assert_eq!(reopened.source.snapshot.text, a.text);
    assert_eq!(reopened.source.id, proof.source.id);
    let mut stale = request.clone();
    stale.expected_revision -= 1;
    assert_eq!(inspect(&db, &f.project, &stale).unwrap_err(), CONFLICT);
    let mut wrong = request;
    wrong.node_id = id();
    assert_eq!(inspect(&db, &f.project, &wrong).unwrap_err(), CONFLICT);
}
#[test]
fn missing_or_unusable_evidence_never_blocks_existing_derivation_or_receipt_replay() {
    let mut f = fixture();
    let a = source(&mut f, "引用原文");
    let mut request = derived(&f, &a, "reference");
    request.name = "合成引用".into();
    let reference = create(&mut f.db, &f.project, &f.actor, &request).unwrap();
    let n = f.node.clone();
    let (copy_request, b) = copy(&mut f, &reference, &n, "derived_from");
    assert_eq!(
        available(
            inspect(
                &f.db,
                &f.project,
                &inspection(&b, &reference, &b, "derived_from")
            )
            .unwrap()
        )
        .source
        .snapshot
        .text,
        a.text
    );
    let _a2 = save(&mut f.db, &f.project, &f.actor, &edit(&a, "引用块后来改动")).unwrap();
    let changed_reference = get(&f.db, &f.project, &f.work, &reference.id).unwrap();
    let (_, unproven) = copy(&mut f, &changed_reference, &n, "copied_from");
    unavailable(
        inspect(
            &f.db,
            &f.project,
            &inspection(&unproven, &changed_reference, &unproven, "copied_from"),
        )
        .unwrap(),
        "missingEvidence",
    );
    // Synthetic legacy fixture: original payload/hash unchanged, optional seal absent.
    f.db.execute_batch("DROP TRIGGER trg_command_receipt_immutable_update;")
        .unwrap();
    f.db.execute("UPDATE command_receipts SET result_json=json_remove(result_json,'$.origin') WHERE command_id=?1",[&copy_request.command_id]).unwrap();
    f.db.execute("UPDATE edit_operations SET operation_data_json=json_remove(operation_data_json,'$.origin') WHERE command_id=?1",[&copy_request.command_id]).unwrap();
    unavailable(
        inspect(
            &f.db,
            &f.project,
            &inspection(&b, &reference, &b, "derived_from"),
        )
        .unwrap(),
        "missingEvidence",
    );
    assert_eq!(
        create(&mut f.db, &f.project, &f.actor, &copy_request)
            .unwrap()
            .id,
        b.id
    );
    let mut altered = copy_request;
    altered.expected_source_revision = Some(99);
    assert_eq!(
        create(&mut f.db, &f.project, &f.actor, &altered).unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
}
#[test]
fn tampered_receipts_snapshots_relationships_and_document_binding_never_expose_a_source() {
    let mut f = fixture();
    let a = source(&mut f, "保全来源\r\n🎬");
    let n = f.node.clone();
    let (created, b) = copy(&mut f, &a, &n, "derived_from");
    let b = save(&mut f.db, &f.project, &f.actor, &edit(&b, "目标后来保存")).unwrap();
    let request = inspection(&b, &a, &b, "derived_from");
    let proof = available(inspect(&f.db, &f.project, &request).unwrap());
    let decoy = source(&mut f, "保全来源\r\n🎬");
    let cases = [
        "actor",
        "request",
        "source-id",
        "source-hash",
        "source-text-hash",
        "forward-body",
        "receipt-hash",
        "relation",
        "block-relation",
        "group",
        "source-node",
        "source-block-counter",
        "source-snapshot",
        "target-snapshot",
        "session-editor",
        "current-body",
        "unknown-schema",
        "duplicate-field",
    ];
    let dir = tempfile::tempdir().unwrap();
    for (i, case) in cases.iter().enumerate() {
        let path = dir.path().join(format!("tamper-{i}.sqlite3"));
        f.db.backup(
            rusqlite::MAIN_DB,
            &path,
            None::<fn(rusqlite::backup::Progress)>,
        )
        .unwrap();
        let db = Connection::open(path).unwrap();
        db.execute_batch("DROP TRIGGER trg_command_receipt_immutable_update;DROP TRIGGER trg_revision_immutable_update;").unwrap();
        // Inject damage into this disposable backup only. The original fixture
        // retains its append-only lineage and the reader still has to reject it.
        if matches!(*case, "block-relation" | "group") {
            db.execute_batch("DROP TRIGGER trg_cbr_append_only_update;")
                .unwrap();
        }
        let set_both = |field: &str, value: Value| {
            db.execute("UPDATE command_receipts SET result_json=json_set(result_json,?1,json(?2)) WHERE command_id=?3",params![field,value.to_string(),created.command_id]).unwrap();
            db.execute("UPDATE edit_operations SET operation_data_json=json_set(operation_data_json,?1,json(?2)) WHERE command_id=?3",params![field,value.to_string(),created.command_id]).unwrap();
        };
        match *case {
            "actor" => set_both("$.origin.actorId", json!(id())),
            "request" => set_both("$.origin.request.expectedSourceRevision", json!(99)),
            "source-id" => set_both(
                "$.origin.source.historyId",
                json!(history(&db, &f.project, &f.work, &decoy.id).unwrap()[0].id),
            ),
            "source-hash" => set_both("$.origin.source.snapshotHash", json!("0".repeat(64))),
            "source-text-hash" => set_both("$.origin.source.textHash", json!("0".repeat(64))),
            "unknown-schema" => set_both("$.origin.schema", json!("vss.variant_origin.v999")),
            "forward-body" => {
                db.execute("UPDATE edit_operations SET operation_data_json=json_set(operation_data_json,'$.created.text','伪造同名来源') WHERE command_id=?1",[&created.command_id]).unwrap();
            }
            "receipt-hash" => {
                db.execute(
                    "UPDATE command_receipts SET request_hash=?1 WHERE command_id=?2",
                    params!["0".repeat(64), created.command_id],
                )
                .unwrap();
            }
            "relation" => {
                db.execute("UPDATE variant_relations SET relation_type='copied_from' WHERE source_variant_id=?1 AND target_variant_id=?2",params![a.id,b.id]).unwrap();
            }
            "block-relation" => {
                db.execute("UPDATE content_block_relations SET source_block_id=?1 WHERE target_block_id=?2",params![decoy.block_id,b.block_id]).unwrap();
            }
            "group" => {
                db.execute("UPDATE content_block_relations SET operation_group_id=?1 WHERE target_block_id=?2",params![id(),b.block_id]).unwrap();
            }
            "source-node" => {
                let moved = id();
                db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at) SELECT ?1,work_id,template_id,level_id,'错绑节点',sort_order+1,1,1 FROM story_nodes WHERE id=?2",params![moved,f.node]).unwrap();
                db.execute(
                    "UPDATE content_variants SET node_id=?1 WHERE id=?2",
                    params![moved, a.id],
                )
                .unwrap();
            }
            "source-block-counter" => {
                db.execute(
                    "UPDATE content_blocks SET revision=1 WHERE id=?1",
                    [&a.block_id],
                )
                .unwrap();
            }
            "source-snapshot" | "target-snapshot" => {
                let history_id = if *case == "source-snapshot" {
                    &proof.source.id
                } else {
                    &proof.initial_history_id
                };
                let raw: String = db
                    .query_row(
                        "SELECT snapshot_json FROM revisions WHERE id=?1",
                        [history_id],
                        |r| r.get(0),
                    )
                    .unwrap();
                let mut raw: Value = serde_json::from_str(&raw).unwrap();
                raw["variant"]["text"] = json!("被修改且重新计算摘要");
                let raw = raw.to_string();
                db.execute(
                    "UPDATE revisions SET snapshot_json=?1,snapshot_hash=?2 WHERE id=?3",
                    params![raw, digest(&raw), history_id],
                )
                .unwrap();
            }
            "session-editor" => {
                db.execute("UPDATE edit_sessions SET editor_type='screenplay' WHERE id=(SELECT session_id FROM command_receipts WHERE command_id=?1)",[&created.command_id]).unwrap();
            }
            "current-body" => {
                db.execute(
                    "UPDATE content_blocks SET content_json=?1 WHERE id=?2",
                    params![body("不追加修订的篡改"), b.block_id],
                )
                .unwrap();
            }
            "duplicate-field" => {
                let raw: String = db
                    .query_row(
                        "SELECT result_json FROM command_receipts WHERE command_id=?1",
                        [&created.command_id],
                        |r| r.get(0),
                    )
                    .unwrap();
                let raw = raw.replacen('{', &format!("{{\"variant_id\":\"{}\",", b.id), 1);
                db.execute(
                    "UPDATE command_receipts SET result_json=?1 WHERE command_id=?2",
                    params![raw, created.command_id],
                )
                .unwrap();
            }
            _ => unreachable!(),
        }
        unavailable(
            inspect(&db, &f.project, &request).unwrap(),
            "invalidEvidence",
        );
        assert_eq!(
            get(&db, &f.project, &f.work, &a.id).unwrap().text,
            a.text,
            "case {case}"
        );
    }
}
#[test]
fn proof_parser_and_read_budgets_reject_unknown_duplicate_and_oversized_evidence() {
    assert!(strict::<Receipt>("{\"variant_id\":\"x\",\"variant_id\":\"x\"}").is_err());
    assert!(strict::<Receipt>("{\"variant_id\":\"x\",\"extra\":1}").is_err());
    assert!(strict::<Receipt>(&" ".repeat(RECORD_BYTES + 1)).is_err());
}

#[test]
#[ignore = "interactive synthetic transport driven by node tests/studio-variant-origins.mjs"]
fn chromium_transport() {
    crate::studio_tests::serve_seeded(|db, project, actor, work| {
        let template = id();
        let level = id();
        let original = id();
        let adapted = id();
        db.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?1,?2,'来源核验合成模板',1,1)",params![template,project]).unwrap();
        db.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,node_type,allow_children,created_at,updated_at) VALUES(?1,?2,0,'章','terminal',0,1,1)",params![level,template]).unwrap();
        db.execute(
            "UPDATE works SET structure_template_id=?1 WHERE id=?2",
            params![template, work.id],
        )
        .unwrap();
        for (index, node_id, title) in [(0, &original, "原作章"), (1, &adapted, "跨章派生")]
        {
            db.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,1,1)",params![node_id,work.id,template,level,title,index]).unwrap();
        }
        struct Seeder<'a> {
            db: &'a mut Connection,
            project: &'a str,
            actor: &'a str,
            work: &'a str,
        }
        impl Seeder<'_> {
            fn create(
                &mut self,
                node_id: &str,
                source: Option<&Variant>,
                mode: &str,
                relation: Option<&str>,
                name: &str,
            ) -> Variant {
                let request = Create {
                    project_id: self.project.into(),
                    work_id: self.work.into(),
                    node_id: node_id.into(),
                    expected_node_revision: node(self.db, self.project, self.work, node_id)
                        .unwrap(),
                    name: name.into(),
                    mode: mode.into(),
                    source_variant_id: source.map(|v| v.id.clone()),
                    expected_source_revision: source.map(|v| v.revision),
                    expected_source_block_revision: source.map(|v| v.block_revision),
                    relation_type: relation.map(str::to_owned),
                    command_id: id(),
                };
                create(self.db, self.project, self.actor, &request).unwrap()
            }
            fn save(&mut self, v: &Variant, text: &str) -> Variant {
                save(self.db, self.project, self.actor, &edit(v, text)).unwrap()
            }
        }
        let mut s = Seeder {
            db,
            project,
            actor,
            work: &work.id,
        };
        let a = s.create(&original, None, "blank", None, "原稿A");
        let a = s.save(&a, "派生前原稿\r\n🌊👩‍👩‍👧");
        let b = s.create(&adapted, Some(&a), "copy", Some("derived_from"), "跨章B");
        let b = s.save(&b, "B独立改稿\n🎬");
        let reference = s.create(
            &original,
            Some(&a),
            "reference",
            Some("references"),
            "共享引用",
        );
        let a2 = s.save(&a, "原稿后来保存\r\n🌊新开篇");
        let _fork = s.create(&original, Some(&a2), "copy", Some("copied_from"), "分叉稿");
        let changed_reference = get(s.db, project, &work.id, &reference.id).unwrap();
        let _missing = s.create(
            &adapted,
            Some(&changed_reference),
            "copy",
            Some("derived_from"),
            "缺证派生",
        );
        let c = s.create(&adapted, Some(&b), "copy", Some("copied_from"), "复制C");
        let c = s.save(&c, "C独立改稿\n🎬");
        let d = s.create(&adapted, Some(&c), "copy", Some("translated_from"), "翻译D");
        let _d = s.save(&d, "D磁盘终稿\r\n🎬");
    });
}

fn promote(f: &mut Fixture, variant_id: &str) -> (Primary, Variant) {
    let current = get(&f.db, &f.project, &f.work, variant_id).unwrap();
    let old:Option<String>=f.db.query_row("SELECT id FROM content_variants WHERE node_id=?1 AND is_primary=1 AND deleted_at IS NULL",[&current.node_id],|r|r.get(0)).optional().unwrap();
    let previous = old
        .as_deref()
        .map(|id| get(&f.db, &f.project, &f.work, id).unwrap());
    let request = Primary {
        project_id: f.project.clone(),
        work_id: f.work.clone(),
        node_id: current.node_id,
        variant_id: current.id,
        expected_revision: current.revision,
        expected_node_revision: current.node_revision,
        previous_primary_id: old,
        expected_previous_revision: previous.map(|v| v.revision),
        command_id: id(),
    };
    let after = primary(&mut f.db, &f.project, &f.actor, &request).unwrap();
    (request, after)
}
#[test]
fn demoted_source_head_and_legacy_primary_evidence_remain_exact_after_roles_return() {
    let mut f = fixture();
    let a = source(&mut f, "退位前后的正文\r\n🌊");
    let n = f.node.clone();
    let (_, b) = copy(&mut f, &a, &n, "derived_from");
    promote(&mut f, &a.id);
    let (switch, _) = promote(&mut f, &b.id);
    let demoted = get(&f.db, &f.project, &f.work, &a.id).unwrap();
    assert!(!demoted.is_primary);
    let (_, child) = copy(&mut f, &demoted, &n, "copied_from");
    let request = inspection(&child, &demoted, &child, "copied_from");
    let first = available(inspect(&f.db, &f.project, &request).unwrap());
    assert!(!first.source.snapshot.is_primary);
    assert_eq!(first.source.snapshot.revision, demoted.revision);
    promote(&mut f, &a.id);
    let returned = available(inspect(&f.db, &f.project, &request).unwrap());
    assert_eq!(returned.source.id, first.source.id);
    assert!(!returned.source.snapshot.is_primary);
    // Only disposable fixture bytes are projected to the pre-fix shape. The
    // recorded origin's source ID/hash/parent/transaction are never rewritten.
    f.db.execute_batch("DROP TRIGGER trg_command_receipt_immutable_update;")
        .unwrap();
    f.db.execute("DELETE FROM edit_operations WHERE operation_type='variant.demote' AND transaction_id=(SELECT transaction_id FROM command_receipts WHERE command_id=?1)",[&switch.command_id]).unwrap();
    f.db.execute("UPDATE command_receipts SET result_json=json_remove(result_json,'$.demotion') WHERE command_id=?1",[&switch.command_id]).unwrap();
    let legacy = available(inspect(&f.db, &f.project, &request).unwrap());
    assert_eq!(legacy.source.id, first.source.id);
    assert_eq!(legacy.source_snapshot_hash, first.source_snapshot_hash);
}
#[test]
fn a_real_origin_cannot_be_attached_to_an_unrelated_current_draft_by_forging_a_middle_edge() {
    let mut f = fixture();
    let a = source(&mut f, "真实A");
    let n = f.node.clone();
    let (_, b) = copy(&mut f, &a, &n, "derived_from");
    let x = source(&mut f, "无关X");
    let (_, d) = copy(&mut f, &x, &n, "copied_from");
    f.db.execute("INSERT INTO variant_relations(id,source_variant_id,target_variant_id,relation_type,created_at) VALUES(?1,?2,?3,'derived_from',1)",params![id(),b.id,d.id]).unwrap();
    unavailable(
        inspect(&f.db, &f.project, &inspection(&d, &a, &b, "derived_from")).unwrap(),
        "invalidEvidence",
    );
    // Removing the real physical edge also fails, although the forged path remains.
    f.db.execute(
        "DELETE FROM variant_relations WHERE source_variant_id=?1 AND target_variant_id=?2",
        params![x.id, d.id],
    )
    .unwrap();
    unavailable(
        inspect(&f.db, &f.project, &inspection(&d, &a, &b, "derived_from")).unwrap(),
        "invalidEvidence",
    );
}

#[test]
fn exact_origin_walk_has_a_total_read_budget_and_a_bounded_verified_chain() {
    let mut budget = Budget(8);
    assert!(budget.consume(8).is_ok());
    assert_eq!(budget.consume(1).unwrap_err(), BUDGET);
    let mut f = fixture();
    let a = source(&mut f, "有界链\r\n🌊");
    let n = f.node.clone();
    let (_, first) = copy(&mut f, &a, &n, "derived_from");
    let mut current = first.clone();
    for _ in 0..MAX_CHAIN {
        current = copy(&mut f, &current, &n, "copied_from").1;
    }
    available(
        inspect(
            &f.db,
            &f.project,
            &inspection(&current, &a, &first, "derived_from"),
        )
        .unwrap(),
    );
    current = copy(&mut f, &current, &n, "copied_from").1;
    unavailable(
        inspect(
            &f.db,
            &f.project,
            &inspection(&current, &a, &first, "derived_from"),
        )
        .unwrap(),
        "budgetExceeded",
    );
}
