//! The editor uses LF-normalized UTF-16 positions. Store the exact quote and
//! neighboring characters, never a second copy of the authoritative manuscript.
use super::{CONFLICT, INVALID, Target};
use crate::manuscripts::Chapter;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

const SIDE: usize = 32;
const MAX_QUOTE: usize = 4096;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Context {
    pub before: String,
    pub quote: String,
    pub after: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Position {
    pub start: usize,
    pub end: usize,
    pub distinct: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub(super) struct Anchor {
    pub chapter: String,
    pub block: String,
    pub block_revision: i64,
    pub position: Position,
    pub context: Context,
    pub orphaned: bool,
}

pub(super) fn display(text: &str) -> Cow<'_, str> {
    if text.contains('\r') {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

fn byte_at(text: &str, units: usize) -> Option<usize> {
    let mut left = units;
    for (i, c) in text.char_indices() {
        if left == 0 {
            return Some(i);
        }
        left = left.checked_sub(c.len_utf16())?;
    }
    (left == 0).then_some(text.len())
}

fn valid_quote(s: &str) -> bool {
    !s.trim().is_empty() && !s.contains('\r') && s.encode_utf16().count() <= MAX_QUOTE
}

impl Anchor {
    pub fn capture(chapter: &Chapter, target: &Target) -> Result<Self, String> {
        if chapter.id != target.chapter_id || chapter.archived || !valid_quote(&target.quote) {
            return Err("COMMAND_INVALID".into());
        }
        let text = display(&chapter.text);
        let byte = byte_at(&text, target.start).ok_or(CONFLICT)?;
        let tail = text[byte..].strip_prefix(&target.quote).ok_or(CONFLICT)?;
        let preceding = &text[..byte];
        let from = preceding
            .char_indices()
            .rev()
            .nth(SIDE - 1)
            .map_or(0, |(p, _)| p);
        let window = &text[from..byte
            + target.quote.len()
            + tail.chars().take(SIDE).map(char::len_utf8).sum::<usize>()];
        Ok(Self {
            chapter: chapter.id.clone(),
            block: chapter.block_id.clone(),
            block_revision: chapter.block_revision,
            position: Position {
                start: target.start,
                end: target.start + target.quote.encode_utf16().count(),
                distinct: unique(&text, window).is_some(),
            },
            context: Context {
                before: preceding[from..].to_owned(),
                quote: target.quote.clone(),
                after: tail.chars().take(SIDE).collect(),
            },
            orphaned: false,
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        let ctx = &self.context;
        if !valid_quote(&ctx.quote)
            || self.position.end.checked_sub(self.position.start)
                != Some(ctx.quote.encode_utf16().count())
            || self.position.end > serde_jcs::MAX_SAFE_INTEGER as usize
            || ctx.before.chars().count() > SIDE
            || ctx.after.chars().count() > SIDE
            || ctx.before.contains('\r')
            || ctx.after.contains('\r')
        {
            return Err(INVALID.into());
        }
        Ok(())
    }

    pub fn matches(&self, chapter: &Chapter) -> bool {
        if self.orphaned
            || self.block != chapter.block_id
            || self.chapter != chapter.id
            || self.block_revision != chapter.block_revision
        {
            return false;
        }
        let text = display(&chapter.text);
        let Some(byte) = byte_at(&text, self.position.start) else {
            return false;
        };
        let ctx = &self.context;
        text[..byte].ends_with(&ctx.before)
            && text[byte..]
                .strip_prefix(&ctx.quote)
                .is_some_and(|tail| tail.starts_with(&ctx.after))
    }
}

// Detect overlapping matches too (e.g. "人人" occurs twice in "人人人").
fn unique(text: &str, needle: &str) -> Option<usize> {
    let pos = text.find(needle)?;
    let next = pos + needle.chars().next()?.len_utf8();
    (!text[next..].contains(needle)).then_some(pos)
}

impl Anchor {
    // No nearest-offset fallback. If either the old or the new location is
    // ambiguous, keep the old quote, do not silently jump to another sentence.
    pub fn relocate(&self, chapter: &Chapter, prior: Option<&Chapter>) -> Option<Self> {
        if self.orphaned
            || self.block != chapter.block_id
            || self.chapter != chapter.id
            || !self.position.distinct
            || self.block_revision.checked_add(1) != Some(chapter.block_revision)
        {
            return None;
        }
        let text = display(&chapter.text);
        let context = &self.context;
        let needle = [context.before.as_str(), &context.quote, &context.after].concat();
        let byte = if let Some(found) = unique(&text, &needle) {
            found + context.before.len()
        } else {
            // Typing immediately beside the quote changes its stored context.
            // Only the verified pre-edit block can prove a common prefix/suffix.
            // Never use this branch for historical restores or ambiguous text.
            let prior = prior?;
            if !self.matches(prior) {
                return None;
            }
            let old = display(&prior.text);
            let old_at = unique(&old, &context.quote)?;
            let new_at = unique(&text, &context.quote)?;
            let same_left = old[..old_at] == text[..new_at];
            let same_right = old[old_at..] == text[new_at..];
            if !same_left && !same_right {
                return None;
            }
            new_at
        };
        self.at(chapter, text[..byte].encode_utf16().count())
    }

    pub fn at(&self, chapter: &Chapter, start: usize) -> Option<Self> {
        Self::capture(
            chapter,
            &Target {
                chapter_id: chapter.id.clone(),
                start,
                quote: self.context.quote.clone(),
            },
        )
        .ok()
    }
}

// Split and merge preserve the source bytes. Translate the old editor offset
// to its original boundary, including mixed CRLF/lone CR and surrogate pairs.
pub(super) fn raw_at(text: &str, units: usize) -> Option<usize> {
    let mut i = 0;
    let mut it = text.char_indices().peekable();
    while let Some((byte, ch)) = it.next() {
        if i == units {
            return Some(byte);
        }
        if ch == '\r' {
            it.next_if(|&(_, next)| next == '\n');
        }
        i += ch.len_utf16();
        if i > units {
            return None;
        }
    }
    (i == units).then_some(text.len())
}
