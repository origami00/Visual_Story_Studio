use super::Project;
use crate::project_workspaces::{self, Directory, Request, Saved};

impl Project {
    pub(crate) fn project_workspaces(&self, document: &str) -> Result<Directory, String> {
        self.verify()?;
        project_workspaces::load(&self.db, self.id(), document)
    }
    pub(crate) fn edit_project_workspace(&mut self, request: &Request) -> Result<Saved, String> {
        self.verify()?;
        let saved = project_workspaces::commit(
            &mut self.db,
            &self.binding.id,
            &self.binding.actor,
            request,
        )?;
        self.verify()
            .map_err(|_| "MIGRATION_COMMIT_UNKNOWN".to_owned())?;
        Ok(saved)
    }
}
