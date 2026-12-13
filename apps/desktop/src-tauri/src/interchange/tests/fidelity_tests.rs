use super::*;
use crate::interchange::fidelity::Status;
fn row(kind: &str, text: &str) -> Line {
    model::line(kind, text).unwrap()
}
#[test]
fn fdx_numeric_references_preserve_exact_native_newlines_and_significant_attribute_whitespace() {
    let mut heading = model::heading("INT. 车站𠮷 - 夜", Some("42\tA\r\nB".into())).unwrap();
    heading.key = ids::new_id().unwrap();
    let doc = snapshot(vec![
        heading,
        row("action", "  灯 & 船\r\n\r停顿\n\t窗台𠮷  "),
    ]);
    let rendered = render(&doc, Format::Fdx).unwrap();
    assert!(rendered.bytes.contains("&#13;"));
    assert!(rendered.bytes.contains("&#9;"));
    assert!(rendered.bytes.contains("&#10;"));
    let parsed = parse(&rendered.file_name, rendered.bytes.as_bytes()).unwrap();
    assert_eq!(parsed.lines[1].text, doc.lines[1].text);
    assert_eq!(parsed.lines[0].scene, doc.lines[0].scene);
    assert_eq!(rendered.fidelity.status, Status::Matched);
    assert_eq!(rendered.fidelity.returned_paragraphs, Some(2));
}
#[test]
fn implicit_cue_speakers_match_but_changed_voice_groups_are_reported() {
    let clean = snapshot(vec![
        row("character_cue", "阿宁"),
        row("dialogue", "  等我𠮷。\t"),
    ]);
    assert_eq!(
        render(&clean, Format::Fdx).unwrap().fidelity.status,
        Status::Matched
    );
    let mixed = snapshot(vec![
        row("character_cue", "阿宁"),
        row("voice_over", "第一句"),
        row("dialogue", "第二句"),
    ]);
    let changed = render(&mixed, Format::Fdx).unwrap().fidelity;
    assert_eq!(changed.status, Status::Differences);
    assert_eq!(changed.changed_paragraphs, 1);
    assert_eq!(changed.examples[0].paragraph, 3);
    assert!(changed.examples[0].fields.contains(&"kind"));
}
#[test]
fn fountain_reports_whitespace_and_late_unicode_changes_from_complete_bytes_not_the_preview_sample()
{
    let text = format!("{}\r\n\r\n尾声𠮷\t  ", "𠮷字".repeat(2000));
    let doc = snapshot(vec![row("action", &text)]);
    let output = render(&doc, Format::Fountain).unwrap();
    let preview = output.preview(ids::new_id().unwrap());
    assert!(preview.truncated);
    assert!(!preview.sample.contains("尾声"));
    assert_eq!(preview.fidelity.status, Status::Differences);
    assert_eq!(preview.fidelity.changed_paragraphs, 1);
    let example = &preview.fidelity.examples[0];
    assert!(example.fields.contains(&"text"));
    let original = example.before.as_ref().unwrap();
    assert!(original.leading_omitted);
    assert!(original.text.contains("尾声𠮷"));
    assert!(original.text.contains('\r'));
    assert_eq!(preview.fidelity.output_sha256, preview.source_sha256);
    let (_, bytes) = output.into_bytes(&preview.source_sha256).unwrap();
    assert_eq!(
        format!("{:x}", Sha256::digest(bytes)),
        preview.fidelity.output_sha256
    );
}
#[test]
fn paragraph_merges_and_unpaired_rows_are_explicit_and_examples_are_bounded() {
    let doc = snapshot(vec![
        row("character_cue", "阿宁"),
        row("dialogue", "一"),
        row("dialogue", "二"),
    ]);
    let report = render(&doc, Format::Fountain).unwrap().fidelity;
    assert_eq!(report.source_paragraphs, 3);
    assert_eq!(report.returned_paragraphs, Some(2));
    assert_eq!(report.status, Status::Differences);
    assert!(
        report
            .examples
            .iter()
            .any(|e| e.fields.contains(&"paragraph") && e.after.is_none())
    );
    let many = snapshot((0..25).map(|_| row("action", "甲\r乙")).collect());
    let report = render(&many, Format::Fountain).unwrap().fidelity;
    assert_eq!(report.changed_paragraphs, 25);
    assert_eq!(report.examples.len(), 12);
    assert!(report.truncated);
}
#[test]
fn reader_budget_failure_never_claims_fidelity_and_does_not_expand_unbounded_examples() {
    let doc = snapshot(vec![row("action", &"&".repeat(230_000))]);
    let report = render(&doc, Format::Fdx).unwrap().fidelity;
    assert_eq!(report.status, Status::Unavailable);
    assert_eq!(report.returned_paragraphs, None);
    assert!(report.examples.is_empty());
}
#[test]
fn publication_rejects_any_change_to_the_checked_bytes_or_the_fidelity_digest() {
    let doc = snapshot(vec![row("action", "不覆盖本地文件𠮷")]);
    let mut changed = render(&doc, Format::Fdx).unwrap();
    let preview = changed.preview(ids::new_id().unwrap());
    changed.bytes.push(' ');
    assert_eq!(
        changed.into_bytes(&preview.source_sha256).unwrap_err(),
        "INTERCHANGE_CHANGED"
    );
    let mut changed = render(&doc, Format::Fdx).unwrap();
    let preview = changed.preview(ids::new_id().unwrap());
    changed.fidelity.output_sha256 = "0".repeat(64);
    assert_eq!(
        changed.into_bytes(&preview.source_sha256).unwrap_err(),
        "INTERCHANGE_CHANGED"
    );
}
#[test]
fn external_same_name_and_embedded_character_ids_never_gain_project_binding_permissions() {
    let (mut db, project) = studio_tests::migrated_memory();
    let actor = ids::new_id().unwrap();
    let work = save::create_work(
        &mut db,
        &project,
        &actor,
        "合成权限边界",
        &ids::new_id().unwrap(),
    )
    .unwrap();
    let original = parse("source.fdx", FDX).unwrap();
    let name = &original
        .lines
        .iter()
        .find(|r| r.kind == "character_cue")
        .unwrap()
        .text;
    let character = ids::new_id().unwrap();
    let link = ids::new_id().unwrap();
    // Synthetic pre-existing local identity; external content cannot acquire it.
    db.execute("INSERT INTO characters(id,project_id,name,character_type,created_at,updated_at) VALUES(?1,?2,?3,'人物',1,1)",rusqlite::params![character,project,name]).unwrap();
    db.execute("INSERT INTO character_work_links(id,project_id,character_id,work_id,usage_role,created_at,updated_at) VALUES(?1,?2,?3,?4,'主角',1,1)",rusqlite::params![link,project,character,work.id]).unwrap();
    let external = String::from_utf8(FDX.to_vec()).unwrap().replace(
        "</FinalDraft>",
        &format!(
            "<SmartType><Character Id=\"{}\" Name=\"{}\"/></SmartType></FinalDraft>",
            character,
            quick_xml::escape::escape(name)
        ),
    );
    let parsed = parse("untrusted.fdx", external.as_bytes()).unwrap();
    assert!(
        parsed
            .warnings
            .iter()
            .any(|w| w.contains("不会自动绑定项目人物"))
    );
    let imported = screenplay::import(
        &mut db,
        &project,
        &actor,
        &work.id,
        "同名外部稿",
        &ids::new_id().unwrap(),
        &parsed,
    )
    .unwrap();
    assert!(
        imported.lines.iter().all(|r| r.source_keys.is_none()
            && r.speech.as_ref().is_none_or(|s| s.character_id.is_none()))
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM character_work_links WHERE character_id=?1",
            [&character],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    let mut bound = imported.lines.clone();
    let cue = bound
        .iter_mut()
        .find(|r| r.kind == "character_cue")
        .unwrap();
    let speech = cue
        .speech
        .get_or_insert_with(|| model::speech(Some(name), None).unwrap());
    speech.character_id = Some(character.clone());
    speech.character_name_snapshot = Some(name.clone());
    let request = screenplay::Request {
        kind: "screenplay".into(),
        project_id: project.clone(),
        work_id: work.id.clone(),
        document_id: imported.document_id.clone(),
        expected_revision: imported.revision,
        command_id: ids::new_id().unwrap(),
        lines: bound,
    };
    screenplay::save(&mut db, &project, &actor, &request).unwrap();
    let export = ExportRequest {
        project_id: project.clone(),
        work_id: work.id.clone(),
        document_id: imported.document_id.clone(),
        revision: 2,
        format: Format::Fdx,
    };
    let before = db.total_changes();
    let rendered = render_saved(&db, &project, &actor, &export).unwrap();
    assert_eq!(db.total_changes(), before);
    assert!(!rendered.bytes.contains(&character));
    assert_eq!(rendered.fidelity.status, Status::Matched);
    let external_again = parse(&rendered.file_name, rendered.bytes.as_bytes()).unwrap();
    assert!(
        external_again
            .lines
            .iter()
            .all(|r| r.speech.as_ref().is_none_or(|s| s.character_id.is_none()))
    );
    assert!(
        screenplay::get(&db, &project, &imported.document_id)
            .unwrap()
            .lines
            .iter()
            .any(|r| r
                .speech
                .as_ref()
                .is_some_and(|s| s.character_id.as_deref() == Some(character.as_str())))
    );
}
