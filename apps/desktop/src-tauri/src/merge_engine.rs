//! Bounded, lossless three-way text merge. Byte coordinates never leave Rust;
//! UI coordinates count UTF-16 units. CRLF and Unicode scalars are atomic.
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
const MAX_BYTES: usize = 12 * 1024 * 1024;
const MAX_LINES: usize = 12_000;
const MAX_LOCAL_BYTES: usize = 16_384;
const MAX_EDITS: usize = 512;
const CELLS: usize = 300_000;
const INVALID: &str = "MERGE_INVALID";
const TOO_LARGE: &str = "MERGE_BUDGET_EXCEEDED";
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Segment {
    Text {
        text: String,
        source: String,
    },
    Conflict {
        id: String,
        base: String,
        left: String,
        right: String,
        start_utf16: usize,
        end_utf16: usize,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Merge {
    pub segments: Vec<Segment>,
    pub coarse: bool,
    pub conflicts: usize,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Pick {
    Base,
    Left,
    Right,
    Custom,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Choice {
    pub id: String,
    pub pick: Pick,
    pub text: Option<String>,
}
#[derive(Clone, Debug)]
struct Edit {
    start: usize,
    end: usize,
    text: String,
}
struct Budget {
    cells: usize,
    coarse: bool,
}
#[derive(Clone, Copy)]
struct Token<'a> {
    start: usize,
    end: usize,
    text: &'a str,
}
fn lines(text: &str) -> Option<Vec<Token<'_>>> {
    let bytes = text.as_bytes();
    let mut result = vec![];
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' || bytes[i] == b'\n' {
            let end = if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
                i + 2
            } else {
                i + 1
            };
            result.push(Token {
                start,
                end,
                text: &text[start..end],
            });
            start = end;
            i = end;
            if result.len() > MAX_LINES {
                return None;
            }
        } else {
            i += 1
        }
    }
    if start < text.len() {
        result.push(Token {
            start,
            end: text.len(),
            text: &text[start..],
        })
    }
    Some(result)
}
fn scalars(text: &str) -> Vec<Token<'_>> {
    let mut result = vec![];
    let mut iter = text.char_indices().peekable();
    while let Some((start, ch)) = iter.next() {
        let mut end = start + ch.len_utf8();
        if ch == '\r' && iter.peek().is_some_and(|(_, c)| *c == '\n') {
            end = iter.next().unwrap().0 + 1
        }
        result.push(Token {
            start,
            end,
            text: &text[start..end],
        })
    }
    result
}
fn complex(text: &str) -> bool {
    text.chars().any(|c|matches!(c as u32,0x0300..=0x036f|0x1ab0..=0x1aff|0x1dc0..=0x1dff|0x20d0..=0x20ff|0xfe20..=0xfe2f|0xfe00..=0xfe0f|0x200d|0x1f1e6..=0x1f1ff|0x1f3fb..=0x1f3ff|0xe0100..=0xe01ef))
}
fn matches(a: &[Token<'_>], b: &[Token<'_>], budget: &mut Budget) -> Option<Vec<(usize, usize)>> {
    let cells = (a.len() + 1).checked_mul(b.len() + 1)?;
    if cells > budget.cells {
        budget.coarse = true;
        return None;
    }
    budget.cells -= cells;
    let width = b.len() + 1;
    let mut table = vec![0u32; cells];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            table[i * width + j] = if a[i].text == b[j].text {
                table[(i + 1) * width + j + 1] + 1
            } else {
                table[(i + 1) * width + j].max(table[i * width + j + 1])
            }
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut result = vec![];
    while i < a.len() && j < b.len() {
        if a[i].text == b[j].text {
            result.push((i, j));
            i += 1;
            j += 1
        } else {
            let x = table[(i + 1) * width + j];
            let y = table[i * width + j + 1];
            // An arbitrary alignment in repeated paragraphs is not a proven edit map.
            if x == y && x > 0 {
                budget.coarse = true;
                return None;
            }
            if x >= y {
                i += 1
            } else {
                j += 1
            }
        }
    }
    Some(result)
}
fn bounds(text: &str, index: usize) -> bool {
    index > 0
        && index < text.len()
        && text.as_bytes()[index - 1] == b'\r'
        && text.as_bytes()[index] == b'\n'
}
fn local(base: &str, other: &str, offset: usize, budget: &mut Budget, edits: &mut Vec<Edit>) {
    if base == other {
        return;
    }
    if base.is_empty() || other.is_empty() {
        edits.push(Edit {
            start: offset,
            end: offset + base.len(),
            text: other.into(),
        });
        return;
    }
    if complex(base) || complex(other) {
        budget.coarse = true;
        edits.push(Edit {
            start: offset,
            end: offset + base.len(),
            text: other.into(),
        });
        return;
    }
    let mut prefix = base
        .chars()
        .zip(other.chars())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    if bounds(base, prefix) || bounds(other, prefix) {
        prefix -= 1
    }
    let mut suffix = base[prefix..]
        .chars()
        .rev()
        .zip(other[prefix..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum::<usize>();
    if bounds(base, base.len() - suffix) || bounds(other, other.len() - suffix) {
        suffix = suffix.saturating_sub(1)
    }
    let old = &base[prefix..base.len() - suffix];
    let new = &other[prefix..other.len() - suffix];
    let offset = offset + prefix;
    if old.is_empty() || new.is_empty() || old.len() + new.len() > MAX_LOCAL_BYTES {
        if !old.is_empty() && !new.is_empty() {
            budget.coarse = true
        }
        edits.push(Edit {
            start: offset,
            end: offset + old.len(),
            text: new.into(),
        });
        return;
    }
    let a = scalars(old);
    let b = scalars(new);
    let Some(anchors) = matches(&a, &b, budget) else {
        edits.push(Edit {
            start: offset,
            end: offset + old.len(),
            text: new.into(),
        });
        return;
    };
    let (mut at, mut bt) = (0, 0);
    for (i, j) in anchors {
        if at < a[i].start || bt < b[j].start {
            edits.push(Edit {
                start: offset + at,
                end: offset + a[i].start,
                text: new[bt..b[j].start].into(),
            })
        }
        at = a[i].end;
        bt = b[j].end
    }
    if at < old.len() || bt < new.len() {
        edits.push(Edit {
            start: offset + at,
            end: offset + old.len(),
            text: new[bt..].into(),
        })
    }
}
fn diff(base: &str, other: &str, budget: &mut Budget) -> Vec<Edit> {
    if base == other {
        return vec![];
    }
    let (Some(a), Some(b)) = (lines(base), lines(other)) else {
        budget.coarse = true;
        let mut edits = vec![];
        local(base, other, 0, budget, &mut edits);
        return edits;
    };
    // Prefix/suffix trimming cannot identify which occurrence was removed from
    // repeated paragraphs. Preserve the complete side as one coarse edit when
    // a nonblank paragraph's multiplicity changed.
    let counts = |tokens: &[Token<'_>]| {
        let mut counts = HashMap::new();
        for token in tokens {
            if !token.text.trim().is_empty() {
                *counts.entry(token.text.to_owned()).or_insert(0usize) += 1;
            }
        }
        counts
    };
    let ac = counts(&a);
    let bc = counts(&b);
    if ac.iter().chain(bc.iter()).any(|(text, count)| {
        *count > 1 && ac.get(text).copied().unwrap_or(0) != bc.get(text).copied().unwrap_or(0)
    }) {
        budget.coarse = true;
        return vec![Edit {
            start: 0,
            end: base.len(),
            text: other.into(),
        }];
    }
    let mut prefix = 0;
    while prefix < a.len() && prefix < b.len() && a[prefix].text == b[prefix].text {
        prefix += 1
    }
    let (mut end_a, mut end_b) = (a.len(), b.len());
    while end_a > prefix && end_b > prefix && a[end_a - 1].text == b[end_b - 1].text {
        end_a -= 1;
        end_b -= 1
    }
    let start = if prefix < a.len() {
        a[prefix].start
    } else {
        base.len()
    };
    let other_start = if prefix < b.len() {
        b[prefix].start
    } else {
        other.len()
    };
    let end = if end_a < a.len() {
        a[end_a].start
    } else {
        base.len()
    };
    let other_end = if end_b < b.len() {
        b[end_b].start
    } else {
        other.len()
    };
    let mut edits = vec![];
    if let Some(anchors) = matches(&a[prefix..end_a], &b[prefix..end_b], budget) {
        let (mut at, mut bt) = (start, other_start);
        for (i, j) in anchors {
            let x = a[prefix + i];
            let y = b[prefix + j];
            local(
                &base[at..x.start],
                &other[bt..y.start],
                at,
                budget,
                &mut edits,
            );
            at = x.end;
            bt = y.end
        }
        local(
            &base[at..end],
            &other[bt..other_end],
            at,
            budget,
            &mut edits,
        );
    } else {
        local(
            &base[start..end],
            &other[other_start..other_end],
            start,
            budget,
            &mut edits,
        )
    }
    if edits.len() > MAX_EDITS {
        budget.coarse = true;
        return vec![Edit {
            start: 0,
            end: base.len(),
            text: other.into(),
        }];
    }
    edits
}
fn overlaps(a: &Edit, b: &Edit) -> bool {
    if a.start == a.end && b.start == b.end {
        return a.start == b.start;
    }
    if a.start == a.end {
        return b.start < a.start && a.start < b.end;
    }
    if b.start == b.end {
        return a.start < b.start && b.start < a.end;
    }
    a.start < b.end && b.start < a.end
}
fn region(base: &str, start: usize, end: usize, edits: &[&Edit]) -> Result<String, String> {
    let mut out = String::new();
    let mut at = start;
    for edit in edits {
        if edit.start < at
            || edit.end > end
            || !base.is_char_boundary(edit.start)
            || !base.is_char_boundary(edit.end)
        {
            return Err(INVALID.into());
        }
        out.push_str(&base[at..edit.start]);
        out.push_str(&edit.text);
        at = edit.end
    }
    out.push_str(&base[at..end]);
    Ok(out)
}
fn emit(segments: &mut Vec<Segment>, text: &str, source: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(Segment::Text {
        text: prior,
        source: old,
    }) = segments.last_mut()
    {
        if old == source {
            prior.push_str(text);
            return;
        }
    }
    segments.push(Segment::Text {
        text: text.into(),
        source: source.into(),
    })
}
pub(crate) fn merge(base: &str, left: &str, right: &str) -> Result<Merge, String> {
    if base
        .len()
        .checked_add(left.len())
        .and_then(|n| n.checked_add(right.len()))
        .is_none_or(|n| n > MAX_BYTES)
    {
        return Err(TOO_LARGE.into());
    }
    let mut segments = vec![];
    if left == right {
        emit(&mut segments, left, "both");
        return Ok(Merge {
            segments,
            coarse: false,
            conflicts: 0,
        });
    }
    if left == base {
        emit(&mut segments, right, "right");
        return Ok(Merge {
            segments,
            coarse: false,
            conflicts: 0,
        });
    }
    if right == base {
        emit(&mut segments, left, "left");
        return Ok(Merge {
            segments,
            coarse: false,
            conflicts: 0,
        });
    }
    let mut budget = Budget {
        cells: CELLS,
        coarse: false,
    };
    let a = diff(base, left, &mut budget);
    let b = diff(base, right, &mut budget);
    let (mut i, mut j, mut at, mut conflicts) = (0, 0, 0, 0);
    let (mut utf16_byte, mut utf16_position) = (0, 0);
    while i < a.len() || j < b.len() {
        let x = a.get(i);
        let y = b.get(j);
        if let (Some(x), Some(y)) = (x, y) {
            if overlaps(x, y) {
                let (mut end_i, mut end_j) = (i + 1, j + 1);
                let mut group = vec![x, y];
                loop {
                    let mut changed = false;
                    if let Some(next) = a.get(end_i) {
                        if group.iter().any(|old| overlaps(old, next)) {
                            group.push(next);
                            end_i += 1;
                            changed = true
                        }
                    }
                    if let Some(next) = b.get(end_j) {
                        if group.iter().any(|old| overlaps(old, next)) {
                            group.push(next);
                            end_j += 1;
                            changed = true
                        }
                    }
                    if !changed {
                        break;
                    }
                }
                let start = group.iter().map(|e| e.start).min().unwrap();
                let end = group.iter().map(|e| e.end).max().unwrap();
                emit(&mut segments, &base[at..start], "base");
                let original = &base[start..end];
                let left = region(base, start, end, &a[i..end_i].iter().collect::<Vec<_>>())?;
                let right = region(base, start, end, &b[j..end_j].iter().collect::<Vec<_>>())?;
                if left == right {
                    emit(&mut segments, &left, "both")
                } else if left == original {
                    emit(&mut segments, &right, "right")
                } else if right == original {
                    emit(&mut segments, &left, "left")
                } else {
                    conflicts += 1;
                    utf16_position += base[utf16_byte..start].encode_utf16().count();
                    let start_utf16 = utf16_position;
                    utf16_position += base[start..end].encode_utf16().count();
                    utf16_byte = end;
                    segments.push(Segment::Conflict {
                        id: format!("conflict-{conflicts}"),
                        base: original.into(),
                        left,
                        right,
                        start_utf16,
                        end_utf16: utf16_position,
                    });
                }
                i = end_i;
                j = end_j;
                at = end;
                continue;
            }
        }
        let left = match (x, y) {
            (Some(x), Some(y)) => {
                (x.start, usize::from(x.start != x.end), x.end)
                    <= (y.start, usize::from(y.start != y.end), y.end)
            }
            (Some(_), None) => true,
            _ => false,
        };
        let edit = if left {
            let e = &a[i];
            i += 1;
            e
        } else {
            let e = &b[j];
            j += 1;
            e
        };
        if edit.start < at {
            return Err(INVALID.into());
        }
        emit(&mut segments, &base[at..edit.start], "base");
        emit(
            &mut segments,
            &edit.text,
            if left { "left" } else { "right" },
        );
        at = edit.end;
    }
    emit(&mut segments, &base[at..], "base");
    Ok(Merge {
        segments,
        coarse: budget.coarse,
        conflicts,
    })
}
pub(crate) fn resolve(plan: &Merge, choices: &[Choice]) -> Result<String, String> {
    let expected: HashSet<_> = plan
        .segments
        .iter()
        .filter_map(|s| {
            if let Segment::Conflict { id, .. } = s {
                Some(id.as_str())
            } else {
                None
            }
        })
        .collect();
    let mut selected = HashMap::new();
    for choice in choices {
        if !expected.contains(choice.id.as_str())
            || selected.insert(choice.id.as_str(), choice).is_some()
            || (choice.pick == Pick::Custom) != choice.text.is_some()
        {
            return Err(INVALID.into());
        }
    }
    if selected.len() != expected.len() {
        return Err("MERGE_UNRESOLVED".into());
    }
    let mut result = String::new();
    for segment in &plan.segments {
        let text = match segment {
            Segment::Text { text, .. } => text,
            Segment::Conflict {
                id,
                base,
                left,
                right,
                ..
            } => {
                let choice = selected[id.as_str()];
                match choice.pick {
                    Pick::Base => base,
                    Pick::Left => left,
                    Pick::Right => right,
                    Pick::Custom => choice.text.as_ref().ok_or(INVALID)?,
                }
            }
        };
        if result
            .len()
            .checked_add(text.len())
            .is_none_or(|n| n > MAX_BYTES)
        {
            return Err(TOO_LARGE.into());
        }
        result.push_str(text)
    }
    Ok(result)
}
#[cfg(test)]
#[path = "merge_engine_tests.rs"]
mod tests;
