use super::Project;
use crate::{
    creative_recovery,
    interchange::{self, ExportRequest, Parsed, Rendered},
    save::sql_error,
    screenplay::{self, Snapshot},
};

impl Project {
    pub(crate) fn import_screenplay_file(
        &mut self,
        work: &str,
        title: &str,
        command: &str,
        source: &Parsed,
    ) -> Result<Snapshot, String> {
        self.verify()?;
        screenplay::import(
            &mut self.db,
            &self.binding.id,
            &self.binding.actor,
            work,
            title,
            command,
            source,
        )
    }

    pub(crate) fn render_screenplay_exchange(
        &self,
        request: &ExportRequest,
    ) -> Result<Rendered, String> {
        self.verify()?;
        if self.id() != request.project_id {
            return Err("INTERCHANGE_CHANGED".into());
        }
        let tx = self.db.unchecked_transaction().map_err(sql_error)?;
        let current: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id
             WHERE d.id=?1 AND w.id=?2 AND w.project_id=?3 AND d.revision=?4
             AND d.deleted_at IS NULL AND d.status<>'archived' AND w.deleted_at IS NULL AND w.archived_at IS NULL)",
            rusqlite::params![request.document_id, request.work_id, self.id(), request.revision],
            |row| row.get(0),
        ).map_err(sql_error)?;
        if !current {
            return Err("INTERCHANGE_CHANGED".into());
        }
        let snapshot = screenplay::get(&tx, self.id(), &request.document_id)?;
        if snapshot.work_id != request.work_id || snapshot.revision != request.revision {
            return Err("INTERCHANGE_CHANGED".into());
        }
        let pending = creative_recovery::pending(&tx, self.id(), &self.binding.actor)?;
        if pending
            .iter()
            .any(|draft| draft.target_id == request.document_id)
        {
            return Err("INTERCHANGE_PENDING_DRAFT".into());
        }
        let result = interchange::render(&snapshot, request.format)?;
        tx.commit().map_err(sql_error)?;
        Ok(result)
    }
}
