//! Search the same LF view as the editor, but splice the original UTF-8 bytes.
use super::{CONFLICT, ReplaceRequest, ReplaceTarget};
use std::borrow::Cow;

pub(super) const MAX_GROWTH: usize = 64 * 1024 * 1024;
const TOO_LARGE: &str = "本次替换新增正文超过 64 MiB，请减少所选章节或缩短替换内容，分批处理。";

pub(super) struct Literal<'a> {
    query: Cow<'a, str>,
    replacement: Cow<'a, str>,
}

fn editor_text(s: &str) -> Cow<'_, str> {
    if s.contains('\r') {
        Cow::Owned(s.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(s)
    }
}

fn first_ending(raw: &str) -> &'static str {
    match raw.find(['\r', '\n']).map(|index| &raw[index..]) {
        Some(tail) if tail.starts_with("\r\n") => "\r\n",
        Some(tail) if tail.starts_with('\r') => "\r",
        _ => "\n",
    }
}

// Only CRLF changes the number of bytes. Match endpoints are UTF-8 boundaries,
// so advancing over each span once needs no per-character offset table.
fn advance(raw: &[u8], mut pos: usize, bytes: usize) -> usize {
    for _ in 0..bytes {
        if raw[pos] == b'\r' && raw.get(pos + 1) == Some(&b'\n') {
            pos += 1;
        }
        pos += 1;
    }
    pos
}

impl<'a> Literal<'a> {
    pub(super) fn new(request: &'a ReplaceRequest) -> Result<Self, String> {
        if request.query.is_empty() || request.query.encode_utf16().count() > 4096 {
            return Err("查找内容须为 1 至 4096 个字符。".into());
        }
        if request.replacement.encode_utf16().count() > 100_000 {
            return Err("替换内容过长。".into());
        }
        let query = editor_text(&request.query);
        let replacement = editor_text(&request.replacement);
        if query == replacement {
            return Err("替换前后的内容相同，请修改替换内容。".into());
        }
        Ok(Self { query, replacement })
    }

    pub(super) fn apply(
        &self,
        raw: &str,
        target: &ReplaceTarget,
        remaining: &mut usize,
    ) -> Result<String, String> {
        let expected_total = target.selection.total(target.count).ok_or(CONFLICT)?;
        let normalized = editor_text(raw);
        let mut pos = 0;
        let mut end = 0;
        let spans = normalized
            .match_indices(self.query.as_ref())
            .map(move |(at, needle)| {
                let start = advance(raw.as_bytes(), pos, at - end);
                pos = advance(raw.as_bytes(), start, needle.len());
                end = at + needle.len();
                start..pos
            })
            .enumerate()
            .map(|(index, span)| (target.selection.includes(index + 1), span));
        // Calculate exact growth before allocating a result, including when a
        // short query occurs millions of times. Never allocate one item per hit.
        let (mut total, mut count, mut removed) = (0, 0, 0);
        for (selected, span) in spans.clone() {
            total += 1;
            if selected {
                count += 1;
                removed += span.len();
            }
        }
        if count != target.count || total != expected_total {
            return Err(CONFLICT.into());
        }
        let spans = spans.filter_map(|(selected, span)| selected.then_some(span));
        let ending = first_ending(raw);
        let insert: Cow<'_, str> = if ending != "\n" && self.replacement.contains('\n') {
            Cow::Owned(self.replacement.replace('\n', ending))
        } else {
            Cow::Borrowed(self.replacement.as_ref())
        };
        // Keep independent CR/LF line breaks visible across splice boundaries,
        // including empty replacements and adjacent deleted matches.
        let mut last = None;
        let mut from = 0;
        let mut boundaries = 0usize;
        let mut measure = |part: &str| {
            if let Some(first) = part.as_bytes().first() {
                if last == Some(b'\r') && *first == b'\n' {
                    boundaries += 1;
                }
                last = part.as_bytes().last().copied();
            }
        };
        for span in spans.clone() {
            measure(&raw[from..span.start]);
            measure(&insert);
            from = span.end;
        }
        measure(&raw[from..]);
        let added = insert
            .len()
            .checked_mul(count)
            .and_then(|n| n.checked_add(boundaries))
            .ok_or(TOO_LARGE)?;
        *remaining = remaining
            .checked_sub(added.saturating_sub(removed))
            .ok_or(TOO_LARGE)?;
        let mut result = String::new();
        result
            .try_reserve_exact(raw.len() - removed + added)
            .map_err(|_| "没有足够的内存完成替换，请减少所选章节。")?;
        let mut from = 0;
        for span in spans {
            append(&mut result, &raw[from..span.start]);
            append(&mut result, &insert);
            from = span.end;
        }
        append(&mut result, &raw[from..]);
        Ok(result)
    }
}

fn append(result: &mut String, part: &str) {
    if result.ends_with('\r') && part.starts_with('\n') {
        result.push('\n');
    }
    result.push_str(part);
}
