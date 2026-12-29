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
    use crate::export::{
        Format, LineEnding, Separation, fixture_verbatim_digest, manuscript, preview,
        tests::verbatim_options,
    };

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
    fn verbatim_preview_and_review_preserve_literal_page_breaks_and_body_bytes() {
        let mut work = work();
        let options = verbatim_options();
        work.chapters[0].text = "\u{feff}  甲\u{c}\r".into();
        work.chapters[1].text.clear();
        work.chapters[2].text = "\n".to_owned() + &"𠮷".repeat(PAGE_SIZE - 2) + "\r\n尾  ";
        let preview = preview(&work, &options, None).unwrap();
        assert!(!preview.truncated);
        let mut joined = String::new();
        for (i, chapter) in work.chapters.iter().enumerate() {
            let last = read(&work, &options, cursor(&work, &chapter.id, None)).unwrap();
            assert_eq!(last.order, i + 1);
            let mut body = String::new();
            for number in 1..=last.pages {
                let page = read(&work, &options, cursor(&work, &chapter.id, Some(number))).unwrap();
                body.push_str(&page.text);
            }
            assert_eq!(body, chapter.text);
            joined.push_str(&body);
        }
        assert_eq!(preview.sample, joined);
        assert_eq!(
            text::render(&manuscript(&work), &options).unwrap(),
            joined.as_bytes()
        );
    }

    #[test]
    fn verbatim_truncation_counts_only_emitted_body_scalars() {
        let mut work = work();
        let options = verbatim_options();
        let mut empty = work.chapters.remove(0);
        empty.title = "𠮷".repeat(100);
        empty.text.clear();
        work.chapters = (0..2000)
            .map(|i| Chapter {
                id: i.to_string(),
                ..empty.clone()
            })
            .collect();
        let summary = preview(&work, &options, None).unwrap();
        assert_eq!(summary.items.len(), 2000);
        assert!(summary.sample.is_empty() && !summary.truncated);
        assert_eq!(fixture_verbatim_digest(&work, &options).unwrap().0, 0);

        work.chapters[800].text = "𠮷".repeat(4095);
        work.chapters[1800].text = "\t".into();
        let exact = preview(&work, &options, None).unwrap();
        assert!(!exact.truncated);
        assert_eq!(exact.sample, "𠮷".repeat(4095) + "\t");
        work.chapters[1999].text = " ".into();
        let over = preview(&work, &options, None).unwrap();
        assert!(over.truncated);
        assert_eq!(over.sample, exact.sample);
    }

    #[test]
    fn verbatim_rejects_each_conflicting_option_before_preview_review_or_render() {
        let work = work();
        let good = verbatim_options();
        let check = |bad: Options| {
            assert!(preview(&work, &bad, None).is_err());
            assert!(read(&work, &bad, cursor(&work, "a", None)).is_err());
            assert!(text::render(&manuscript(&work), &bad).is_err());
            assert!(fixture_verbatim_digest(&work, &bad).is_err());
        };
        for format in [
            Format::Markdown,
            Format::Docx,
            Format::Html,
            Format::Epub,
            Format::Pdf,
        ] {
            check(Options {
                format,
                ..good.clone()
            });
        }
        for line_ending in [LineEnding::Lf, LineEnding::Crlf] {
            check(Options {
                line_ending,
                ..good.clone()
            });
        }
        let enable: [fn(&mut Options); 5] = [
            |o| o.split = true,
            |o| o.include_work = true,
            |o| o.include_chapter = true,
            |o| o.indent = true,
            |o| o.bom = true,
        ];
        for toggle in enable {
            let mut bad = good.clone();
            toggle(&mut bad);
            check(bad);
        }
        assert!(
            fixture_verbatim_digest(
                &work,
                &Options {
                    separation: Separation::None,
                    ..good
                }
            )
            .is_err()
        );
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
