use super::*;
use crate::manuscripts::Chapter;
use std::borrow::Cow;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Anchor {
    schema: u8,
    pub start: usize,
    pub quote: String,
    prefix: String,
    suffix: String,
    block_revision: i64,
    body_sha256: String,
}
fn view(raw: &str) -> Cow<'_, str> {
    if raw.contains('\r') {
        Cow::Owned(raw.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(raw)
    }
}
fn at(text: &str, units: usize) -> Option<usize> {
    let mut n = 0;
    for (byte, c) in text.char_indices() {
        if n == units {
            return Some(byte);
        }
        n += c.len_utf16();
        if n > units {
            return None;
        }
    }
    (n == units).then_some(text.len())
}
fn units(text: &str) -> usize {
    text.encode_utf16().count()
}
impl Anchor {
    pub fn empty() -> Self {
        Self {
            schema: 1,
            start: 0,
            quote: String::new(),
            prefix: String::new(),
            suffix: String::new(),
            block_revision: 1,
            body_sha256: String::new(),
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != 1
            || self.start > serde_jcs::MAX_SAFE_INTEGER as usize
            || self.quote.is_empty()
            || units(&self.quote) > 4096
            || crate::writing_activity::characters(&self.quote) == 0
            || self.quote.contains('\r')
            || self.prefix.contains('\r')
            || self.suffix.contains('\r')
            || self.prefix.chars().count() > 48
            || self.suffix.chars().count() > 48
            || self.block_revision < 1
            || self.body_sha256.len() != 64
            || !self
                .body_sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return Err(INVALID.into());
        }
        Ok(())
    }
    pub fn context(&self) -> String {
        format!("{}{}{}", self.prefix, self.quote, self.suffix)
    }
    pub fn fingerprint(&self, chapter: &str, block: &str) -> Result<String, String> {
        Ok(hash(
            serde_jcs::to_vec(&json!({"chapter":chapter,"block":block,"anchor":self}))
                .map_err(|_| INVALID)?,
        ))
    }
    fn from(chapter: &Chapter, start: usize, quote: &str) -> Result<Self, String> {
        let text = view(&chapter.text);
        let byte = at(&text, start).ok_or(CONFLICT)?;
        let end = byte
            .checked_add(quote.len())
            .filter(|n| *n <= text.len() && text.is_char_boundary(*n))
            .ok_or(CONFLICT)?;
        if text.get(byte..end) != Some(quote) {
            return Err(CONFLICT.into());
        }
        let prefix = text[..byte]
            .chars()
            .rev()
            .take(48)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let suffix = text[end..].chars().take(48).collect();
        let data = Self {
            schema: 1,
            start,
            quote: quote.into(),
            prefix,
            suffix,
            block_revision: chapter.block_revision,
            body_sha256: hash(&chapter.text),
        };
        data.validate()?;
        Ok(data)
    }
    pub fn capture(work: &Work, target: &Selection) -> Result<Self, String> {
        if !ids::valid_id(&target.chapter_id) {
            return Err("COMMAND_INVALID".into());
        }
        Self::from(
            save::selected(work, Some(&target.chapter_id))?,
            target.start,
            &target.quote,
        )
    }
    pub fn verify(&self, block: &str, chapter: &Chapter) -> Result<(), String> {
        self.validate()?;
        if block != chapter.block_id
            || self.block_revision != chapter.block_revision
            || self.body_sha256 != hash(&chapter.text)
        {
            return Err(INVALID.into());
        }
        let data = Self::from(chapter, self.start, &self.quote)?;
        if data.prefix != self.prefix || data.suffix != self.suffix {
            return Err(INVALID.into());
        }
        Ok(())
    }
    fn literal(
        &self,
        before: &Chapter,
        after: &Chapter,
        query: &str,
        replacement: &str,
    ) -> Result<Option<Self>, String> {
        self.verify(&before.block_id, before)?;
        let text = view(&before.text);
        let query = view(query);
        let replacement = view(replacement);
        if query.is_empty() {
            return Err(INVALID.into());
        }
        let end = self.start + units(&self.quote);
        let hit_units = units(&query);
        let growth = units(&replacement) as i64 - hit_units as i64;
        let mut shift: i64 = 0;
        let mut previous = 0;
        let mut position = 0;
        for (byte, hit) in text.match_indices(query.as_ref()) {
            position += units(&text[previous..byte]);
            let start = position;
            let until = start + hit_units;
            previous = byte + hit.len();
            position = until;
            if start >= end {
                break;
            }
            if until > self.start {
                return Ok(None);
            }
            shift += growth;
        }
        let start = i64::try_from(self.start)
            .ok()
            .and_then(|n| n.checked_add(shift))
            .and_then(|n| usize::try_from(n).ok())
            .ok_or(INVALID)?;
        Ok(Self::from(after, start, &self.quote).ok())
    }
    fn adjusted(&self, before: &Chapter, after: &Chapter) -> Result<Option<Self>, String> {
        self.verify(&before.block_id, before)?;
        let old = view(&before.text);
        let new = view(&after.text);
        let mut start = 0;
        for (a, b) in old.chars().zip(new.chars()) {
            if a != b {
                break;
            }
            start += a.len_utf16();
        }
        let old_start = at(&old, start).ok_or(INVALID)?;
        let new_start = at(&new, start).ok_or(INVALID)?;
        let mut suffix = 0;
        for (a, b) in old[old_start..]
            .chars()
            .rev()
            .zip(new[new_start..].chars().rev())
        {
            if a != b {
                break;
            }
            suffix += a.len_utf16();
        }
        let old_end = units(&old) - suffix;
        let new_end = units(&new) - suffix;
        let end = self.start + units(&self.quote);
        let candidate = if end <= start {
            Some(self.start)
        } else if self.start >= old_end {
            self.start
                .checked_sub(old_end)
                .and_then(|n| n.checked_add(new_end))
        } else {
            // A broad save can include several disjoint replacements. Relocate
            // only a unique, unchanged complete context in both authoritative
            // bodies; a quote alone must never select a different occurrence.
            let context = self.context();
            let unique = |text: &str| {
                let first = text.find(&context)?;
                // Include overlapping occurrences; match_indices deliberately
                // skips those and cannot prove a context is unique.
                let next = first + context.chars().next()?.len_utf8();
                (!text[next..].contains(&context)).then_some(first)
            };
            if unique(&old).is_some() {
                unique(&new).map(|byte| units(&new[..byte]) + units(&self.prefix))
            } else {
                None
            }
        };
        match candidate {
            Some(start) => Ok(Self::from(after, start, &self.quote).ok()),
            None => Ok(None),
        }
    }
}
#[derive(Clone, Serialize)]
pub(crate) struct Adjustment {
    before: Stored,
    after: Stored,
}
#[derive(Deserialize)]
struct Delta {
    offset_bytes: usize,
    delete_bytes: usize,
    insert: String,
}
fn prior(after: &Chapter, forward: &Value, inverse: &Value) -> Result<Chapter, String> {
    let a: Delta = serde_json::from_value(forward.clone()).map_err(|_| INVALID)?;
    let b: Delta = serde_json::from_value(inverse.clone()).map_err(|_| INVALID)?;
    let end = b.offset_bytes.checked_add(b.delete_bytes).ok_or(INVALID)?;
    if after.block_revision <= 1
        || a.offset_bytes != b.offset_bytes
        || a.insert.len() != b.delete_bytes
        || a.delete_bytes != b.insert.len()
        || after.text.get(b.offset_bytes..end) != Some(a.insert.as_str())
    {
        return Err(INVALID.into());
    }
    let mut before = after.clone();
    before.text.replace_range(b.offset_bytes..end, &b.insert);
    before.block_revision -= 1;
    Ok(before)
}

pub(crate) fn on_record(
    tx: &Transaction<'_>,
    project: &str,
    work: &Work,
    kind: &str,
    now: i64,
    effect: &crate::save::Effect,
    literal: Option<(&str, &str)>,
) -> Result<Vec<Adjustment>, String> {
    let (forward, inverse) = (&effect.forward, &effect.inverse);
    let text = matches!(
        kind,
        "chapter.save" | "document.save" | "history.restore" | "draft.recover" | "history.merge"
    );
    let structure = kind.starts_with("chapter.") && !text;
    if (!text && !structure) || !ready(tx)? {
        return Ok(vec![]);
    }
    let rows = store::load(tx, project, &work.document_id)?;
    if rows.is_empty() {
        return Ok(vec![]);
    }
    let current = manuscripts::get(tx, project, &work.document_id)?;
    let chapter = if text {
        let id = forward["chapter_id"]
            .as_str()
            .or_else(|| (current.chapters.len() == 1).then(|| current.chapters[0].id.as_str()))
            .ok_or(INVALID)?;
        Some(
            current
                .chapters
                .iter()
                .find(|c| c.id == id)
                .ok_or(INVALID)?,
        )
    } else {
        None
    };
    let before = chapter
        .map(|after| prior(after, forward, inverse))
        .transpose()?;
    let mut changes = vec![];
    for old in rows {
        if old.anchor_status != "attached" {
            continue;
        }
        let live = current
            .chapters
            .iter()
            .find(|c| c.id == old.chapter_id)
            .ok_or(INVALID)?;
        if chapter.is_some_and(|c| c.id != old.chapter_id) {
            continue;
        }
        let mut next = old.clone();
        if next.version >= serde_jcs::MAX_SAFE_INTEGER as i64
            || next.anchor_revision >= serde_jcs::MAX_SAFE_INTEGER as i64
        {
            return Err(CONFLICT.into());
        }
        if live.block_id != old.block_id {
            next.anchor_status = "orphaned".into();
        } else if let Some(before) = &before {
            let adjusted = match literal {
                Some((query, replacement)) => {
                    old.anchor.literal(before, live, query, replacement)?
                }
                None => old.anchor.adjusted(before, live)?,
            };
            match adjusted {
                Some(anchor) => next.anchor = anchor,
                None => next.anchor_status = "orphaned".into(),
            }
        } else {
            old.anchor.verify(&old.block_id, live)?;
            continue;
        }
        next.version += 1;
        next.anchor_revision += 1;
        next.updated_at = now.max(old.updated_at);
        store::put(tx, project, &work.document_id, Some(&old), &next)?;
        changes.push(Adjustment {
            before: old,
            after: next,
        });
    }
    Ok(changes)
}
// The primary receipt stays unchanged. Secondary operations share its group,
// session and transaction, and are intentionally excluded from save counters.
pub(crate) fn record_adjustments(
    tx: &Transaction<'_>,
    project: &str,
    session: &str,
    transaction: &str,
    group: &str,
    now: i64,
    changes: &[Adjustment],
) -> Result<(), String> {
    for (index, change) in changes.iter().enumerate() {
        let count=tx.execute("INSERT INTO edit_operations(id,environment_id,project_id,session_id,transaction_id,operation_group_id,sequence_no,target_type,target_id,operation_type,operation_data_json,inverse_data_json,source,command_id,created_at)
          VALUES(?1,'development',?2,?3,?4,?5,?6,'comment',?7,'comment.anchor_adjust',?8,?9,'system',NULL,?10)",
          params![ids::new_id()?,project,session,transaction,group,(index+2) as i64,change.after.id,json!(change.after).to_string(),json!(change.before).to_string(),now]).map_err(sql_error)?;
        if count != 1 {
            return Err(CONFLICT.into());
        }
    }
    Ok(())
}
