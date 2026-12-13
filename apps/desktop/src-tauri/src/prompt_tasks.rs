//! D03. A prompt is an author's frozen selection and instructions, never an
//! executable request. Scope and source bytes are proved by the native service.
use crate::{
    ids,
    manuscripts::{self, Chapter, Work},
    save::{Command, Effect, require_one, sql_error},
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{borrow::Cow, collections::HashMap};

#[cfg(test)]
mod tests;

const INVALID: &str = "PROMPT_TASK_INVALID";
const CHANGED: &str = "PROMPT_SOURCE_CHANGED";
const SCOPE: &str = "PROMPT_SCOPE_INVALID";
const SELECTION: &str = "PROMPT_SELECTION_INVALID";
const SUBJ: &str = "prompt_task";
const MAX: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    command_id: String,
    pub project_id: String,
    work_id: String,
    document_id: String,
    chapter_id: String,
    expected_revision: i64,
    start: i64,
    end: i64,
    selected_text: String,
    task_type: String,
    prompt_text: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Selection {
    version: u8,
    chapter_id: String,
    chapter_title: String,
    source_revision: i64,
    source_sha256: String,
    start: i64,
    end: i64,
    selected_text: String,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Snapshot {
    selection: Selection,
    digest: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Task {
    id: String,
    project_id: String,
    work_id: String,
    document_id: String,
    chapter_id: String,
    chapter_title: String,
    source_revision: i64,
    start: i64,
    end: i64,
    selected_text: String,
    task_type: String,
    prompt_text: String,
    created_at: i64,
    source_state: &'static str,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Directory {
    project_id: String,
    work_id: String,
    document_id: String,
    tasks: Vec<Task>,
}
#[derive(Serialize)]
pub(crate) struct Saved {
    directory: Directory,
    id: String,
    replayed: bool,
}

fn lf(raw: &str) -> Cow<'_, str> {
    if raw.contains('\r') {
        Cow::Owned(raw.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(raw)
    }
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn check_fields(kind: &str, prompt: &str) -> Result<(), String> {
    if kind.trim().is_empty()
        || kind.chars().count() > 100
        || kind.chars().any(char::is_control)
        || prompt.trim().is_empty()
        || prompt.chars().count() > 40_000
        || prompt
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(INVALID.into());
    }
    Ok(())
}

fn check_offsets(start: i64, end: i64, selected: &str) -> Result<(), String> {
    if !(0..=MAX).contains(&start)
        || !(1..=MAX).contains(&end)
        || selected.trim().is_empty()
        || selected.contains(['\r', '\0'])
        || selected.chars().count() > 20_000
        || end - start != selected.encode_utf16().count() as i64
    {
        return Err(SELECTION.into());
    }
    Ok(())
}

// UTF-16 code units are what selectionStart/End expose on Windows. Do not
// round a split surrogate or search elsewhere for the same words.
fn exact_selection(body: &str, start: i64, selected: &str) -> bool {
    let mut offset = 0_i64;
    for (byte, c) in body.char_indices() {
        if start == offset {
            return body[byte..].starts_with(selected);
        }
        offset += c.len_utf16() as i64;
        if offset > start {
            return false;
        }
    }
    false
}

fn source(db: &Connection, project: &str, document: &str) -> Result<Work, String> {
    if !ids::valid_id(project)
        || !ids::valid_id(document)
        || !db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id
        JOIN projects p ON w.project_id=p.id WHERE p.id=?1 AND d.id=?2 AND d.deleted_at IS NULL
        AND d.status<>'archived' AND w.deleted_at IS NULL AND w.archived_at IS NULL
        AND p.deleted_at IS NULL)",
                [project, document],
                |r| r.get::<_, bool>(0),
            )
            .map_err(sql_error)?
    {
        return Err(SCOPE.into());
    }
    manuscripts::get(db, project, document)
}

#[derive(Serialize)]
struct Context<'a> {
    id: &'a str,
    project: &'a str,
    work: &'a str,
    document: &'a str,
    created: i64,
    kind: &'a str,
    prompt: &'a str,
}
impl Context<'_> {
    fn proof(&self, selection: &Selection) -> Result<String, String> {
        let bytes =
            serde_json::to_vec(&("vss.prompt-task.v1", self, selection)).map_err(|_| INVALID)?;
        Ok(digest(&bytes))
    }
}

fn directory(db: &Connection, project: &str, work: &Work) -> Result<Directory, String> {
    // Hash each current chapter at most once, even when many prompts share it.
    let chapters: HashMap<&str, &Chapter> =
        work.chapters.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut hashes = HashMap::new();
    let mut tasks = Vec::new();
    let mut statement = db
        .prepare_cached(
            "SELECT id,task_type,prompt_text,created_at,selection_snapshot_json FROM prompt_tasks
         WHERE document_id=?1 AND project_id=?2 AND work_id=?3 AND node_id IS NULL
         ORDER BY created_at DESC,id",
        )
        .map_err(sql_error)?;
    let mut rows = statement
        .query(params![work.document_id, project, work.id])
        .map_err(sql_error)?;
    while let Some(row) = rows.next().map_err(sql_error)? {
        let id: String = row.get(0).map_err(sql_error)?;
        let task_type: String = row.get(1).map_err(sql_error)?;
        let prompt_text: String = row.get(2).map_err(sql_error)?;
        let created_at: i64 = row.get(3).map_err(sql_error)?;
        let Snapshot {
            selection: s,
            digest: proof,
        } = serde_json::from_str(&row.get::<_, String>(4).map_err(sql_error)?)
            .map_err(|_| INVALID)?;
        let context = Context {
            id: &id,
            project,
            work: &work.id,
            document: &work.document_id,
            kind: &task_type,
            prompt: &prompt_text,
            created: created_at,
        };
        check_fields(&task_type, &prompt_text)?;
        check_offsets(s.start, s.end, &s.selected_text)?;
        if s.version != 1
            || !ids::valid_id(&id)
            || !ids::valid_id(&s.chapter_id)
            || !(1..=MAX).contains(&s.source_revision)
            || !(0..=MAX).contains(&created_at)
            || context.proof(&s)? != proof
        {
            return Err(INVALID.into());
        }
        let source_state = match chapters.get(s.chapter_id.as_str()) {
            None => "unavailable",
            Some(c) if c.archived => "unavailable",
            Some(c)
                if work.revision == s.source_revision
                    && s.chapter_title == c.title
                    && hashes
                        .entry(c.id.as_str())
                        .or_insert_with(|| digest(lf(&c.text).as_bytes()))
                        .as_str()
                        == s.source_sha256 =>
            {
                "unchanged"
            }
            _ => "changed",
        };
        tasks.push(Task {
            id,
            project_id: project.into(),
            work_id: work.id.clone(),
            document_id: work.document_id.clone(),
            chapter_id: s.chapter_id,
            chapter_title: s.chapter_title,
            source_revision: s.source_revision,
            start: s.start,
            end: s.end,
            selected_text: s.selected_text,
            task_type,
            prompt_text,
            created_at,
            source_state,
        });
    }
    Ok(Directory {
        project_id: project.into(),
        document_id: work.document_id.clone(),
        work_id: work.id.clone(),
        tasks,
    })
}

pub(crate) fn load(db: &Connection, project: &str, document: &str) -> Result<Directory, String> {
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let work = source(&tx, project, document)?;
    let result = directory(&tx, project, &work)?;
    tx.commit().map_err(sql_error)?;
    Ok(result)
}

impl Request {
    fn validate(&self, project: &str) -> Result<(), String> {
        if self.project_id != project
            || ![&self.work_id, &self.document_id, &self.chapter_id]
                .iter()
                .all(|id| ids::valid_id(id))
        {
            return Err(SCOPE.into());
        }
        if !(1..=MAX).contains(&self.expected_revision) {
            return Err(CHANGED.into());
        }
        check_fields(&self.task_type, &self.prompt_text)?;
        check_offsets(self.start, self.end, &self.selected_text)
    }

    fn snapshot(&self, work: &Work) -> Result<Selection, String> {
        if work.revision != self.expected_revision {
            return Err(CHANGED.into());
        }
        let c = work
            .chapters
            .iter()
            .find(|c| c.id == self.chapter_id && !c.archived)
            .ok_or(CHANGED)?;
        let text = lf(&c.text);
        if !exact_selection(&text, self.start, &self.selected_text) {
            return Err(SELECTION.into());
        }
        Ok(Selection {
            version: 1,
            chapter_id: c.id.clone(),
            chapter_title: c.title.clone(),
            source_revision: work.revision,
            source_sha256: digest(text.as_bytes()),
            start: self.start,
            end: self.end,
            selected_text: self.selected_text.clone(),
        })
    }

    fn matches(&self, t: &Task) -> bool {
        t.chapter_id == self.chapter_id
            && t.source_revision == self.expected_revision
            && t.start == self.start
            && t.end == self.end
            && t.selected_text == self.selected_text
            && t.task_type == self.task_type
            && t.prompt_text == self.prompt_text
    }
}

pub(crate) fn commit(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: &Request,
) -> Result<Saved, String> {
    request.validate(project)?;
    let command = Command::new(
        project,
        actor,
        &request.command_id,
        "prompt_task.create",
        json!(request),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let work = source(&tx, project, &request.document_id)?;
    if work.id != request.work_id {
        return Err(SCOPE.into());
    }
    if let Some(receipt) = command.replay_scoped(&tx, &request.document_id, SUBJ, None)? {
        let id = receipt["recordId"].as_str().ok_or("HISTORY_INVALID")?;
        let directory = directory(&tx, project, &work)?;
        let prior = directory
            .tasks
            .iter()
            .find(|t| t.id == id)
            .ok_or("HISTORY_INVALID")?;
        if !request.matches(prior) || receipt["createdAt"] != prior.created_at {
            return Err("HISTORY_INVALID".into());
        }
        tx.commit().map_err(sql_error)?;
        return Ok(Saved {
            directory,
            id: id.into(),
            replayed: true,
        });
    }
    let selection = request.snapshot(&work)?;
    let id = ids::new_id()?;
    // Keep generated tasks in creation order, including two saves in the
    // same millisecond and a local clock adjustment.
    let last: i64 = tx
        .query_row(
            "SELECT coalesce(max(created_at),0) FROM prompt_tasks WHERE document_id=?1",
            [&work.document_id],
            |r| r.get(0),
        )
        .map_err(sql_error)?;
    if !(0..MAX).contains(&last) {
        return Err(INVALID.into());
    }
    let created = ids::now_ms().max(last + 1);
    let context = Context {
        id: &id,
        project,
        work: &work.id,
        document: &work.document_id,
        created,
        kind: &request.task_type,
        prompt: &request.prompt_text,
    };
    let proof = context.proof(&selection)?;
    let snapshot = serde_json::to_string(&Snapshot {
        selection,
        digest: proof.clone(),
    })
    .map_err(|_| INVALID)?;
    require_one(tx.execute(
        "INSERT INTO prompt_tasks(id,project_id,work_id,document_id,selection_snapshot_json,
        task_type,prompt_text,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![
            id,
            project,
            work.id,
            work.document_id,
            snapshot,
            request.task_type,
            request.prompt_text,
            created
        ],
    ))?;
    let directory = directory(&tx, project, &work)?;
    if !directory
        .tasks
        .first()
        .is_some_and(|t| t.id == id && request.matches(t) && t.source_state == "unchanged")
    {
        return Err(INVALID.into());
    }
    // The operation receipt is sufficient to recover an uncertain commit.
    // Never duplicate the selected text or the author instructions in it.
    let effect = Effect {
        group: ids::new_id()?,
        result: json!({"recordId":id,"createdAt":created}),
        forward: json!({"taskId":id,"documentId":work.document_id,"snapshotSha256":proof}),
        inverse: serde_json::Value::Null,
    };
    command.commit_scoped(tx, &work.document_id, SUBJ, &id, created, effect)?;
    Ok(Saved {
        directory,
        id,
        replayed: false,
    })
}
