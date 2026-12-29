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
