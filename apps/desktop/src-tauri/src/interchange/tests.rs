mod fidelity_tests;
use super::*;
use crate::{ids, save, screenplay_history, studio_tests};

const FOUNTAIN: &[u8] = include_bytes!("../../../tests/interchange-sample.fountain");
const FDX: &[u8] = include_bytes!("../../../tests/interchange-sample.fdx");

fn snapshot(lines: Vec<Line>) -> Snapshot {
    Snapshot {
        kind: "screenplay".into(),
        project_id: ids::new_id().unwrap(),
        work_id: ids::new_id().unwrap(),
        document_id: ids::new_id().unwrap(),
        revision: 1,
        title: "桥上的灯".into(),
        lines,
    }
}

fn comparable(lines: &[Line]) -> Vec<(String, String)> {
    lines
        .iter()
        .map(|line| (line.kind.clone(), line.text.clone()))
        .collect()
}

#[test]
fn professional_fixtures_preserve_scenes_order_unicode_voice_and_format_round_trips() {
    for (name, file) in [("Synthetic.fountain", FOUNTAIN), ("Synthetic.FDX", FDX)] {
        let parsed = parse(name, file).unwrap();
        assert_eq!(parsed.suggested_title, "桥上的灯");
        assert_eq!(parsed.lines.len(), 6);
        let scene = parsed.lines[0].scene.as_ref().unwrap();
        assert_eq!(scene.number.as_deref(), Some("42A"));
        assert_eq!(scene.location.as_deref(), Some("车站"));
        assert_eq!(scene.time.as_deref(), Some("夜"));
        assert_eq!(parsed.lines[1].text, "纸片写着“灯 & 船”，留在窗台。");
        assert_eq!(
            parsed.lines[2].speech.as_ref().unwrap().delivery.as_deref(),
            Some("低声")
        );
        assert_eq!(parsed.lines[3].text, "停顿");
        assert_eq!(parsed.lines[4].kind, "voice_over");
        assert_eq!(parsed.lines[4].speech.as_ref().unwrap().character_id, None);
        assert!(!parsed.warnings.is_empty());
        for format in [Format::Fdx, Format::Fountain] {
            let doc = snapshot(parsed.lines.clone());
            let output = render(&doc, format).unwrap();
            assert!(output.file_name.ends_with(format.extension()));
            let parsed_again = parse(&output.file_name, output.bytes.as_bytes()).unwrap();
            assert_eq!(comparable(&parsed_again.lines), comparable(&parsed.lines));
            assert_eq!(parsed_again.lines[0].scene, parsed.lines[0].scene);
            assert_eq!(parsed_again.lines[4].speech, parsed.lines[4].speech);
        }
    }
}

#[test]
fn parsers_reject_unknown_or_unsafe_input_and_preserve_fountain_visible_markers() {
    let root = |content: &str| {
        format!(
            "<FinalDraft DocumentType=\"Script\" Template=\"No\" Version=\"1\"><Content>{content}</Content></FinalDraft>"
        )
    };
    let data = |text: &str| {
        root(&format!(
            "<Paragraph Type=\"Action\"><Text>{text}</Text></Paragraph>"
        ))
    };
    for value in [
        data("&untrusted;"),
        data("&#0;"),
        data("<Remote path=\"//remote\"/>"),
        root("<Paragraph Type=\"Mystery\"><Text>words</Text></Paragraph>"),
        format!(
            "<!DOCTYPE FinalDraft [<!ENTITY ext SYSTEM 'file:///ignored'>]>{}",
            data("&ext;")
        ),
        format!("<?example path='file:///ignored'?>{}", data("content")),
        format!("{}{}", data("A"), data("B")),
        root("<Unknown/>"),
        format!("{}{}", data("A"), "trailing bytes"),
    ] {
        assert!(parse("sample.fdx", value.as_bytes()).is_err(), "{value}");
    }
    assert!(parse("sample.fdx", &vec![b' '; MAX_INPUT + 1]).is_err());
    assert!(parse("../sample.fdx", FDX).is_err());
    assert!(parse("sample.zip", FDX).is_err());
    assert!(parse("sample.fountain", b"Title: Empty\n\n").is_err());
    assert!(parse("sample.fdx", data("").as_bytes()).is_err());
    let literal = "/* draft\n\nINT. HIDDEN - DAY\n*/\n\n!line after boneyard\n";
    let parsed = parse("sample.fountain", literal.as_bytes()).unwrap();
    assert_eq!(parsed.lines[0].kind, "action");
    assert!(parsed.lines[0].text.contains("INT. HIDDEN"));
    assert_eq!(parsed.lines[1].text, "line after boneyard");
}

#[test]
fn confirm_import_is_atomic_audited_and_idempotent_on_real_sqlite() {
    let (mut db, project) = studio_tests::migrated_memory();
    let actor = ids::new_id().unwrap();
    let document = save::create_work(
        &mut db,
        &project,
        &actor,
        "合成作品",
        &ids::new_id().unwrap(),
    )
    .unwrap();
    let source = parse("合成来源.fdx", FDX).unwrap();
    let request = ids::new_id().unwrap();
    let bad_work = ids::new_id().unwrap();
    assert!(
        screenplay::import(
            &mut db,
            &project,
            &actor,
            &bad_work,
            "新剧本",
            &request,
            &source
        )
        .is_err()
    );
    db.execute_batch("CREATE TRIGGER abort_import BEFORE INSERT ON document_items WHEN NEW.sort_order=2 BEGIN SELECT RAISE(ABORT, 'synthetic failure'); END;").unwrap();
    assert!(
        screenplay::import(
            &mut db,
            &project,
            &actor,
            &document.id,
            "新剧本",
            &request,
            &source
        )
        .is_err()
    );
    let docs = crate::documents::list(&db, &project).unwrap();
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0].document_id, document.document_id);
    db.execute_batch("DROP TRIGGER abort_import;").unwrap();
    let imported = screenplay::import(
        &mut db,
        &project,
        &actor,
        &document.id,
        "新剧本",
        &request,
        &source,
    )
    .unwrap();
    let reopened = screenplay::get(&db, &project, &imported.document_id).unwrap();
    assert_ne!(reopened.document_id, document.document_id);
    assert_eq!(reopened.lines, source.lines);
    assert_eq!(reopened.revision, 1);
    let again = screenplay::import(
        &mut db,
        &project,
        &actor,
        &document.id,
        "新剧本",
        &request,
        &source,
    )
    .unwrap();
    assert_eq!(again.document_id, imported.document_id);
    let another = parse("合成来路.fountain", FOUNTAIN).unwrap();
    assert_eq!(
        screenplay::import(
            &mut db,
            &project,
            &actor,
            &document.id,
            "新剧本",
            &request,
            &another
        )
        .unwrap_err(),
        "IDEMPOTENCY_KEY_REUSED"
    );
    let proof: (String, String) = db.query_row(
        "SELECT e.target_id, json_extract(e.operation_data_json,'$.source.sha256') FROM edit_operations e WHERE e.command_id=?1 AND e.operation_type='screenplay.import'",
        [&request], |row| Ok((row.get(0)?, row.get(1)?)),
    ).unwrap();
    assert_eq!(proof, (imported.document_id.clone(), source.source.sha256));
    assert_eq!(
        screenplay_history::list(&db, &project, &document.id, &imported.document_id)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(crate::documents::list(&db, &project).unwrap().len(), 2);
}

#[test]
fn selected_import_cannot_be_retargeted_to_different_bytes_or_project() {
    let grants = ExchangeSelections::default();
    let project = ids::new_id().unwrap();
    let original = parse("合成.fountain", FOUNTAIN).unwrap();
    let digest = original.source.sha256.clone();
    let preview = grants.issue_import(project.clone(), original).unwrap();
    let mut request = ImportRequest {
        project_id: ids::new_id().unwrap(),
        work_id: ids::new_id().unwrap(),
        token: preview.token.clone(),
        source_sha256: digest.clone(),
        title: "合成".into(),
        command_id: ids::new_id().unwrap(),
    };
    assert_eq!(
        grants
            .import::<()>(&request, |_| panic!("must not commit"))
            .unwrap_err(),
        "INTERCHANGE_PREVIEW_EXPIRED"
    );
    request.project_id = project;
    request.source_sha256 = "0".repeat(64);
    assert_eq!(
        grants
            .import::<()>(&request, |_| panic!("must not commit"))
            .unwrap_err(),
        "INTERCHANGE_CHANGED"
    );
    request.source_sha256 = digest;
    assert_eq!(
        grants
            .import(&request, |source| Ok(source.lines.len()))
            .unwrap(),
        6
    );
    grants.release(&request.token).unwrap();
    assert_eq!(
        grants
            .import::<()>(&request, |_| panic!("must not commit"))
            .unwrap_err(),
        "INTERCHANGE_PREVIEW_EXPIRED"
    );
}
