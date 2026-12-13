use super::Project;
use crate::work_relations::{self, Directory, Request, Saved};

impl Project {
    pub(crate) fn work_relations(&self, document: &str) -> Result<Directory, String> {
        self.verify()?;
        work_relations::load(&self.db, self.id(), document)
    }
    pub(crate) fn edit_work_relation(&mut self, request: &Request) -> Result<Saved, String> {
        self.verify()?;
        let saved =
            work_relations::commit(&mut self.db, &self.binding.id, &self.binding.actor, request)?;
        self.verify()
            .map_err(|_| "MIGRATION_COMMIT_UNKNOWN".to_owned())?;
        Ok(saved)
    }
}
