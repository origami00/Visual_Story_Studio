//! Imported bodies are limited in UTF-8 bytes. A legal body at the limit
//! exceeds the project search record budget once SQLite's JSON wraps it.
use super::{Format, LineEnding, Options, Request, Separation, manuscript, text};
use crate::{
    bootstrap, ids, manuscripts,
    project::Project,
    project_search::{self, Kind, Mode, Query},
    save::{self, Edit, ImportChapter, ImportManuscript},
    studio_tests,
};
use std::sync::atomic::AtomicBool;

#[test]
#[ignore = "8 MiB manuscript import, two SQLite reopens, edit, search and TXT rendering"]
fn eight_mib_single_chapter_after_edit() {
    const LIMIT: usize = 8 * 1024 * 1024;
    let id = || ids::new_id().unwrap();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("roundtrip.sqlite");
    let project = id();
    let actor = id();
    bootstrap::initialize(root.path(), &path, &project, "合成项目").unwrap();
    let mut db = studio_tests::migrate_and_connect(root.path(), &path, &project);

    let start = "第一章 岸边\r\n　晚潮。船上写着 \"𠮷\"。\n\te\u{301}  \r";
    let end = "\r\n旧灯亮了。\r回港。\n　 ";
    let room = LIMIT - start.len() - end.len();
    let mut body = String::with_capacity(LIMIT);
    body.push_str(start);
    body.push_str(&"舟".repeat(room / "舟".len()));
    body.push_str(&" ".repeat(room % "舟".len()));
    body.push_str(end);
    assert_eq!(body.len(), LIMIT);
    let input = ImportManuscript {
        name: "晚潮".into(),
        command_id: id(),
        chapters: vec![ImportChapter {
            title: "第一章 岸边".into(),
            text: body,
        }],
    };
    let imported = save::import_manuscript(&mut db, &project, &actor, &input).unwrap();
    assert_eq!(imported.revision, 1);
    assert_eq!(imported.chapters.len(), 1);
    let mut request = Request {
        project_id: project.clone(),
        work_id: imported.id,
        document_id: imported.document_id,
        revision: imported.revision,
        chapter_ids: vec![imported.chapters[0].id.clone()],
        assembly_source_hash: None,
        options: Options {
            format: Format::Txt,
            split: false,
            include_work: false,
            include_chapter: false,
            separation: Separation::None,
            indent: false,
            line_ending: LineEnding::Original,
            bom: false,
            file_stem: String::new(),
        },
    };
    drop(db);

    let mut db = studio_tests::connect(&path);
    let saved = manuscripts::get(&db, &project, &request.document_id).unwrap();
    assert_eq!(saved.chapters.len(), 1);
    assert_eq!(saved.chapters[0].id, request.chapter_ids[0]);
    assert!(saved.chapters[0].text == input.chapters[0].text);
    let edited = saved.chapters[0].text.replacen("旧灯", "新灯", 1);
    assert_eq!(edited.len(), LIMIT);
    assert!(edited.ends_with("\r\n新灯亮了。\r回港。\n　 "));
    let edit = Edit {
        document: &request.document_id,
        chapter: Some(&request.chapter_ids[0]),
        expected: request.revision,
        text: &edited,
        command: &id(),
    };
    request.revision = save::save(&mut db, &project, &actor, edit).unwrap();
    assert_eq!(request.revision, 2);
    drop(db);

    let db = studio_tests::connect(&path);
    let work = Project::fixture_export_work(&db, &project, &actor, &request).unwrap();
    let bytes = text::render(&manuscript(&work), &request.options).unwrap();
    assert_eq!(bytes.len(), LIMIT);
    assert!(bytes == edited.as_bytes());

    // The same term is present in the work title and the oversized body.
    // Search must report that it skipped only the body, while retaining the title.
    let query = Query {
        mode: Mode::Literal,
        project_id: project,
        document_id: request.document_id,
        work_id: request.work_id,
        request_id: id(),
        text: "晚潮".into(),
        filter_work_id: None,
        world_id: None,
        kinds: vec![Kind::Work, Kind::Text],
    };
    let search = project_search::capture(&db, query, &AtomicBool::new(false)).unwrap();
    let page = search.page(0).unwrap();
    assert_eq!(page.skipped, 1);
    assert_eq!(page.hits.len(), 1);
    assert_eq!(page.hits[0].target.kind, Kind::Work);
    assert_eq!(page.hits[0].target.id, work.id);
    assert_eq!(db.total_changes(), 0);
}
