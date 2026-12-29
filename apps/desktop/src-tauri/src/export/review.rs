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

// Both the viewport and a located difference start a new page only when
// there is another scalar to display. Never split a CRLF across pages.
#[derive(Default)]
pub(super) struct Pagination {
    size: usize,
    after_cr: bool,
}

impl Pagination {
    pub(super) fn starts_new_page(&mut self, c: char) -> bool {
        let start = self.size >= PAGE_SIZE && !(self.after_cr && c == '\n');
        if start {
            self.size = 0;
        }
        self.size += 1;
        self.after_cr = c == '\r';
        start
    }
}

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
    let mut pagination = Pagination::default();
    let mut text = String::new();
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
                if pagination.starts_new_page(c) {
                    pages += 1;
                    if cursor.page.is_none() {
                        text.clear();
                    }
                }
                if cursor.page.is_none_or(|n| n == pages) {
                    text.push(c);
                }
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
        Format, LineEnding, Receipt, Separation, Verbatim, fixture_verbatim_digest, manuscript,
        preview, tests::verbatim_options,
    };
    use serde_json::json;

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

    fn receipt(work: &Work, bytes: usize, verbatim: Option<Verbatim>) -> serde_json::Value {
        json!(Receipt {
            job_id: "job".into(),
            path: "合成稿.txt".into(),
            recovery_path: None,
            count: 1,
            bytes,
            source_hash: source_hash(work),
            verbatim,
        })
    }

    #[test]
    fn verbatim_hash_covers_unseen_tail_and_order_but_excludes_chapter_metadata() {
        let mut work = work();
        let options = verbatim_options();
        let prefix = "𠮷".repeat(4096);
        work.chapters[0].text = prefix.clone();
        work.chapters[1].text.clear();
        work.chapters[2].text = "\r\n甲".into();
        // Independent SHA-256 vectors for the UTF-8 bytes of the literal fixtures.
        let check = |work: &Work, sha256: &str| {
            let summary = preview(work, &options, None).unwrap();
            assert!(summary.truncated);
            let expected = json!({"bytes":16389, "sha256":sha256});
            assert_eq!(json!(summary)["verbatim"], expected);
            let actual = text::render(&manuscript(work), &options).unwrap();
            let verified = Verbatim::verified(work, &actual).unwrap();
            let sent = receipt(work, actual.len(), Some(verified));
            assert_eq!(sent["verbatim"], expected);
            assert_eq!(sent["bytes"], expected["bytes"]);
            summary
        };
        let first = check(
            &work,
            "f62b0e39e69adcc6d6c263bf7dd434a84212f018ffd6b53b2c34687bf7f4b9f0",
        );
        work.chapters[2].text = "\r\n乙".into();
        let second = check(
            &work,
            "4590a1393f094d104811fa87c2246ae157abc26d9955fa8c9f2f8def78221abf",
        );
        assert!(first.sample == prefix && first.sample == second.sample);
        work.chapters.swap(0, 2);
        let reordered = "fc1a1239c17b67c8513f7d5da7004e2fb42cbbef24cef22c9cc14dd93be81703";
        let before = check(&work, reordered);
        work.chapters[0].title = "新章名".into();
        work.chapters[1].text = work.chapters[0].text.split_off(2);
        let after = check(&work, reordered);
        assert_ne!(before.source_hash, after.source_hash);
    }

    #[test]
    fn verbatim_rejects_short_extra_or_different_rendered_bytes() {
        let mut work = work();
        work.chapters[0].text = "甲\r".into();
        work.chapters[1].text.clear();
        work.chapters[2].text = "\n乙".into();
        assert!(Verbatim::verified(&work, "甲\r\n乙".as_bytes()).is_ok());
        for changed in [
            "",
            "甲\r\n",
            "甲\r\n乙 ",
            "甲\r\n丙",
            "甲\n乙",
            "乙\r\n甲",
            "\u{feff}甲\r\n乙",
        ] {
            assert!(Verbatim::verified(&work, changed.as_bytes()).is_err());
        }
    }

    #[test]
    fn ordinary_previews_and_receipts_omit_verbatim_instead_of_sending_null() {
        let work = work();
        let mut options = options();
        options.separation = Separation::None;
        for format in [
            Format::Txt,
            Format::Markdown,
            Format::Html,
            Format::Epub,
            Format::Pdf,
            Format::Docx,
        ] {
            options.format = format;
            let summary = preview(&work, &options, None).unwrap();
            assert!(json!(summary).get("verbatim").is_none());
        }
        assert!(receipt(&work, 123, None).get("verbatim").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn verbatim_conflict_compares_the_whole_file_and_rejects_stale_output_before_staging() {
        use crate::{export::disk, folder::FolderGuard};
        let dir = tempfile::tempdir().unwrap();
        let folder = FolderGuard::open(dir.path()).unwrap();
        let path = dir.path().join("合成稿.txt");
        let mut work = work();
        let options = verbatim_options();
        work.chapters[0].text = "𠮷".repeat(4096);
        work.chapters[1].text.clear();
        work.chapters[2].text = "\r\n甲".into();
        let saved = text::render(&manuscript(&work), &options).unwrap();
        std::fs::write(&path, &saved).unwrap();
        let same = preview(&work, &options, Some(&folder)).unwrap();
        assert!(same.conflict && same.truncated);
        assert!(same.difference.is_none());
        let digest = same.existing_digest.unwrap();
        assert_eq!(same.verbatim.unwrap().sha256, digest);

        work.chapters[2].text = "\r\n乙".into();
        let changed = preview(&work, &options, Some(&folder)).unwrap();
        assert!(changed.conflict && changed.sample == same.sample);
        assert_eq!(changed.existing_digest.as_ref(), Some(&digest));
        assert_ne!(changed.verbatim.unwrap().sha256, digest);
        assert_eq!(
            json!(changed.difference),
            json!({
                "kind":"changed", "chapterId":"b", "byteOffset":16386,
                "page":1, "pageStartByte":16384, "line":2, "column":1
            })
        );
        let mut checked = false;
        let result = disk::publish_rendered(
            &folder,
            &changed.files,
            None,
            Some(&digest),
            &std::sync::atomic::AtomicBool::new(false),
            |_| {
                checked = true;
                Verbatim::verified(&work, &saved)?;
                Ok(saved.clone())
            },
        );
        assert!(checked && result.is_err());
        assert!(std::fs::read(path).unwrap() == saved);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn verbatim_file_comparison_respects_sharing_and_link_checks_for_binary_contents() {
        use crate::folder::FolderGuard;
        use std::{fs, os::windows::fs::OpenOptionsExt};
        let dir = tempfile::tempdir().unwrap();
        let folder = FolderGuard::open(dir.path()).unwrap();
        let path = dir.path().join("合成稿.txt");
        let work = work();
        let options = verbatim_options();
        fs::write(&path, [0xff, 0xfe]).unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        assert!(preview(&work, &options, Some(&folder)).is_err());
        drop(lock);
        let result = preview(&work, &options, Some(&folder)).unwrap();
        assert_eq!(json!(result.difference)["byteOffset"], 0);
        fs::hard_link(&path, dir.path().join("副本.txt")).unwrap();
        assert!(preview(&work, &options, Some(&folder)).is_err());
        assert_eq!(fs::read(path).unwrap(), [0xff, 0xfe]);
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
        assert_eq!(
            json!(summary)["verbatim"],
            json!({
                "bytes":0, "sha256":"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
            })
        );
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
