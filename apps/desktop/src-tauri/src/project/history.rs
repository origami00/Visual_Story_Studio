//! Operations are reachable only on an active Project. Never accept a path,
//! environment or actor from a renderer.
use super::Project;
use crate::{
    chapters::ChapterResult,
    checkpoints,
    history::{self, HistoryRow, Named, ResolveDraft, Restore},
    manuscripts::Work,
    save::{self, Edit},
    structure_undo::{self, Candidate},
};
use rusqlite::Connection;

impl Project {
    pub(crate) fn writing_activity(
        &self,
        query: crate::writing_activity::ActivityQuery,
    ) -> Result<crate::writing_activity::ActivityReport, String> {
        self.verify()?;
        query.validate(self.id())?;
        let tx = self.db.unchecked_transaction().map_err(save::sql_error)?;
        let work = crate::manuscripts::get(&tx, self.id(), &query.document_id)?;
        if work.id != query.work_id || work.revision != query.expected_revision {
            return Err("REVISION_CONFLICT".into());
        }
        let operations =
            crate::history::events::activity(&tx, self.id(), &self.binding.actor, &work, &query)?;
        self.verify()?;
        tx.commit().map_err(save::sql_error)?;
        Ok(crate::writing_activity::ActivityReport {
            schema: 1,
            session_complete: query.session_start_revision.is_some(),
            day_complete: true,
            query,
            operations,
        })
    }

    pub(crate) fn star_version(
        &mut self,
        request: history::stars::StarRequest,
    ) -> Result<(), String> {
        self.mutate(|db, project, actor| history::stars::toggle(db, project, actor, request))
    }
    fn mutate<T>(
        &mut self,
        body: impl FnOnce(&mut Connection, &str, &str) -> Result<T, String>,
    ) -> Result<T, String> {
        self.verify()?;
        let updated = body(&mut self.db, &self.binding.id, &self.binding.actor)?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(updated)
    }
    pub(crate) fn history_list(&self, doc: &str, chapter: &str) -> Result<Vec<HistoryRow>, String> {
        self.verify()?;
        history::list(&self.db, self.id(), doc, chapter)
    }
    pub(crate) fn history_preview(
        &self,
        doc: &str,
        chapter: &str,
        id: &str,
    ) -> Result<String, String> {
        self.verify()?;
        history::preview(&self.db, self.id(), &self.binding.actor, doc, chapter, id)
    }
    pub(crate) fn name_version(
        &mut self,
        doc: &str,
        chapter: &str,
        expected: i64,
        name: &str,
        note: &str,
        command: &str,
    ) -> Result<String, String> {
        self.mutate(|db, project, actor| {
            history::name_version(
                db,
                project,
                actor,
                Named {
                    document: doc,
                    chapter,
                    expected,
                    name,
                    note,
                    command,
                },
            )
        })
    }
    pub(crate) fn restore_version(
        &mut self,
        doc: &str,
        chapter: &str,
        expected: i64,
        id: &str,
        preview: &str,
        command: &str,
    ) -> Result<Work, String> {
        self.mutate(|db, project, actor| {
            history::restore_version(
                db,
                project,
                actor,
                Restore {
                    document: doc,
                    chapter,
                    expected,
                    id,
                    preview,
                    command,
                },
            )
        })
    }
    pub(crate) fn stage_checkpoint(&mut self, edit: Edit<'_>) -> Result<(), String> {
        self.mutate(|db, project, actor| checkpoints::stage(db, project, actor, edit))
    }
    pub(crate) fn resolve_draft(&mut self, request: &ResolveDraft) -> Result<Work, String> {
        self.mutate(|db, project, actor| history::resolve_draft(db, project, actor, request))
    }
    pub(crate) fn undo_candidate(&self, doc: &str) -> Result<Option<Candidate>, String> {
        self.verify()?;
        let tx = self.db.unchecked_transaction().map_err(save::sql_error)?;
        let work = crate::manuscripts::get(&tx, self.id(), doc)?;
        let candidate = structure_undo::candidate(&tx, self.id(), &work)?;
        tx.commit().map_err(save::sql_error)?;
        Ok(candidate)
    }
    pub(crate) fn undo_structure(
        &mut self,
        doc: &str,
        expected: i64,
        operation_id: &str,
        command: &str,
    ) -> Result<ChapterResult, String> {
        self.mutate(|db, project, actor| {
            structure_undo::apply(db, project, actor, doc, expected, operation_id, command)
        })
    }
}
