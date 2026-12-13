use super::Project;
use crate::presentations::{self, Catalog, CommitResult, Request};
impl Project {
    pub(crate) fn story_usage(&self, document: &str) -> Result<Catalog, String> {
        self.verify()?;
        presentations::load(&self.db, self.id(), document)
    }
    pub(crate) fn edit_story_usage(&mut self, request: &Request) -> Result<CommitResult, String> {
        let result =
            presentations::mutate(&self.db, self.id(), &self.binding.actor, request, || {
                self.verify()
            })?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(result)
    }
}
