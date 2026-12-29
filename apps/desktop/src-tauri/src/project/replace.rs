//! One confirmation, one SQLite transaction. Each changed chapter advances
//! the document by one ordinary, replayable chapter.save operation.
mod literal;
mod replay;
#[cfg(test)]
mod tests;

use super::Project;
use crate::{
    checkpoints, ids,
    manuscripts::{self, Work},
    save::{self, Command, Edit, Effect, sql_error},
    snapshots::{self, Capture},
};
use literal::{Literal, MAX_GROWTH};
use rusqlite::{Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const CONFLICT: &str = "REVISION_CONFLICT";
const INVALID: &str = "HISTORY_INVALID";
const KIND: &str = "work.replace";

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReplaceTarget {
    pub chapter_id: String,
    pub sha256: String,
    // The actual number to replace. A partial target stripped of its
    // selector must fail the original whole-chapter count check.
    pub count: usize,
    #[serde(default, skip_serializing_if = "HitSelection::is_all")]
    pub selection: HitSelection,
}

// Omission alone means the legacy whole chapter. Never treat null, a missing
// mode or a malformed exception list as permission to replace every match.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(tag = "mode", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum HitSelection {
    #[default]
    #[serde(skip)]
    All,
    Include {
        total: usize,
        ordinals: Vec<usize>,
    },
    Exclude {
        total: usize,
        ordinals: Vec<usize>,
    },
}

impl HitSelection {
    fn is_all(&self) -> bool {
        matches!(self, Self::All)
    }

    // One-based non-overlapping ordinals in this exact chapter's LF view.
    fn total(&self, selected: usize) -> Option<usize> {
        if selected == 0 || selected > serde_jcs::MAX_SAFE_INTEGER as usize {
            return None;
        }
        let (total, ordinals, expected) = match self {
            Self::All => return Some(selected),
            Self::Include { total, ordinals } => (*total, ordinals, selected),
            Self::Exclude { total, ordinals } => (*total, ordinals, total.checked_sub(selected)?),
        };
        (selected < total
            && total <= serde_jcs::MAX_SAFE_INTEGER as usize
            && ordinals.len() == expected
            && *ordinals.first()? > 0
            && *ordinals.last()? <= total
            && ordinals.windows(2).all(|pair| pair[0] < pair[1]))
        .then_some(total)
    }

    fn includes(&self, ordinal: usize) -> bool {
        match self {
            Self::All => true,
            Self::Include { ordinals, .. } => ordinals.binary_search(&ordinal).is_ok(),
            Self::Exclude { ordinals, .. } => ordinals.binary_search(&ordinal).is_err(),
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReplaceRequest {
    pub work_id: String,
    pub document_id: String,
    pub expected_revision: i64,
    pub command_id: String,
    pub query: String,
    pub replacement: String,
    pub targets: Vec<ReplaceTarget>,
}

fn hash(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

impl ReplaceRequest {
    fn command<'a>(&'a self, project: &'a str, actor: &str) -> Result<Command<'a>, String> {
        if !ids::valid_id(&self.work_id)
            || !ids::valid_id(&self.document_id)
            || self.expected_revision < 1
            || self.targets.is_empty()
            || self.expected_revision
                > serde_jcs::MAX_SAFE_INTEGER as i64 - self.targets.len() as i64
            || self.targets.iter().any(|target| {
                !ids::valid_id(&target.chapter_id)
                    || target.selection.total(target.count).is_none()
                    || target.sha256.len() != 64
                    || !target
                        .sha256
                        .bytes()
                        .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            })
        {
            return Err("批量替换请求无效，请重新查找并确认所选章节。".into());
        }
        Command::new(
            project,
            actor,
            &self.command_id,
            KIND,
            json!({
                "work_id": self.work_id, "document_id": self.document_id,
                "expected_revision": self.expected_revision, "targets": self.targets,
                "query_sha256": hash(&self.query), "replacement_sha256": hash(&self.replacement)
            }),
        )
    }

    // Consume the live ordered placements once. A duplicate, archived, foreign
    // or reordered target cannot match any remaining active placement.
    fn positions(&self, work: &Work) -> Result<Vec<usize>, String> {
        if self.work_id != work.id || self.document_id != work.document_id {
            return Err(CONFLICT.into());
        }
        let mut chapters = work.chapters.iter().enumerate();
        self.targets
            .iter()
            .map(|target| {
                chapters
                    .find(|(_, c)| c.id == target.chapter_id && !c.archived)
                    .map(|(index, _)| index)
                    .ok_or_else(|| CONFLICT.to_owned())
            })
            .collect()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Child {
    chapter_id: String,
    command_id: String,
    snapshot_id: String,
    revision: i64,
    sha256: String,
}

impl Child {
    fn result(&self, request: &ReplaceRequest) -> Value {
        json!({
            "document_id": request.document_id, "chapter_id": self.chapter_id,
            "revision": self.revision, "snapshot_id": self.snapshot_id,
            "sha256": self.sha256, "batch_id": request.command_id
        })
    }
}

// History and structural undo read $.revision from receipts. Only the children
// own document revisions. The parent indexes their independent recovery points.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    work_id: String,
    document_id: String,
    base_revision: i64,
    final_revision: i64,
    children: Vec<Child>,
}

impl Receipt {
    fn index(&self) -> (Value, Value) {
        let commands: Vec<_> = self.children.iter().map(|c| &c.command_id).collect();
        let snapshots: Vec<_> = self.children.iter().rev().map(|c| &c.snapshot_id).collect();
        (
            json!({"commands": commands}),
            json!({"snapshots": snapshots}),
        )
    }
}

struct Batch<'a> {
    project: &'a str,
    actor: &'a str,
    request: &'a ReplaceRequest,
    literal: Literal<'a>,
}

impl Project {
    pub(crate) fn replace_chapters(&mut self, request: &ReplaceRequest) -> Result<Work, String> {
        transaction(&self.db, self.id(), &self.binding.actor, request, || {
            self.verify()
        })
    }
}

// The same transaction body is exercised on synthetic SQLite databases without
// pretending that Linux can authorize a Windows FolderGuard.
pub(crate) fn transaction(
    db: &rusqlite::Connection,
    project: &str,
    actor: &str,
    request: &ReplaceRequest,
    verify: impl Fn() -> Result<(), String>,
) -> Result<Work, String> {
    let batch = Batch {
        project,
        actor,
        request,
        literal: Literal::new(request)?,
    };
    let parent = request.command(batch.project, batch.actor)?;
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate).map_err(sql_error)?;
    verify()?;
    let prior = parent.replay(&tx)?;
    let work = manuscripts::get(&tx, batch.project, &request.document_id)?;
    let positions = request.positions(&work)?;
    // Advancing the document would also invalidate a recovery draft on
    // an unselected chapter of this work. Other works remain independent.
    if !checkpoints::pending(&tx, batch.project, batch.actor, &work)?.is_empty() {
        return Err("请先处理这部作品的未保存草稿，再重新查找。".into());
    }
    let result = if let Some(reply) = prior {
        batch.verify_replay(&tx, &work, &positions, reply)?;
        work
    } else {
        batch.apply(&tx, parent, work, &positions)?
    };
    verify()?;
    tx.commit().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
    Ok(result)
}

impl Batch<'_> {
    fn apply(
        &self,
        tx: &Transaction<'_>,
        parent: Command<'_>,
        mut work: Work,
        positions: &[usize],
    ) -> Result<Work, String> {
        if work.revision != self.request.expected_revision {
            return Err(CONFLICT.into());
        }
        let mut remaining = MAX_GROWTH;
        let mut edits = Vec::with_capacity(positions.len());
        let mut now = ids::now_ms().max(work.updated_at);
        for (&at, target) in positions.iter().zip(&self.request.targets) {
            let chapter = &work.chapters[at];
            if hash(&chapter.text) != target.sha256 {
                return Err(CONFLICT.into());
            }
            now = now.max(chapter.updated_at);
            let text = self.literal.apply(&chapter.text, target, &mut remaining)?;
            edits.push((at, text, &target.selection));
        }

        let mut children = Vec::with_capacity(edits.len());
        for (at, text, selection) in edits {
            children.push(self.save_one(tx, &mut work, at, text, selection, now)?);
        }
        let receipt = Receipt {
            work_id: work.id.clone(),
            document_id: work.document_id.clone(),
            base_revision: self.request.expected_revision,
            final_revision: work.revision,
            children,
        };
        let (forward, inverse) = receipt.index();
        parent.start(tx, &work, now)?;
        parent.record(
            tx,
            &work,
            now,
            Effect {
                group: ids::new_id()?,
                result: json!(receipt),
                forward,
                inverse,
            },
        )?;
        // Re-read after *all* receipts, while rollback is still possible. Include
        // unchanged chapters, exact block identities, revisions and ordering.
        let actual = manuscripts::get(tx, self.project, &work.document_id)?;
        if actual.id != work.id
            || actual.title != work.title
            || actual.sectioned != work.sectioned
            || actual.revision != work.revision
            || actual.updated_at != work.updated_at
            || actual.chapters != work.chapters
        {
            return Err(CONFLICT.into());
        }
        Ok(actual)
    }

    fn save_one(
        &self,
        tx: &Transaction<'_>,
        work: &mut Work,
        at: usize,
        text: String,
        selection: &HitSelection,
        now: i64,
    ) -> Result<Child, String> {
        let chapter = &work.chapters[at];
        let id = ids::new_id()?;
        let command = Edit {
            document: &work.document_id,
            chapter: Some(&chapter.id),
            expected: work.revision,
            text: &text,
            command: &id,
        }
        .prepare(self.project, self.actor)?;
        let snapshot_id = snapshots::append(
            tx,
            self.project,
            work,
            command.transaction(),
            now,
            Capture {
                chapter: &chapter.id,
                kind: "milestone",
                category: "automatic",
                name: "批量替换前",
                note: "",
                origin: None,
            },
        )?;
        let (forward, inverse) = save::changes(chapter, &text);
        let revision = manuscripts::set_text(tx, work, chapter, &text, now)?;
        let child = Child {
            chapter_id: chapter.id.clone(),
            command_id: id.clone(),
            snapshot_id,
            revision,
            sha256: hash(&text),
        };
        command.start(tx, work, now)?;
        command.record_mapped(
            tx,
            work,
            now,
            Effect {
                group: ids::new_id()?,
                forward,
                inverse,
                result: child.result(self.request),
            },
            Some(crate::annotations::Mapping::Literal {
                query: &self.request.query,
                replacement: &self.request.replacement,
                selected: &|ordinal| selection.includes(ordinal),
            }),
        )?;
        // Mirror set_text's postconditions for the next snapshot. Reload the
        // entire work only once at the end, not for each chapter of a novel.
        let saved = &mut work.chapters[at];
        saved.text = text;
        saved.block_revision += 1;
        saved.updated_at = now;
        work.revision = revision;
        work.updated_at = now;
        Ok(child)
    }
}
