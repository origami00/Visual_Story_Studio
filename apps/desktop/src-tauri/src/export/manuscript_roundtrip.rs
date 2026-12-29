//! Imported bodies are limited in UTF-8 bytes. A legal body at the limit
//! exceeds the project search record budget once SQLite's JSON wraps it.
use super::{
    Format, LineEnding, Options, Request, Separation, manuscript, tests::verbatim_options, text,
};
use crate::{
    bootstrap, ids, manuscripts,
    project::Project,
    project_search::{self, Kind, Mode, Query},
    save::{self, Edit, ImportChapter, ImportManuscript},
    studio_tests,
};
use std::sync::atomic::AtomicBool;

#[test]
fn verbatim_joins_only_saved_chapters_in_requested_order() {
    let id = || ids::new_id().unwrap();
    let (mut db, project) = studio_tests::migrated_memory();
    let actor = id();
    let input = ImportManuscript {
        name: "晚潮".into(),
        command_id: id(),
        chapters: ["尾  \r", "", "不导出", "\t　 ", "  舟𠮷\r\ne\u{301}\n"]
            .map(|text| ImportChapter {
                title: "同名".into(),
                text: text.into(),
            })
            .into(),
    };
    let work = save::import_manuscript(&mut db, &project, &actor, &input).unwrap();
    let before = db.total_changes();
    let request = Request {
        project_id: project.clone(),
        work_id: work.id,
        document_id: work.document_id,
        revision: work.revision,
        chapter_ids: [4, 1, 3, 0].map(|i| work.chapters[i].id.clone()).into(),
        assembly_source_hash: None,
        options: verbatim_options(),
    };
    let selected = Project::fixture_export_work(&db, &project, &actor, &request).unwrap();
    let preview = super::preview(&selected, &request.options, None).unwrap();
    assert_eq!(preview.chapters, 4);
    assert_eq!(preview.files, ["合成稿.txt"]);
    assert!(!preview.truncated);
    let expected = "  舟𠮷\r\ne\u{301}\n\t　 尾  \r";
    assert_eq!(preview.sample, expected);
    assert_eq!(
        text::render(&manuscript(&selected), &request.options).unwrap(),
        expected.as_bytes()
    );
    let (bytes, hash) = super::fixture_verbatim_digest(&selected, &request.options).unwrap();
    assert_eq!(bytes, expected.len());
    assert_eq!(
        hash,
        "726bd320a77966bbb4fcf97d23ab51a67c93a0b1fec80cd1d4ac467106c2241d"
    );
    assert_eq!(
        serde_json::json!(preview)["verbatim"],
        serde_json::json!({"bytes":bytes,"sha256":hash})
    );
    assert_eq!(db.total_changes(), before);
}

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

// Imported standalone text at revision 1. The provider's first column has
// five UUID strings, the two null variant keys, a null screenplay paragraph,
// revision fields, empty fields and the format. Its fixed part is 417 bytes
// EXCLUDING the quoted title. Recheck this against capture on either side of
// the limit: the provider SQL, not the estimate here, decides what is skipped.
const SEARCH_LIMIT: usize = 8 * 1024 * 1024;
const LAST_SENTENCE: &str = "𠮷船回港了。";

fn source_with_payload_bytes(bytes: usize) -> String {
    let lead = "入夜，船上写着 \"𠮷\\灯\"。\n\te\u{301}\r";
    let tail = "\r\n　旧岸。\r停船。\n\t";
    let template = format!("{lead}。\r\n{tail}{LAST_SENTENCE}");
    let room = bytes - serde_json::json!({"text": template}).to_string().len();
    let count = room / "舟".len();
    format!(
        "{lead}{}。\r\n{}{}{tail}{LAST_SENTENCE}",
        "舟".repeat(count / 2),
        "帆".repeat(count - count / 2),
        " ".repeat(room % "舟".len())
    )
}

fn check_imported_search(title: &str, source: &str, single_record_bytes: Option<usize>) {
    use rusqlite::{Connection, OpenFlags};

    let id = || ids::new_id().unwrap();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("budget.sqlite");
    let project = id();
    bootstrap::initialize(root.path(), &path, &project, "合成项目").unwrap();
    let mut db = studio_tests::migrate_and_connect(root.path(), &path, &project);
    let parts = if single_record_bytes.is_some() {
        vec![source]
    } else {
        let cut = source.find("。\r\n").unwrap() + "。\r\n".len();
        vec![&source[..cut], &source[cut..]]
    };
    let input = ImportManuscript {
        name: "晚潮".into(),
        command_id: id(),
        chapters: parts
            .iter()
            .map(|part| ImportChapter {
                title: title.into(),
                text: (*part).into(),
            })
            .collect(),
    };
    let imported = save::import_manuscript(&mut db, &project, &id(), &input).unwrap();
    drop(db);
    let db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let work = manuscripts::get(&db, &project, &imported.document_id).unwrap();
    assert_eq!(work.revision, 1);
    assert_eq!(work.chapters.len(), parts.len());
    // Both the original chapter and the split copy must reproduce the exact
    // source bytes, including the CRLF at the split. Never print this body.
    assert!(text::render(&manuscript(&work), &verbatim_options()).unwrap() == source.as_bytes());
    for (chapter, part) in work.chapters.iter().zip(&parts) {
        assert!(chapter.text == *part && chapter.title == title);
        let (name_bytes, body_bytes): (i64, i64) = db
            .query_row(
                "SELECT octet_length(json_quote(s.title)),octet_length(b.content_json)
                   FROM document_items i JOIN document_sections s ON s.id=i.section_id
                   JOIN content_blocks b ON b.id=i.standalone_content_block_id
                  WHERE i.id=?1",
                [&chapter.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            name_bytes as usize,
            serde_json::to_string(title).unwrap().len()
        );
        // Both the former UTF-16 fast path and a full content-only check
        // would allow all these inputs, including the over-budget records.
        assert!(part.encode_utf16().count() * 3 + 11 <= SEARCH_LIMIT);
        assert!(body_bytes as usize <= SEARCH_LIMIT);
        let size = 417 + name_bytes as usize + body_bytes as usize;
        if let Some(expected) = single_record_bytes {
            assert_eq!(size, expected);
        } else {
            assert!(size < SEARCH_LIMIT / 2 + 1024);
        }
    }

    let query = Query {
        mode: Mode::Literal,
        project_id: project,
        work_id: work.id.clone(),
        document_id: work.document_id.clone(),
        request_id: id(),
        text: LAST_SENTENCE.into(),
        filter_work_id: None,
        world_id: None,
        kinds: vec![Kind::Text],
    };
    let snapshot = project_search::capture(&db, query, &AtomicBool::new(false)).unwrap();
    let page = snapshot.page(0).unwrap();
    assert!(!page.limited);
    if single_record_bytes.is_some_and(|size| size > SEARCH_LIMIT) {
        assert_eq!(page.skipped, 1);
        assert!(page.hits.is_empty());
    } else {
        assert_eq!(page.skipped, 0);
        assert_eq!(page.hits.len(), 1);
        let hit = project_search::resolve(&db, &snapshot, &page.hits[0].id)
            .unwrap()
            .hit;
        let last = work.chapters.last().unwrap();
        assert_eq!(hit.target.kind, Kind::Text);
        assert_eq!(hit.target.id, last.id);
        assert_eq!(hit.target.context.work_id.as_ref(), Some(&work.id));
        assert_eq!(
            hit.target.context.document_id.as_ref(),
            Some(&work.document_id)
        );
        assert_eq!(hit.target.context.chapter_id.as_ref(), Some(&last.id));
        assert_eq!(hit.target.context.block_id.as_ref(), Some(&last.block_id));
        let selection = hit.target.selection.unwrap();
        let visible = last.text.replace("\r\n", "\n").replace('\r', "\n");
        let prefix = visible.strip_suffix(LAST_SENTENCE).unwrap();
        assert_eq!(selection.field, "text");
        assert_eq!(selection.text, LAST_SENTENCE);
        assert_eq!(selection.start, prefix.encode_utf16().count());
        assert_eq!(selection.end, visible.encode_utf16().count());
    }
    assert_eq!(db.total_changes(), 0);
}

#[test]
#[ignore = "8 MiB search record boundary, read-only SQLite reopens and exact navigation"]
fn imported_chapter_search_budget_includes_metadata_and_preserves_split_text() {
    // Only the last scalar of these 100-scalar titles changes. In JSON it
    // occupies 2, 3, then 4 bytes, so the last title alone tips the balance.
    let prefix = "𠮷".repeat(99);
    let widest = format!("{prefix}𠮷");
    let source = source_with_payload_bytes(SEARCH_LIMIT - 819 + 1);
    check_imported_search(&format!("{prefix}\""), &source, Some(SEARCH_LIMIT - 1));
    check_imported_search(&format!("{prefix}岸"), &source, Some(SEARCH_LIMIT));
    check_imported_search(&widest, &source, Some(SEARCH_LIMIT + 1));
    check_imported_search(&widest, &source, None);

    // The two extra escapes in the title move a seemingly safe record
    // from one byte under to one byte over the budget.
    let title = format!("{}\"\\", "𠮷".repeat(98));
    let escaped = source_with_payload_bytes(SEARCH_LIMIT - 815 + 1);
    check_imported_search(&title, &escaped, Some(SEARCH_LIMIT + 1));
}
