use super::Project;
use crate::characters::{self, CommitResult, Data, Request};

impl Project {
    pub(crate) fn character_context(
        &self,
        id: &str,
    ) -> Result<characters::context::Context, String> {
        self.verify()?;
        characters::context::load(&self.db, self.id(), id)
    }

    pub(crate) fn character_directory(&self) -> Result<Data, String> {
        self.verify()?;
        characters::load(&self.db, self.id())
    }

    pub(crate) fn character_commit(
        &mut self,
        document_id: &str,
        request: Request,
    ) -> Result<CommitResult, String> {
        self.verify()?;
        let result = characters::commit(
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
