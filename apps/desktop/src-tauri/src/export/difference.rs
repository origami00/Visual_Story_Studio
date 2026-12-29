//! Compare the existing file as opaque bytes. A location always describes
//! the saved manuscript; no file contents or decoded external text leave here.
use super::{Work, disk, review::Pagination};
use serde::Serialize;
use std::io::Read;

pub(super) struct Existing {
    pub(super) sha256: String,
    pub(super) difference: Option<Difference>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    Changed,
    ExistingShorter,
    ExistingLonger,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Difference {
    kind: Kind,
    byte_offset: usize,
    chapter_id: String,
    page: usize,
    page_start_byte: usize,
    line: usize,
    column: usize,
}

pub(super) fn read(reader: impl Read, selected: Option<&Work>) -> Result<Existing, String> {
    let Some(work) = selected else {
        return Ok(Existing {
            sha256: disk::stream_digest(reader, |_| {})?,
            difference: None,
        });
    };
    // Walk the saved bytes without joining chapters. Compare equal slices in
    // bulk and scan individual bytes only inside the first differing slice.
    let mut chapters = work
        .chapters
        .iter()
        .map(|chapter| chapter.text.as_bytes())
        .filter(|body| !body.is_empty());
    let mut body = chapters.next().unwrap_or_default();
    let mut matched = 0;
    let mut first = None;
    let sha256 = disk::stream_digest(reader, |mut chunk| {
        while first.is_none() && !chunk.is_empty() {
            if body.is_empty() {
                first = Some(Kind::ExistingLonger);
                break;
            }
            let n = chunk.len().min(body.len());
            if chunk[..n] != body[..n] {
                matched += chunk[..n]
                    .iter()
                    .zip(body)
                    .take_while(|(a, b)| a == b)
                    .count();
                first = Some(Kind::Changed);
                break;
            }
            matched += n;
            chunk = &chunk[n..];
            body = &body[n..];
            if body.is_empty() {
                body = chapters.next().unwrap_or_default();
            }
        }
    })?;
    if first.is_none() && !body.is_empty() {
        first = Some(Kind::ExistingShorter);
    }
    Ok(Existing {
        sha256,
        difference: first.map(|kind| locate(work, kind, matched)).transpose()?,
    })
}

fn locate(work: &Work, kind: Kind, byte_offset: usize) -> Result<Difference, String> {
    let mut start = 0;
    for (index, chapter) in work.chapters.iter().enumerate() {
        let end = start + chapter.text.len();
        // At EOF point after the final scalar of the last selected chapter,
        // even if that chapter has no text. At other boundaries skip empties.
        let at_eof = kind == Kind::ExistingLonger && index + 1 == work.chapters.len();
        if byte_offset < end || at_eof {
            let mut location = Difference {
                kind,
                byte_offset,
                chapter_id: chapter.id.clone(),
                page: 1,
                page_start_byte: start,
                line: 1,
                column: 1,
            };
            let mut pagination = Pagination::default();
            let mut chars = chapter.text.char_indices().peekable();
            while let Some((i, c)) = chars.next() {
                if pagination.starts_new_page(c) {
                    location.page += 1;
                    location.page_start_byte = start + i;
                }
                // The first unequal byte may be inside a UTF-8 scalar.
                if byte_offset < start + i + c.len_utf8() {
                    break;
                }
                match c {
                    '\r' if chars.peek().is_some_and(|(_, next)| *next == '\n') => {}
                    '\r' | '\n' => {
                        location.line += 1;
                        location.column = 1;
                    }
                    _ => location.column += 1,
                }
            }
            return Ok(location);
        }
        start = end;
    }
    Err("无法在所选正文中定位差异，请重新预览。".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        export::{fixture_verbatim_compare, preview, review, tests::verbatim_options},
        manuscripts::Chapter,
    };
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

    fn book(parts: &[&str]) -> Work {
        Work {
            id: "work".into(),
            document_id: "doc".into(),
            title: "原稿".into(),
            revision: 1,
            updated_at: 0,
            sectioned: true,
            chapters: parts
                .iter()
                .enumerate()
                .map(|(i, text)| Chapter {
                    id: format!("c{i}"),
                    title: "同名".into(),
                    text: (*text).into(),
                    archived: false,
                    section_id: None,
                    updated_at: 0,
                    block_id: format!("b{i}"),
                    block_revision: 1,
                })
                .collect(),
        }
    }

    fn location(work: &Work, existing: &[u8]) -> Value {
        let result = read(existing, Some(work)).unwrap();
        assert_eq!(result.sha256, format!("{:x}", Sha256::digest(existing)));
        json!(result.difference)
    }

    fn expected(
        kind: &str,
        offset: usize,
        id: &str,
        page: (usize, usize),
        position: (usize, usize),
    ) -> Value {
        json!({
            "kind":kind, "byteOffset":offset, "chapterId":id,
            "page":page.0, "pageStartByte":page.1, "line":position.0, "column":position.1
        })
    }

    #[test]
    fn every_changed_or_missing_utf8_byte_maps_to_its_saved_scalar_even_for_invalid_files() {
        let body = "𠮷e\u{301}\r\n甲\r乙\n尾";
        let work = book(&["前", "", body]);
        let source = format!("前{body}").into_bytes();
        let mut at = "前".len();
        for (piece, line, column) in [
            ("𠮷", 1, 1),
            ("e", 1, 2),
            ("\u{301}", 1, 3),
            ("\r\n", 1, 4),
            ("甲", 2, 1),
            ("\r", 2, 2),
            ("乙", 3, 1),
            ("\n", 3, 2),
            ("尾", 4, 1),
        ] {
            for _ in piece.bytes() {
                let mut changed = source.clone();
                changed[at] = 0xff;
                assert_eq!(
                    location(&work, &changed),
                    expected("changed", at, "c2", (1, 3), (line, column))
                );
                assert_eq!(
                    location(&work, &source[..at]),
                    expected("existingShorter", at, "c2", (1, 3), (line, column))
                );
                at += 1;
            }
        }
        assert_eq!(at, source.len());
        assert!(location(&work, &source).is_null());
    }

    #[test]
    fn prefix_kinds_require_an_exact_prefix_and_end_at_the_last_selected_chapter() {
        let work = book(&["", "abc", "", ""]);
        for changed in [b"ax".as_slice(), b"axcd"] {
            assert_eq!(
                location(&work, changed),
                expected("changed", 1, "c1", (1, 0), (1, 2))
            );
        }
        assert_eq!(
            location(&work, b""),
            expected("existingShorter", 0, "c1", (1, 0), (1, 1))
        );
        assert_eq!(
            location(&work, b"abcd"),
            expected("existingLonger", 3, "c3", (1, 3), (1, 1))
        );
        let empty = book(&["", ""]);
        assert!(location(&empty, b"").is_null());
        assert_eq!(
            location(&empty, b"\xff"),
            expected("existingLonger", 0, "c1", (1, 0), (1, 1))
        );
        let split = book(&["a\r", "", "\nb"]);
        assert_eq!(
            location(&split, b"a\rxb"),
            expected("changed", 2, "c2", (1, 2), (1, 1))
        );
    }

    #[test]
    fn page_starts_match_review_at_crlf_and_exact_page_ends() {
        let first = "𠮷".repeat(2047) + "\r\n";
        let second = "舟".repeat(2048);
        let body = format!("{first}{second}尾");
        let work = book(&["前", &body]);
        let source = format!("前{body}").into_bytes();
        let options = verbatim_options();
        let plan = preview(&work, &options, None).unwrap();
        let mut start = "前".len();
        for (i, part) in [first.as_str(), second.as_str(), "尾"]
            .into_iter()
            .enumerate()
        {
            let page = i + 1;
            let cursor = serde_json::from_value(json!({
                "sourceHash":plan.source_hash, "chapterId":"c1", "page":page
            }))
            .unwrap();
            let window = json!(review::read(&work, &options, cursor).unwrap());
            assert!(window["text"] == part);
            let position = [(1, 1), (2, 1), (2, 2049)][i];
            assert_eq!(
                location(&work, &source[..start]),
                expected("existingShorter", start, "c1", (page, start), position)
            );
            start += part.len();
        }
        let boundary = "前".len() + first.len();
        for offset in [boundary - 2, boundary - 1] {
            assert_eq!(
                location(&work, &source[..offset]),
                expected("existingShorter", offset, "c1", (1, 3), (1, 2048))
            );
        }
        for (part, position) in [(first, (2, 1)), (second, (1, 2049))] {
            let work = book(&[&part]);
            assert_eq!(
                location(&work, format!("{part}x").as_bytes()),
                expected("existingLonger", part.len(), "c0", (1, 0), position)
            );
        }
    }

    #[test]
    fn single_pass_digest_includes_all_bytes_after_a_mismatch_at_the_buffer_boundary() {
        let prefix = "a".repeat(65534);
        let work = book(&[&prefix, "", "𠮷"]);
        let mut input = format!("{prefix}𠮷").into_bytes();
        input[65536] = 0xff;
        input.extend_from_slice(&[0x82; 65536]);
        assert_eq!(
            location(&work, &input),
            expected("changed", 65536, "c2", (1, 65534), (1, 1))
        );
    }

    #[test]
    fn short_reads_and_interruptions_are_not_eof_and_late_failures_discard_the_result() {
        struct Fragmented<'a>(&'a [u8], bool, bool);
        impl Read for Fragmented<'_> {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if !self.1 {
                    self.1 = true;
                    return Err(std::io::ErrorKind::Interrupted.into());
                }
                if self.0.is_empty() && self.2 {
                    return Err(std::io::Error::other("private reader details"));
                }
                self.0.read(&mut buf[..1])
            }
        }
        let work = book(&["𠮷", "舟"]);
        let input = "𠮷灯及余文".as_bytes();
        let mut reader = Fragmented(input, false, false);
        let result = read(&mut reader, Some(&work)).unwrap();
        assert!(reader.0.is_empty());
        assert_eq!(result.sha256, format!("{:x}", Sha256::digest(input)));
        assert_eq!(json!(result.difference), location(&work, input));
        for selected in [Some(&work), None] {
            let error = read(Fragmented(input, false, true), selected)
                .err()
                .unwrap();
            assert!(!error.contains("private reader details"));
        }
    }

    #[test]
    fn only_a_successful_different_verbatim_comparison_sends_a_location() {
        let work = book(&["甲", "乙"]);
        let mut options = verbatim_options();
        let mut plan = preview(&work, &options, None).unwrap();
        assert!(json!(plan).get("difference").is_none());
        let same = json!(fixture_verbatim_compare(&work, &options, "甲乙").unwrap());
        assert_eq!(same["conflict"], true);
        assert_eq!(same["existingDigest"], same["verbatim"]["sha256"]);
        assert!(same.get("difference").is_none());
        let foreign = "private contents";
        let changed = json!(fixture_verbatim_compare(&work, &options, foreign).unwrap());
        assert!(!changed.to_string().contains(foreign));
        assert_eq!(
            changed["difference"],
            expected("changed", 0, "c0", (1, 0), (1, 1))
        );
        // Inconsistent comparison evidence cannot grant a replacement plan.
        assert!(
            plan.attach_existing(read(foreign.as_bytes(), None).unwrap())
                .is_err()
        );
        options.separation = crate::export::Separation::None;
        assert!(fixture_verbatim_compare(&work, &options, foreign).is_err());
        let mut regular = preview(&work, &options, None).unwrap();
        regular
            .attach_existing(read(foreign.as_bytes(), None).unwrap())
            .unwrap();
        assert!(regular.conflict && regular.existing_digest.is_some());
        assert!(json!(regular).get("difference").is_none());
    }
}
