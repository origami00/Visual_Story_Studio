//! Synthetic CLI producers for the Studio writing-activity regression only.
use super::*;
use crate::{asset_library::fixture::Picker, studio_tests};
use std::cell::RefCell;

pub(super) const ORIGINAL: &str = "合成字稿。灯塔亮了。𠮷\n下文保留。";
const REPLACEMENT: &str = "合成批次扩写十字材料𠮷🌊";
const APPEND: &str = "作者新写𠮷🌙。 \n\t";

fn parse(value: Value) -> Call {
    business_api::parse(
        &serde_json::to_vec(&json!({
            "schemaVersion":1,"environmentId":"development","command":value
        }))
        .unwrap(),
    )
    .unwrap()
}

pub(super) fn serve(reversed: bool) {
    let saved = RefCell::new(None);
    studio_tests::run_chromium_transport(
        Picker::default(),
        |db, project, actor, work| {
            let document = &work.document_id;
            let chapter = &work.chapters[0].id;
            let revision = save::save(
                db,
                project,
                actor,
                save::Edit {
                    document,
                    chapter: Some(chapter),
                    expected: work.revision,
                    text: ORIGINAL,
                    command: &id(),
                },
            )
            .unwrap();
            let Call::BatchPreview { draft } = parse(json!({"type":"batchPreview","draft":{
                "projectId":project,"batchId":id(),"items":[{
                    "commandId":id(),"documentId":document,"chapterId":chapter,
                    "expectedRevision":revision,"find":"灯塔亮了","replace":REPLACEMENT
                }]
            }})) else {
                unreachable!()
            };
            let selection = Selection {
                selected_command_ids: vec![draft.items[0].command_id.clone()],
                plan: preview(db, project, draft).unwrap(),
            };
            let Call::BatchApply { selection } =
                parse(json!({"type":"batchApply","selection":selection}))
            else {
                unreachable!()
            };
            let lease = id();
            let grant = approve(
                db,
                &lease,
                actor,
                Purpose::Execute,
                selection.clone(),
                |_| true,
            )
            .unwrap();
            let forward = operate(db, project, &lease, actor, Purpose::Execute, grant).unwrap();
            assert_eq!(forward["outcome"], "committed");
            let inverse = if reversed {
                let Call::BatchReview {
                    selection: reviewed,
                } = parse(json!({"type":"batchReview","selection":selection}))
                else {
                    unreachable!()
                };
                let report = revert::review(db, project, actor, &reviewed).unwrap();
                let Call::BatchRevert { request } = parse(json!({"type":"batchRevert","request":{
                    "selection":reviewed,"reviewFingerprint":report["reviewFingerprint"],
                    "batchId":id(),"commandIds":[id()]
                }})) else {
                    unreachable!()
                };
                let intent =
                    revert::intent(db, project, actor, Purpose::Execute, request.clone()).unwrap();
                let grant =
                    revert::approve(intent, &lease, |_, rows| rows.is_some_and(|r| r.len() == 1))
                        .unwrap();
                let result =
                    revert::operate(db, project, &lease, actor, Purpose::Execute, grant).unwrap();
                assert_eq!(result["outcome"], "committed");
                Some((request, result))
            } else {
                None
            };
            *saved.borrow_mut() = Some((selection, forward, inverse));
        },
        |path, project, actor, first| {
            let mut db = studio_tests::connect(path);
            let (selection, forward, inverse) = saved.borrow_mut().take().unwrap();
            let before = manuscripts::get(&db, project, &first.document_id).unwrap();
            let lease = id();
            let grant = approve(&db, &lease, actor, Purpose::Recover, selection, |_| true).unwrap();
            let replay = operate(&mut db, project, &lease, actor, Purpose::Recover, grant).unwrap();
            assert_eq!(replay["outcome"], "replayed");
            assert_eq!(replay["receipts"].as_array().unwrap().len(), 1);
            assert_eq!(
                replay["receipts"][0]["resultJson"],
                forward["receipts"][0]["resultJson"]
            );
            assert_eq!(replay["receipts"][0]["replayed"], true);
            if let Some((request, result)) = inverse {
                let intent =
                    revert::intent(&db, project, actor, Purpose::Recover, request).unwrap();
                let grant = revert::approve(intent, &lease, |_, rows| rows.is_none()).unwrap();
                let replay =
                    revert::operate(&mut db, project, &lease, actor, Purpose::Recover, grant)
                        .unwrap();
                assert_eq!(replay["outcome"], "replayed");
                assert_eq!(replay["receipts"].as_array().unwrap().len(), 1);
                assert_eq!(
                    replay["receipts"][0]["resultJson"],
                    result["receipts"][0]["resultJson"]
                );
                assert_eq!(replay["receipts"][0]["replayed"], true);
            }
            let after = manuscripts::get(&db, project, &first.document_id).unwrap();
            assert_eq!(json!(before), json!(after));
            let system_count = if reversed { 2 } else { 1 };
            assert_eq!(
                batch_counts(&db),
                (system_count, system_count, system_count)
            );
            let user_saves: i64 = db.query_row(
                "SELECT count(*) FROM edit_operations WHERE source='user' AND operation_type IN ('chapter.save','document.save')",
                [], |row| row.get(0),
            ).unwrap();
            // Red runs stop before typing. Partial failed UI runs still verify
            // the exact committed body instead of masking their original error.
            let base = if reversed {
                ORIGINAL.into()
            } else {
                ORIGINAL.replace("灯塔亮了", REPLACEMENT)
            };
            let expected = match user_saves {
                1 => base,
                2 => format!("{base}{APPEND}"),
                3 => format!("{base}{APPEND}").replace("作者", ""),
                _ => panic!("unexpected author save count {user_saves}"),
            };
            assert_eq!(after.chapters[0].text, expected);
            assert_eq!(after.revision, 1 + user_saves + system_count);
            let rows =
                history::list(&db, project, &after.document_id, &after.chapters[0].id).unwrap();
            for (name, expected) in [
                ("Codex 批量修改", ORIGINAL.replace("灯塔亮了", REPLACEMENT)),
                ("Codex 批量撤销", ORIGINAL.into()),
            ] {
                if name == "Codex 批量撤销" && !reversed {
                    continue;
                }
                let row = rows.iter().find(|row| row.entry.name == name).unwrap();
                assert_eq!(
                    history::preview(
                        &db,
                        project,
                        actor,
                        &after.document_id,
                        &after.chapters[0].id,
                        &row.entry.id
                    )
                    .unwrap(),
                    expected
                );
            }
        },
    );
}
