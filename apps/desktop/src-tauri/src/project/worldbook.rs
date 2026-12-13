use super::Project;
use crate::worldbook::{self, CommitResult, Data, Request};

impl Project {
    pub(crate) fn worldbook_directory(&self) -> Result<Data, String> {
        self.verify()?;
        worldbook::load(&self.db, self.id())
    }

    pub(crate) fn worldbook_trace(
        &self,
        document: &str,
        kind: worldbook::trace::Kind,
        id: Option<&str>,
    ) -> Result<worldbook::trace::Trace, String> {
        self.verify()?;
        worldbook::trace::load(&self.db, self.id(), &self.binding.actor, document, kind, id)
    }

    pub(crate) fn worldbook_commit(
        &mut self,
        document_id: &str,
        request: Request,
    ) -> Result<CommitResult, String> {
        self.verify()?;
        let result = worldbook::commit(
            &mut self.db,
            &self.binding.id,
            &self.binding.actor,
            document_id,
            request,
        )?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(result)
    }
}
