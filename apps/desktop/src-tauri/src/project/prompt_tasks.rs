use super::Project;
use crate::prompt_tasks::{self, Directory, Request, Saved};

impl Project {
    pub(crate) fn prompt_tasks(&self, document: &str) -> Result<Directory, String> {
        self.verify()?;
        prompt_tasks::load(&self.db, self.id(), document)
    }
    pub(crate) fn create_prompt_task(&mut self, request: &Request) -> Result<Saved, String> {
        self.verify()?;
        let saved =
            prompt_tasks::commit(&mut self.db, &self.binding.id, &self.binding.actor, request)?;
        self.verify()
            .map_err(|_| "MIGRATION_COMMIT_UNKNOWN".to_owned())?;
        Ok(saved)
    }
}
