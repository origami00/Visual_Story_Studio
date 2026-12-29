//! Read-only, version-bound chapter checks. Never acquire or replace a write plan.
use super::{Options, Section, source_hash, text};
use crate::manuscripts::{Chapter, Work};
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Item {
    chapter_id: String,
    title: String,
    pub(super) characters: usize,
}

impl From<&Chapter> for Item {
    fn from(chapter: &Chapter) -> Self {
        Self {
            chapter_id: chapter.id.clone(),
            title: chapter.title.clone(),
            characters: chapter.text.chars().filter(|c| !c.is_whitespace()).count(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Cursor {
    source_hash: String,
    chapter_id: String,
    /// One-based. Null requests the end without first fetching earlier pages.
    page: Option<usize>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Page {
    source_hash: String,
    chapter_id: String,
    order: usize,
    page: usize,
    pages: usize,
    text: String,
}

const PAGE_SIZE: usize = 2048;

pub(crate) fn read(work: &Work, options: &Options, cursor: Cursor) -> Result<Page, String> {
    options.validate()?;
    let (index, chapter) = work
        .chapters
        .iter()
        .enumerate()
        .find(|(_, chapter)| chapter.id == cursor.chapter_id)
        .ok_or("核对章节不在本次导出范围中。")?;
    if source_hash(work) != cursor.source_hash {
        return Err("预览后正文发生了变化，请重新核对。".into());
    }
    let mut pages = 1;
    let mut size = 0;
    let mut text = String::new();
    let mut after_cr = false;
    // Format only the chosen chapter. Count all its pages, retaining one
    // bounded viewport. Keep CRLF together, including across emitted pieces.
    text::write_section(
        &work.title,
        Section {
            title: &chapter.title,
            text: &chapter.text,
        },
        options.split || index == 0,
        options,
        &mut |piece| {
            for c in piece.chars() {
                if size >= PAGE_SIZE && !(after_cr && c == '\n') {
                    pages += 1;
                    size = 0;
                    if cursor.page.is_none() {
                        text.clear();
                    }
                }
                if cursor.page.is_none_or(|n| n == pages) {
                    text.push(c);
                }
                size += 1;
                after_cr = c == '\r';
            }
        },
    );
    let page = cursor.page.unwrap_or(pages);
    if !(1..=pages).contains(&page) {
        return Err("核对片段超出本章范围，请重新选择。".into());
    }
    Ok(Page {
        source_hash: cursor.source_hash,
        chapter_id: cursor.chapter_id,
        order: index + 1,
        page,
        pages,
        text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{Format, LineEnding, Separation, manuscript, preview};

    fn work() -> Work {
        let chapters = [
            ("c", "同名", "河畔\n\n".to_owned()),
            ("a", "同名", "　\t \r\n".to_owned()),
            ("b", "", "🚣\n甲。".repeat(1400) + "`````尾句！"),
        ]
        .into_iter()
        .map(|(id, title, text)| Chapter {
            id: id.into(),
            title: title.into(),
            text,
            archived: false,
            updated_at: 1,
            section_id: None,
            block_id: String::new(),
            block_revision: 1,
        })
        .collect();
        Work {
            id: "work".into(),
            document_id: "doc".into(),
            title: "长河".into(),
            chapters,
            sectioned: true,
            revision: 4,
            updated_at: 2,
        }
    }

    fn options() -> Options {
        Options {
            format: Format::Txt,
            split: false,
            include_work: true,
            include_chapter: true,
            separation: Separation::Rule,
            indent: true,
            line_ending: LineEnding::Crlf,
            bom: false,
            file_stem: String::new(),
        }
    }

    fn cursor(work: &Work, id: &str, page: Option<usize>) -> Cursor {
        Cursor {
            source_hash: source_hash(work),
            chapter_id: id.into(),
            page,
        }
    }

    #[test]
    fn manifest_follows_selection_including_empty_chapters_and_namesakes() {
        let book = work();
        let mut options = options();
        options.split = true;
        let summary = preview(&book, &options, None).unwrap();
        let items = &summary.items;
        assert_eq!(
            items
                .iter()
                .map(|i| i.chapter_id.as_str())
                .collect::<Vec<_>>(),
            ["c", "a", "b"]
        );
        assert_eq!(items[0].title, items[1].title);
        assert_eq!(items[0].characters, 2);
        assert_eq!(items[1].characters, 0);
        assert_eq!(items[2].characters, 4208);
        assert_eq!(summary.characters, 4210);
        assert_eq!(summary.files[0], "001-同名.txt");
        assert_eq!(summary.files[1], "002-同名.txt");
        assert_eq!(summary.chapters, 3);
        assert!(!summary.sample.contains("尾句"));
        let mut wrong = cursor(&book, "b", None);
        wrong.source_hash = "0".repeat(64);
        assert!(read(&book, &options, wrong).is_err());
        for (id, page) in [("not-selected", None), ("b", Some(0)), ("a", Some(2))] {
            assert!(read(&book, &options, cursor(&book, id, page)).is_err());
        }
    }

    #[test]
    fn chapter_windows_reconstruct_text_outputs_including_fences_separators_and_endings() {
        let work = work();
        let mut options = options();
        for fmt in [Format::Txt, Format::Markdown] {
            options.format = fmt;
            for split in [false, true] {
                options.split = split;
                for sep in [
                    Separation::None,
                    Separation::Blank,
                    Separation::Page,
                    Separation::Rule,
                ] {
                    options.separation = sep;
                    let mut all = String::new();
                    for (index, ch) in work.chapters.iter().enumerate() {
                        let end = read(&work, &options, cursor(&work, &ch.id, None)).unwrap();
                        assert_eq!(end.order, index + 1);
                        assert_eq!(end.page, end.pages);
                        let mut whole = String::new();
                        for page in 1..=end.pages {
                            let part =
                                read(&work, &options, cursor(&work, &ch.id, Some(page))).unwrap();
                            assert!(part.text.chars().count() <= PAGE_SIZE + 1);
                            assert_eq!(part.page, page);
                            if page == end.pages {
                                assert_eq!(end.text, part.text);
                            }
                            whole.push_str(&part.text);
                        }
                        if split {
                            let mut book = manuscript(&work);
                            book.chapters = vec![book.chapters[index]];
                            assert_eq!(whole.as_bytes(), text::render(&book, &options).unwrap());
                        }
                        all.push_str(&whole);
                    }
                    if !split {
                        assert_eq!(
                            all.as_bytes(),
                            text::render(&manuscript(&work), &options).unwrap()
                        );
                    }
                    assert!(all.contains("尾句！"));
                    if fmt == Format::Markdown {
                        assert!(all.ends_with("\r\n``````"));
                    }
                }
            }
        }
    }

    #[test]
    fn windows_keep_crlf_and_scalar_values_whole_and_allow_zero_byte_text() {
        let mut work = work();
        let mut options = options();
        options.include_work = false;
        options.include_chapter = false;
        options.indent = false;
        options.split = true;
        work.chapters[0].text = "𠮷".repeat(PAGE_SIZE - 1) + "\n尾";
        let first = read(&work, &options, cursor(&work, "c", Some(1))).unwrap();
        assert!(first.text.ends_with("\r\n"));
        assert_eq!(first.text.chars().count(), PAGE_SIZE + 1);
        assert_eq!(
            read(&work, &options, cursor(&work, "c", None))
                .unwrap()
                .text,
            "尾"
        );
        work.chapters[0].text.clear();
        let empty = read(&work, &options, cursor(&work, "c", None)).unwrap();
        assert_eq!((empty.pages, empty.text.as_str()), (1, ""));
        for format in [Format::Html, Format::Docx, Format::Pdf, Format::Epub] {
            options.format = format;
            let tail = read(&work, &options, cursor(&work, "b", None)).unwrap();
            assert!(tail.text.ends_with("尾句！"));
        }
    }
}
