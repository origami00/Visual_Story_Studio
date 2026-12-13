use super::Project;
use crate::{
    checkpoints, ids,
    manuscripts::{self, Work},
    save::{self, Command, Effect},
};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const NOT_FOUND: &str = "当前项目中找不到这部作品。";
const CONFLICT: &str = "WORK_UPDATED_CONFLICT";
const SELECT: &str = "
    SELECT w.id, w.name, w.work_type, w.updated_at, w.archived_at,
           (SELECT CASE WHEN count(*)=1 THEN min(d.id) END
            FROM documents d WHERE d.work_id=w.id AND d.deleted_at IS NULL
            AND d.document_type IN ('notes','novel') AND d.format='prose' AND d.editor_type='novel' AND d.assembly_mode='custom'),
           w.description
    FROM works w JOIN projects p ON p.id=w.project_id
    WHERE w.project_id=?1 AND p.deleted_at IS NULL AND w.deleted_at IS NULL";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WorkSummary {
    pub id: String,
    pub document_id: Option<String>,
    pub title: String,
    pub description: String,
    pub work_type: String,
    pub archived: bool,
    pub archived_at: Option<i64>,
    pub updated_at: i64,
    pub chapter_count: Option<usize>,
    pub character_count: Option<usize>,
}

fn row_summary(row: &Row<'_>) -> rusqlite::Result<WorkSummary> {
    let archived_at: Option<i64> = row.get(4)?;
    Ok(WorkSummary {
        id: row.get(0)?,
        document_id: row.get(5)?,
        title: row.get(1)?,
        description: row.get(6)?,
        work_type: row.get(2)?,
        archived: archived_at.is_some(),
        archived_at,
        updated_at: row.get(3)?,
        chapter_count: None,
        character_count: None,
    })
}

impl WorkSummary {
    fn read_work(&self, db: &Connection, project: &str) -> Result<Work, String> {
        let document = self
            .document_id
            .as_deref()
            .ok_or("这部作品没有可由当前编辑器完整读取的正文。")?;
        let work = manuscripts::get_including_archived(db, project, document)?;
        if work.id != self.id {
            return Err(NOT_FOUND.into());
        }
        Ok(work)
    }

    fn with_counts(mut self, db: &Connection, project: &str) -> Self {
        if let Ok(work) = self.read_work(db, project) {
            self.count(&work);
        } else {
            self.document_id = None;
        }
        self
    }

    fn count(&mut self, work: &Work) {
        let (chapters, characters) = work
            .chapters
            .iter()
            .filter(|chapter| !chapter.archived)
            .fold((0, 0), |(chapters, characters), chapter| {
                (chapters + 1, characters + chapter.text.chars().count())
            });
        self.chapter_count = Some(chapters);
        self.character_count = Some(characters);
    }
}

fn summary(db: &Connection, project: &str, work_id: &str) -> Result<WorkSummary, String> {
    db.query_row(
        &format!("{SELECT} AND w.id=?2"),
        params![project, work_id],
        row_summary,
    )
    .optional()
    .map_err(save::sql_error)?
    .ok_or_else(|| NOT_FOUND.into())
}

fn list(db: &Connection, project: &str, query: &str) -> Result<Vec<WorkSummary>, String> {
    let mut stmt = db
        .prepare_cached(&format!(
            "{SELECT}
             AND (instr(lower(w.name),lower(?2))>0 OR instr(lower(w.description),lower(?2))>0)
             ORDER BY (w.archived_at IS NOT NULL),w.updated_at DESC,w.created_at DESC,w.id"
        ))
        .map_err(save::sql_error)?;
    let rows = stmt
        .query_map(params![project, query.trim()], row_summary)
        .map_err(save::sql_error)?;
    rows.map(|row| {
        row.map(|summary| summary.with_counts(db, project))
            .map_err(save::sql_error)
    })
    .collect()
}

#[derive(Clone, Copy)]
enum Change<'a> {
    Edit { name: &'a str, description: &'a str },
    Archive(bool),
}

impl Change<'_> {
    fn command_type(self) -> &'static str {
        match self {
            Self::Edit { .. } => "work.rename",
            Self::Archive(true) => "work.archive",
            Self::Archive(false) => "work.restore",
        }
    }

    fn payload(self, id: &str, expected: i64) -> Value {
        let mut payload = json!({"work_id": id, "expected_updated_at": expected});
        match self {
            Self::Edit { name, description } => {
                payload["name"] = json!(name);
                payload["description"] = json!(description);
            }
            Self::Archive(archived) => payload["archived"] = json!(archived),
        }
        payload
    }

    fn apply<'a>(&'a self, work: &'a WorkSummary, now: i64) -> (&'a str, &'a str, Option<i64>) {
        match self {
            Self::Edit { name, description } => (name, description, work.archived_at),
            Self::Archive(true) => (&work.title, &work.description, Some(now)),
            Self::Archive(false) => (&work.title, &work.description, None),
        }
    }
}

fn require_unique_name(
    db: &Connection,
    project: &str,
    id: &str,
    title: &str,
) -> Result<(), String> {
    let duplicate = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM works WHERE project_id=?1 AND id<>?2
                AND deleted_at IS NULL AND archived_at IS NULL
                AND trim(name)=?3 COLLATE NOCASE)",
            params![project, id, title],
            |row| row.get::<_, bool>(0),
        )
        .map_err(save::sql_error)?;
    if duplicate {
        return Err("已有同名的在写作品，请更换作品名。".into());
    }
    Ok(())
}

impl Project {
    pub(crate) fn list_works(&self, query: &str) -> Result<Vec<WorkSummary>, String> {
        self.verify()?;
        let tx = self.db.unchecked_transaction().map_err(save::sql_error)?;
        let results = list(&tx, self.id(), query)?;
        tx.commit().map_err(save::sql_error)?;
        Ok(results)
    }

    pub(crate) fn update_work(
        &mut self,
        work_id: &str,
        expected_updated_at: i64,
        name: &str,
        description: &str,
        command_id: &str,
    ) -> Result<WorkSummary, String> {
        let name = name.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err("请输入有效的作品名称。".into());
        }
        if name.chars().count() > 100 {
            return Err("作品名最多 100 个字符。".into());
        }
        if description.chars().count() > 2000 {
            return Err("作品介绍最多 2000 个字符。".into());
        }
        if description
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\r' | '\n' | '\t'))
        {
            return Err("作品介绍包含无法保存的控制字符。".into());
        }
        self.change_work(
            work_id,
            expected_updated_at,
            Change::Edit { name, description },
            command_id,
        )
    }

    pub(crate) fn set_work_archived(
        &mut self,
        work_id: &str,
        expected_updated_at: i64,
        archived: bool,
        command_id: &str,
    ) -> Result<WorkSummary, String> {
        self.change_work(
            work_id,
            expected_updated_at,
            Change::Archive(archived),
            command_id,
        )
    }

    fn change_work(
        &mut self,
        work_id: &str,
        expected_updated_at: i64,
        change: Change<'_>,
        command_id: &str,
    ) -> Result<WorkSummary, String> {
        if !ids::valid_id(work_id) {
            return Err(NOT_FOUND.into());
        }
        self.verify()?;
        let project = &self.binding.id;
        let actor = &self.binding.actor;
        let command = Command::new(
            project,
            actor,
            command_id,
            change.command_type(),
            change.payload(work_id, expected_updated_at),
        )?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(save::sql_error)?;
        let current = summary(&tx, project, work_id)?;
        if let Some(reply) = command.replay(&tx)? {
            if reply["work_id"].as_str() != Some(work_id) {
                return Err("HISTORY_INVALID".into());
            }
            let current = current.with_counts(&tx, project);
            tx.commit().map_err(save::sql_error)?;
            return Ok(current);
        }
        if current.updated_at != expected_updated_at {
            return Err(CONFLICT.into());
        }
        if matches!(change, Change::Archive(archived) if archived == current.archived) {
            return Err(CONFLICT.into());
        }
        let work = current.read_work(&tx, project)?;
        if matches!(change, Change::Archive(true))
            && (!checkpoints::pending(&tx, project, actor, &work)?.is_empty()
                || crate::creative_recovery::has_work_drafts(&tx, project, work_id)?)
        {
            return Err("请先处理这部作品待恢复的草稿，再归档。".into());
        }
        let now = ids::now_ms().max(current.updated_at.checked_add(1).ok_or(CONFLICT)?);
        let (title, description, archived_at) = change.apply(&current, now);
        if archived_at.is_none() {
            require_unique_name(&tx, project, work_id, title)?;
        }
        save::require_one(tx.execute(
            "UPDATE works SET name=?1,description=?2,archived_at=?3,updated_at=?4,revision=revision+1
             WHERE id=?5 AND project_id=?6 AND updated_at=?7 AND deleted_at IS NULL
               AND revision<?8",
            params![
                title, description, archived_at, now, work_id, project,
                expected_updated_at, serde_jcs::MAX_SAFE_INTEGER as i64,
            ],
        ))?;
        if current.archived_at.is_some() != archived_at.is_some() {
            crate::events::work_visibility_changed(&tx, project, work_id)?;
        }
        let mut updated = summary(&tx, project, work_id)?;
        updated.count(&work);
        command.commit(
            tx,
            &work,
            now,
            Effect {
                group: ids::new_id()?,
                result: json!({"work_id": work_id}),
                forward: json!({"name": title, "description": description, "archived_at": archived_at}),
                inverse: json!({
                    "name": current.title,
                    "description": current.description,
                    "archived_at": current.archived_at,
                }),
            },
        )?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(updated)
    }
}

#[cfg(all(test, windows))]
mod tests;

#[cfg(test)]
pub(crate) fn test_list(
    db: &Connection,
    project: &str,
    query: &str,
) -> Result<Vec<WorkSummary>, String> {
    list(db, project, query)
}
