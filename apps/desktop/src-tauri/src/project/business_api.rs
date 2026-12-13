use super::Project;
use crate::binding::{Binding, PinnedRegistration};
use crate::business_api::{
    self, Approval, Document, Purpose, Rename, RenameReply, batch, chapter_structure, inspect,
};
use serde_json::Value;
use std::path::Path;

impl Project {
    fn pin_cli_registration(&self, profile: &Path) -> Result<PinnedRegistration, String> {
        let registration = self.binding.pin_current(profile)?;
        self.verify()?;
        Ok(registration)
    }

    pub(crate) fn cli_binding(&self, profile: &Path) -> Result<Binding, String> {
        let _registration = self.pin_cli_registration(profile)?;
        Ok(self.binding.clone())
    }

    pub(crate) fn cli_actor(&self) -> &str {
        &self.binding.actor
    }

    pub(crate) fn cli_document(&self, profile: &Path, id: &str) -> Result<Document, String> {
        let _registration = self.pin_cli_registration(profile)?;
        let result = business_api::read_document(&self.db, self.id(), id)?;
        self.verify()?;
        Ok(result)
    }

    pub(crate) fn cli_chapter_structure_preview(
        &self,
        profile: &Path,
        draft: chapter_structure::Draft,
    ) -> Result<chapter_structure::Plan, String> {
        let _registration = self.pin_cli_registration(profile)?;
        let plan = chapter_structure::preview(&self.db, self.id(), draft)?;
        self.verify()?;
        Ok(plan)
    }

    pub(crate) fn cli_chapter_structure_preflight(
        &self,
        profile: &Path,
        purpose: Purpose,
        plan: &chapter_structure::Plan,
    ) -> Result<bool, String> {
        let _registration = self.pin_cli_registration(profile)?;
        let replayed =
            chapter_structure::preflight(&self.db, self.id(), &self.binding.actor, purpose, plan)?;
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
        let _registration = self.pin_cli_registration(profile)?;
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
        let _registration = self.pin_cli_registration(profile)?;
        let result = business_api::documents(&self.db, self.id())?;
        self.verify()?;
        Ok(result)
    }

    pub(crate) fn cli_story_nodes(
        &self,
        profile: &Path,
        work: &str,
        after: Option<&str>,
    ) -> Result<Value, String> {
        let _registration = self.pin_cli_registration(profile)?;
        let result = inspect::list_nodes(&self.db, self.id(), work, after)?;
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
        let _registration = self.pin_cli_registration(profile)?;
        let result = inspect::node(&self.db, self.id(), work, node, document)?;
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
        let _registration = self.pin_cli_registration(profile)?;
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
    ) -> Result<batch::Plan, batch::Failure> {
        let _registration = self.pin_cli_registration(profile)?;
        let result = batch::preview_diagnostic(&self.db, self.id(), draft)?;
        self.verify()?;
        Ok(result)
    }

    pub(crate) fn cli_batch_chapters(
        &self,
        profile: &Path,
        document: &str,
    ) -> Result<Value, String> {
        let _registration = self.pin_cli_registration(profile)?;
        let result = batch::chapter_targets(&self.db, self.id(), document)?;
        self.verify()?;
        Ok(result)
    }

    pub(crate) fn cli_batch_intent(
        &self,
        profile: &Path,
        purpose: Purpose,
        selection: &batch::Selection,
    ) -> Result<batch::Intent, batch::Failure> {
        let _registration = self.pin_cli_registration(profile)?;
        let intent = batch::intent(&self.db, self.id(), &self.binding.actor, purpose, selection)?;
        self.verify()?;
        Ok(intent)
    }

    pub(crate) fn cli_batch_operate(
        &mut self,
        profile: &Path,
        lease: &str,
        purpose: Purpose,
        approval: batch::Approval,
    ) -> Result<Value, batch::Failure> {
        let _registration = self.pin_cli_registration(profile)?;
        let result = batch::operate_diagnostic(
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

    pub(crate) fn cli_batch_review(
        &self,
        profile: &Path,
        selection: &batch::Selection,
    ) -> Result<Value, batch::Failure> {
        let _registration = self.pin_cli_registration(profile)?;
        let result = batch::revert::review(&self.db, self.id(), &self.binding.actor, selection)?;
        self.verify()?;
        Ok(result)
    }

    pub(crate) fn cli_revert_intent(
        &self,
        profile: &Path,
        purpose: Purpose,
        request: batch::revert::Request,
    ) -> Result<batch::revert::Intent, batch::Failure> {
        let _registration = self.pin_cli_registration(profile)?;
        let result =
            batch::revert::intent(&self.db, self.id(), &self.binding.actor, purpose, request)?;
        self.verify()?;
        Ok(result)
    }

    pub(crate) fn cli_revert_operate(
        &mut self,
        profile: &Path,
        lease: &str,
        purpose: Purpose,
        approval: batch::revert::Approval,
    ) -> Result<Value, batch::Failure> {
        let _registration = self.pin_cli_registration(profile)?;
        let result = batch::revert::operate(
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
