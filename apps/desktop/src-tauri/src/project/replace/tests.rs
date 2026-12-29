use super::*;

fn literal_request(query: &str, replacement: &str) -> ReplaceRequest {
    ReplaceRequest {
        work_id: String::new(),
        document_id: String::new(),
        command_id: String::new(),
        expected_revision: 1,
        query: query.into(),
        replacement: replacement.into(),
        targets: vec![],
    }
}

fn replace(raw: &str, query: &str, replacement: &str, count: usize) -> Result<String, String> {
    let request = literal_request(query, replacement);
    let mut remaining = MAX_GROWTH;
    Literal::new(&request)?.apply(raw, &whole(count), &mut remaining)
}

fn whole(count: usize) -> ReplaceTarget {
    ReplaceTarget {
        chapter_id: String::new(),
        sha256: String::new(),
        count,
        selection: HitSelection::All,
    }
}

#[test]
fn whole_chapter_wire_format_is_unchanged_and_malformed_hits_never_become_all() {
    let legacy = json!({"chapterId":"chapter", "sha256":hash("XXXX"), "count":4});
    let all: ReplaceTarget = serde_json::from_value(legacy.clone()).unwrap();
    assert_eq!(json!(all), legacy);
    let request = literal_request("X", "甲");
    let literal = Literal::new(&request).unwrap();
    let mut remaining = MAX_GROWTH;
    let mut target = legacy;
    target["count"] = json!(2);
    // Even losing the entire selector cannot turn 2 of 4 into 4 of 4.
    let stripped = serde_json::from_value(target.clone()).unwrap();
    assert!(literal.apply("XXXX", &stripped, &mut remaining).is_err());
    for selection in [
        json!(null),
        json!({}),
        json!({"mode":"all"}),
        json!({"mode":"exclude","total":4}),
        json!({"mode":"exclude","total":4,"ordinals":null}),
        json!({"mode":"exclude","ordinals":[1,3]}),
        json!({"mode":"exclude","total":4,"ordinals":[1,3],"other":1}),
        json!({"mode":"exclude","total":4,"ordinals":[]}),
        json!({"mode":"exclude","total":2,"ordinals":[]}),
        json!({"mode":"exclude","total":1,"ordinals":[1]}),
        json!({"mode":"exclude","total":4,"ordinals":[1,1]}),
        json!({"mode":"exclude","total":4,"ordinals":[4,1]}),
        json!({"mode":"include","total":4,"ordinals":[1]}),
        json!({"mode":"include","total":4,"ordinals":[0,2]}),
        json!({"mode":"include","total":4,"ordinals":[1,5]}),
        json!({"mode":"include","total":4,"ordinals":[1,2.5]}),
        json!({"mode":"include","total":5,"ordinals":[1,2]}),
    ] {
        target["selection"] = selection;
        if let Ok(parsed) = serde_json::from_value(target.clone()) {
            assert!(
                literal.apply("XXXX", &parsed, &mut remaining).is_err(),
                "{target}"
            );
        }
    }
    assert_eq!(remaining, MAX_GROWTH);
}

#[test]
fn selected_hits_keep_unselected_raw_bytes_and_cross_boundary_newlines() {
    let raw = "𠮷甲\r\n乙🌊甲\r乙e\u{301}甲\n乙尾甲\r\n乙";
    let mut target = whole(2);
    let request = literal_request("甲\n乙", "$&\n新");
    let literal = Literal::new(&request).unwrap();
    let mut remaining = MAX_GROWTH;
    for selection in [
        HitSelection::Include {
            total: 4,
            ordinals: vec![2, 4],
        },
        HitSelection::Exclude {
            total: 4,
            ordinals: vec![1, 3],
        },
    ] {
        target.selection = selection;
        assert_eq!(
            literal.apply(raw, &target, &mut remaining).unwrap(),
            "𠮷甲\r\n乙🌊$&\r\n新e\u{301}甲\n乙尾$&\r\n新"
        );
    }
    target.selection = HitSelection::Include {
        total: 3,
        ordinals: vec![1, 2],
    };
    let deletion = literal_request("X", "");
    assert_eq!(
        Literal::new(&deletion)
            .unwrap()
            .apply("\rXX\nX", &target, &mut remaining)
            .unwrap(),
        "\r\n\nX"
    );
    target.count = 1;
    target.selection = HitSelection::Include {
        total: 2,
        ordinals: vec![2],
    };
    let repeated = literal_request("aa", "🌊");
    assert_eq!(
        Literal::new(&repeated)
            .unwrap()
            .apply("aaaaa", &target, &mut remaining)
            .unwrap(),
        "aa🌊a"
    );
}

#[test]
fn growth_limit_only_charges_selected_occurrences() {
    let target = ReplaceTarget {
        selection: HitSelection::Include {
            total: 100_000,
            ordinals: vec![50_000],
        },
        ..whole(1)
    };
    let raw = "X".repeat(100_000);
    let request = literal_request("X", &"b".repeat(100_000));
    let literal = Literal::new(&request).unwrap();
    let mut remaining = 99_998;
    assert!(literal.apply(&raw, &target, &mut remaining).is_err());
    assert_eq!(remaining, 99_998);
    remaining += 1;
    let text = literal.apply(&raw, &target, &mut remaining).unwrap();
    assert_eq!(remaining, 0);
    assert_eq!(
        text,
        format!(
            "{}{}{}",
            "X".repeat(49_999),
            request.replacement,
            "X".repeat(50_000)
        )
    );
}

#[test]
fn non_overlapping_literal_splices_preserve_every_unmatched_byte() {
    for (raw, query, replacement, count, expected) in [
        ("aaaaa", "aa", "$&", 2, "$&$&a"),
        ("甲甲甲", "甲甲", "", 1, "甲"),
        ("🍂e\u{301}é🍂", "🍂", "\n", 2, "\ne\u{301}é\n"),
        (
            " 甲\r\n乙\r丙\n甲\r乙\t",
            "甲\n乙",
            "$&\n新",
            2,
            " $&\r\n新\r丙\n$&\r\n新\t",
        ),
        ("一\r二\r\n三\n四", "二\r\n三", "A\r\nB", 1, "一\rA\rB\n四"),
        ("一\n二\r三\r\n四", "二\r三", "A\rB", 1, "一\nA\nB\r\n四"),
        (" \t🌊\r\n🌊\r\n", "🌊", "🌊🌊", 2, " \t🌊🌊\r\n🌊🌊\r\n"),
    ] {
        assert_eq!(replace(raw, query, replacement, count).unwrap(), expected);
    }
    assert_eq!(
        hash("abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn independent_line_breaks_survive_deletions_and_both_edges_of_an_insert() {
    for (raw, replacement, count, expected) in [
        ("甲\rX\n丙", "", 1, "甲\r\n\n丙"),
        ("\rXX\n", "", 2, "\r\n\n"),
        ("序\n甲\rX尾", "\n乙", 1, "序\n甲\r\n\n乙尾"),
        ("甲\rX\n尾", "乙\n", 1, "甲\r乙\r\n\n尾"),
        ("序\r\n甲\rX\n尾", "\n乙\n", 1, "序\r\n甲\r\r\n乙\r\n\n尾"),
        ("甲\r\nX\n尾", "", 1, "甲\r\n\n尾"),
        ("X\n甲\rX", "\r\n", 2, "\n\n甲\r\n\n"),
    ] {
        assert_eq!(replace(raw, "X", replacement, count).unwrap(), expected);
    }
}

#[test]
fn replacing_in_the_editor_view_matches_the_stored_result_for_mixed_endings() {
    let view = |s: &str| s.replace("\r\n", "\n").replace('\r', "\n");
    for left in ["", "\r", "\n", "\r\n", "\n\r", "\r\n\r"] {
        for right in ["", "\r", "\n", "\r\n", "\n\r"] {
            let raw = format!("𠮷{left}XX{right}🌊");
            for insert in ["", "\n", "\r\n甲", "乙\n", "\n丙\n"] {
                let result = replace(&raw, "X", insert, 2).unwrap();
                assert_eq!(view(&result), view(&raw).replace('X', &view(insert)));
            }
        }
    }
}

#[test]
fn boundary_bytes_count_towards_the_shared_growth_budget() {
    let request = literal_request("X", "B\n");
    let literal = Literal::new(&request).unwrap();
    let mut remaining = 3;
    assert_eq!(
        literal
            .apply("甲\rX\n尾", &whole(1), &mut remaining)
            .unwrap(),
        "甲\rB\r\n\n尾"
    );
    assert_eq!(remaining, 1);
    assert!(
        literal
            .apply("\rX\n", &whole(1), &mut remaining)
            .unwrap_err()
            .contains("64 MiB")
    );
    assert_eq!(remaining, 1);
    assert_eq!(
        literal.apply("X", &whole(1), &mut remaining).unwrap(),
        "B\n"
    );
    assert_eq!(remaining, 0);
    let deletion = literal_request("X", "");
    assert_eq!(
        Literal::new(&deletion)
            .unwrap()
            .apply("\rXX\n", &whole(2), &mut remaining)
            .unwrap(),
        "\r\n\n"
    );
    assert_eq!(remaining, 0);
}

#[test]
fn validates_utf16_limits_counts_and_expansion_before_allocation() {
    assert!(replace("甲", "", "乙", 1).is_err());
    assert!(replace("甲\r\n乙", "甲\n乙", "甲\r乙", 1).is_err());
    assert!(replace("甲", "乙", "丙", 0).is_err());
    assert!(replace("aaa", "aa", "b", 2).is_err());
    let limit = "🌊".repeat(2048);
    assert_eq!(replace(&limit, &limit, "", 1).unwrap(), "");
    assert!(replace("", &(limit + "a"), "", 1).is_err());
    let large = "b".repeat(100_000);
    assert!(replace("a", "a", &format!("{large}b"), 1).is_err());
    assert!(
        replace(&"a".repeat(700), "a", &large, 700)
            .unwrap_err()
            .contains("分批")
    );
}

#[cfg(windows)]
mod desktop {
    use super::*;
    use crate::{chapters::ChapterAction, folder::FolderGuard};
    use rusqlite::types::Value as SqlValue;
    use std::fs;
    use tempfile::TempDir;

    fn id() -> String {
        ids::new_id().unwrap()
    }

    fn fixture() -> (TempDir, Project, Work) {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("bindings");
        let root = temp.path().join("试写");
        fs::create_dir(&profile).unwrap();
        fs::create_dir(&root).unwrap();
        let mut p =
            Project::create(&profile, FolderGuard::open(&root).unwrap(), "合成项目").unwrap();
        let mut work = p.create_work("河口", &id()).unwrap();
        for (index, body) in ["  甲\r\n乙🌊甲\r乙\n\t", "暂留甲\n乙", "尾甲\r乙。"]
            .iter()
            .enumerate()
        {
            if index != 0 {
                let create = ChapterAction::Create {
                    title: "第一章".into(),
                };
                work = p
                    .edit_chapters(
                        &work.document_id,
                        work.revision,
                        &work.chapters[index - 1].id,
                        &create,
                        &id(),
                    )
                    .unwrap()
                    .work;
            }
            p.save_chapter(
                &work.document_id,
                &work.chapters[index].id,
                work.revision,
                body,
                &id(),
            )
            .unwrap();
            work = p.current_work(&work.document_id).unwrap();
        }
        (temp, p, work)
    }

    fn request(w: &Work) -> ReplaceRequest {
        ReplaceRequest {
            work_id: w.id.clone(),
            document_id: w.document_id.clone(),
            command_id: id(),
            expected_revision: w.revision,
            query: "甲\n乙".into(),
            replacement: "$&\n新".into(),
            targets: [(0, 2), (2, 1)]
                .into_iter()
                .map(|(i, count)| ReplaceTarget {
                    chapter_id: w.chapters[i].id.clone(),
                    sha256: hash(&w.chapters[i].text),
                    count,
                    selection: HitSelection::All,
                })
                .collect(),
        }
    }

    fn state(p: &Project) -> Vec<Vec<Vec<SqlValue>>> {
        [
            "works",
            "documents",
            "document_items",
            "document_sections",
            "content_blocks",
            "revisions",
            "edit_sessions",
            "command_receipts",
            "edit_operations",
            "save_checkpoints",
        ]
        .into_iter()
        .map(|table| {
            let mut query = p.db.prepare(&format!("SELECT * FROM {table}")).unwrap();
            let n = query.column_count();
            query
                .query_map([], |row| {
                    (0..n)
                        .map(|i| row.get(i))
                        .collect::<rusqlite::Result<Vec<_>>>()
                })
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap()
        })
        .collect()
    }

    #[test]
    fn replay_never_silently_accepts_or_rewrites_a_legacy_collapsed_line() {
        let (_temp, mut p, work) = fixture();
        let raw = "首\r\n甲\rX\n乙";
        p.save_chapter(
            &work.document_id,
            &work.chapters[0].id,
            work.revision,
            raw,
            &id(),
        )
        .unwrap();
        let work = p.current_work(&work.document_id).unwrap();
        let mut req = request(&work);
        req.query = "X".into();
        req.replacement.clear();
        req.targets.truncate(1);
        req.targets[0].count = 1;

        // Reproduce the former collapsed bytes with the real snapshot, delta
        // and receipt writers. Keep the original request and idempotency key.
        let collapsed = ReplaceRequest {
            query: "\nX\n".into(),
            replacement: "\n".into(),
            ..req.clone()
        };
        let batch = Batch {
            project: p.id(),
            actor: &p.binding.actor,
            request: &req,
            literal: Literal::new(&collapsed).unwrap(),
        };
        let parent = req.command(batch.project, batch.actor).unwrap();
        let tx = Transaction::new_unchecked(&p.db, TransactionBehavior::Immediate).unwrap();
        let written = batch.apply(&tx, parent, work, &[0]).unwrap();
        assert_eq!(written.chapters[0].text, "首\r\n甲\r\n乙");
        tx.commit().unwrap();
        let before = state(&p);
        assert_eq!(p.replace_chapters(&req).unwrap_err(), INVALID);
        assert_eq!(state(&p), before);
    }

    #[test]
    fn reopen_replay_and_restore_each_independent_before_version() {
        let (temp, mut p, old) = fixture();
        let req = request(&old);
        let after = p.replace_chapters(&req).unwrap();
        assert_eq!(after.revision, old.revision + 2);
        assert_eq!(after.chapters[0].text, "  $&\r\n新🌊$&\r\n新\n\t");
        assert_eq!(after.chapters[1], old.chapters[1]);
        assert_eq!(after.chapters[2].text, "尾$&\r新。");
        drop(p);
        let mut p = Project::open(
            &temp.path().join("bindings"),
            FolderGuard::open(&temp.path().join("试写")).unwrap(),
            None,
        )
        .unwrap();
        let sealed = state(&p);
        assert_eq!(p.replace_chapters(&req).unwrap().chapters, after.chapters);
        let mut changed = req.clone();
        changed.replacement.push('改');
        assert_eq!(
            p.replace_chapters(&changed).unwrap_err(),
            "IDEMPOTENCY_KEY_REUSED"
        );
        let raw: String = p.db.query_row(
            "SELECT result_json FROM command_receipts WHERE command_id=?1 AND command_type='work.replace'",
            [&req.command_id], |r| r.get(0),
        ).unwrap();
        let receipt: Receipt = serde_json::from_str(&raw).unwrap();
        assert_eq!(receipt.final_revision, after.revision);
        assert_eq!(receipt.children.len(), 2);
        assert_ne!(
            receipt.children[0].command_id,
            receipt.children[1].command_id
        );
        let doc = &old.document_id;
        for (child, at) in receipt.children.iter().zip([0, 2]) {
            // Even the first child can replay after the second advanced the document.
            assert_eq!(
                p.save_chapter(
                    doc,
                    &child.chapter_id,
                    child.revision - 1,
                    &after.chapters[at].text,
                    &child.command_id
                )
                .unwrap(),
                child.revision
            );
        }
        assert!(p.undo_candidate(doc).unwrap().is_none());
        assert_eq!(state(&p), sealed);
        let mut restored = after;
        for (child, at) in receipt.children.iter().zip([0, 2]) {
            let chapter = &child.chapter_id;
            let history = p.history_list(doc, chapter).unwrap();
            let saved = history
                .iter()
                .find(|row| row.entry.revision == child.revision && row.entry.id.starts_with("op:"))
                .unwrap();
            assert_eq!(
                p.history_preview(doc, chapter, &saved.entry.id).unwrap(),
                restored.chapters[at].text
            );
            let named = history
                .iter()
                .find(|row| row.entry.name == "批量替换前")
                .unwrap();
            assert_eq!(named.entry.id, child.snapshot_id);
            let before = p.history_preview(doc, chapter, &named.entry.id).unwrap();
            assert_eq!(before, old.chapters[at].text);
            restored = p
                .restore_version(
                    doc,
                    chapter,
                    restored.revision,
                    &named.entry.id,
                    &before,
                    &id(),
                )
                .unwrap();
            assert_eq!(restored.chapters[at].text, before);
        }
        assert_eq!(restored.chapters[1], old.chapters[1]);
        let latest = state(&p);
        assert_eq!(p.replace_chapters(&req).unwrap_err(), CONFLICT);
        assert_eq!(state(&p), latest);
    }

    #[test]
    fn stale_foreign_duplicate_out_of_order_archived_and_draft_targets_cannot_write() {
        let (_temp, mut p, work) = fixture();
        let other = p.create_work("另一部", &id()).unwrap();
        let baseline = state(&p);
        for change in 0..9 {
            let mut bad = request(&work);
            match change {
                0 => bad.targets.clear(),
                1 => bad.targets.reverse(),
                2 => bad.targets[1] = bad.targets[0].clone(),
                3 => bad.expected_revision -= 1,
                4 => bad.targets[1].count += 1,
                5 => bad.targets[1].sha256 = hash("错误预览"),
                6 => bad.targets[1].chapter_id = other.chapters[0].id.clone(),
                7 => bad.work_id = other.id.clone(),
                _ => bad.document_id = other.document_id.clone(),
            }
            assert!(p.replace_chapters(&bad).is_err());
            assert_eq!(state(&p), baseline);
        }
        let archived = p
            .edit_chapters(
                &work.document_id,
                work.revision,
                &work.chapters[2].id,
                &ChapterAction::Archive,
                &id(),
            )
            .unwrap()
            .work;
        let before = state(&p);
        assert!(p.replace_chapters(&request(&archived)).is_err());
        assert_eq!(state(&p), before);
        p.stage_checkpoint(Edit {
            document: &archived.document_id,
            chapter: Some(&archived.chapters[1].id),
            expected: archived.revision,
            text: "仍待找回",
            command: &id(),
        })
        .unwrap();
        let mut active = request(&archived);
        active.targets.truncate(1);
        let before = state(&p);
        assert!(p.replace_chapters(&active).unwrap_err().contains("草稿"));
        assert_eq!(state(&p), before);
        assert!(p.view().unwrap().drafts[0].can_restore);
    }

    #[test]
    fn same_revision_change_outside_the_match_invalidates_the_whole_preview() {
        let (_temp, mut p, old) = fixture();
        let request = request(&old);
        let shifted = json!({"text": format!("别处变化{}", old.chapters[2].text)});
        p.db.execute(
            "UPDATE content_blocks SET content_json=?1 WHERE id=?2",
            rusqlite::params![shifted.to_string(), old.chapters[2].block_id],
        )
        .unwrap();
        let before = state(&p);
        assert_eq!(p.replace_chapters(&request).unwrap_err(), CONFLICT);
        assert_eq!(state(&p), before);
    }

    #[test]
    fn failure_after_second_write_or_parent_receipt_rolls_back_entire_batch() {
        let (_temp, mut p, old) = fixture();
        let request = request(&old);
        let before = state(&p);
        for condition in [
            "NEW.operation_type='chapter.save' AND (SELECT count(*) FROM revisions
              WHERE json_extract(operation_summary,'$.name')='批量替换前')=2",
            "NEW.operation_type='work.replace'",
        ] {
            p.db.execute_batch(&format!(
                "CREATE TEMP TRIGGER abort_batch AFTER INSERT ON edit_operations
                 WHEN {condition} BEGIN SELECT RAISE(ABORT,'injected failure'); END;"
            ))
            .unwrap();
            assert_eq!(
                p.replace_chapters(&request).unwrap_err(),
                "MIGRATION_SQL_FAILED"
            );
            assert!(p.db.is_autocommit());
            assert_eq!(state(&p), before);
            p.db.execute_batch("DROP TRIGGER temp.abort_batch").unwrap();
        }
        assert_eq!(
            p.replace_chapters(&request).unwrap().revision,
            old.revision + 2
        );
    }

    #[test]
    fn tampered_child_delta_does_not_replay_as_a_verified_batch() {
        let (_temp, mut p, old) = fixture();
        let req = request(&old);
        p.replace_chapters(&req).unwrap();
        assert_eq!(
            p.db.execute(
                "UPDATE edit_operations SET inverse_data_json='{}' WHERE command_id=(
               SELECT json_extract(result_json,'$.children[0].command_id') FROM command_receipts
               WHERE command_id=?1)",
                [&req.command_id],
            )
            .unwrap(),
            1
        );
        let damaged = state(&p);
        assert_eq!(p.replace_chapters(&req).unwrap_err(), INVALID);
        assert_eq!(state(&p), damaged);
    }
}
