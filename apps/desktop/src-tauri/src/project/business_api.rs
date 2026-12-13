use super::Project;
use crate::business_api::{self, Approval, Document, Purpose, Rename, RenameReply};
use std::path::Path;

impl Project {
    pub(crate) fn cli_actor(&self) -> &str {
        &self.binding.actor
    }

    pub(crate) fn cli_document(&self, profile: &Path, id: &str) -> Result<Document, String> {
        self.authorize(profile)?;
        self.verify()?;
        let result = business_api::read_document(&self.db, self.id(), id)?;
        self.authorize(profile)?;
        Ok(result)
    }

    pub(crate) fn cli_documents(&self, profile: &Path) -> Result<Vec<Document>, String> {
        self.authorize(profile)?;
        self.verify()?;
        let result = business_api::documents(&self.db, self.id())?;
        self.authorize(profile)?;
        Ok(result)
    }

    pub(crate) fn cli_rename(
        &mut self,
        profile: &Path,
        lease: &str,
        purpose: Purpose,
        request: &Rename,
        approval: Approval,
    ) -> Result<Option<RenameReply>, String> {
        self.authorize(profile)?;
        self.verify()?;
        let result = business_api::operate(
            &mut self.db,
            &self.binding.id,
            lease,
            &self.binding.actor,
            purpose,
            request,
            approval,
        )?;
        self.authorize(profile)
            .and_then(|()| self.verify())
            .map_err(|_| {
                if purpose == Purpose::Execute {
                    "MIGRATION_COMMIT_UNKNOWN"
                } else {
                    "COMMAND_PERMISSION_DENIED"
                }
            })?;
        Ok(result)
    }
}
