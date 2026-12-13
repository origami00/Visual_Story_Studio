use super::Project;
use crate::business_api::{
    self, Approval, Document, Purpose, Rename, RenameReply, batch, chapter_structure, inspect,
};
use serde_json::Value;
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

    pub(crate) fn cli_chapter_structure_preview(
        &self,
        profile: &Path,
        draft: chapter_structure::Draft,
    ) -> Result<chapter_structure::Plan, String> {
        self.authorize(profile)?;
        self.verify()?;
        let plan = chapter_structure::preview(&self.db, self.id(), draft)?;
        self.authorize(profile)?;
        self.verify()?;
        Ok(plan)
    }

    pub(crate) fn cli_chapter_structure_preflight(
        &self,
        profile: &Path,
        purpose: Purpose,
        plan: &chapter_structure::Plan,
    ) -> Result<bool, String> {
        self.authorize(profile)?;
        self.verify()?;
        let replayed =
            chapter_structure::preflight(&self.db, self.id(), &self.binding.actor, purpose, plan)?;
        self.authorize(profile)?;
        self.verify()?;
        Ok(replayed)
    }

    pub(crate) fn cli_chapter_structure_operate(
        &mut self,
        profile: &Path,
        lease: &str,
        purpose: Purpose,
        approval: chapter_structure::Approval,
    ) -> Result<Value, String> {
        self.authorize(profile)?;
        self.verify()?;
        let response = chapter_structure::operate(
            &mut self.db,
            &self.binding.id,
            lease,
            &self.binding.actor,
            purpose,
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
        Ok(response)
    }

    pub(crate) fn cli_documents(&self, profile: &Path) -> Result<Vec<Document>, String> {
        self.authorize(profile)?;
        self.verify()?;
        let result = business_api::documents(&self.db, self.id())?;
        self.authorize(profile)?;
        Ok(result)
    }

    pub(crate) fn cli_story_nodes(
        &self,
        profile: &Path,
        work: &str,
        after: Option<&str>,
    ) -> Result<Value, String> {
        self.authorize(profile)?;
        self.verify()?;
        let result = inspect::list_nodes(&self.db, self.id(), work, after)?;
        self.authorize(profile)?;
        self.verify()?;
        Ok(result)
    }

    pub(crate) fn cli_story_node(
        &self,
        profile: &Path,
        work: &str,
        node: &str,
        document: Option<&str>,
    ) -> Result<Value, String> {
        self.authorize(profile)?;
        self.verify()?;
        let result = inspect::node(&self.db, self.id(), work, node, document)?;
        self.authorize(profile)?;
        self.verify()?;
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

    pub(crate) fn cli_batch_preview(
        &self,
        profile: &Path,
        draft: batch::Draft,
    ) -> Result<batch::Plan, String> {
        self.authorize(profile)?;
        self.verify()?;
        let result = batch::preview(&self.db, self.id(), draft)?;
        self.authorize(profile)?;
        self.verify()?;
        Ok(result)
    }

    pub(crate) fn cli_batch_chapters(
        &self,
        profile: &Path,
        document: &str,
    ) -> Result<Value, String> {
        self.authorize(profile)?;
        self.verify()?;
        let result = batch::chapter_targets(&self.db, self.id(), document)?;
        self.authorize(profile)?;
        self.verify()?;
        Ok(result)
    }

    #[cfg(windows)]
    pub(crate) fn cli_batch_target(
        &self,
        profile: &Path,
        document: &str,
        chapter: &str,
    ) -> Result<(Document, String), String> {
        self.authorize(profile)?;
        self.verify()?;
        let target = batch::consent_target(&self.db, self.id(), document, chapter)?;
        self.authorize(profile)?;
        self.verify()?;
        Ok(target)
    }

    pub(crate) fn cli_batch_operate(
        &mut self,
        profile: &Path,
        lease: &str,
        purpose: Purpose,
        approval: batch::Approval,
    ) -> Result<Value, String> {
        self.authorize(profile)?;
        self.verify()?;
        let result = batch::operate(
            &mut self.db,
            &self.binding.id,
            lease,
            &self.binding.actor,
            purpose,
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
