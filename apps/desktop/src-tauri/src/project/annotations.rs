use super::Project;
use crate::annotations::{self, Annotation, ChangeRequest, Scope, Version};
impl Project {
    pub(crate) fn list_annotations(&self, scope: Scope) -> Result<Vec<Annotation>, String> {
        self.verify()?;
        let result = annotations::list(&self.db, self.id(), &self.binding.actor, &scope)?;
        self.verify()?;
        Ok(result)
    }
    pub(crate) fn change_annotation(&mut self, request: ChangeRequest) -> Result<Version, String> {
        self.verify()?;
        let result =
            annotations::change(&mut self.db, &self.binding.id, &self.binding.actor, request)?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(result)
    }
}
