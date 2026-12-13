use super::Project;
use crate::{
    interchange::{self, ExportRequest, Parsed, Rendered},
    screenplay::{self, Snapshot},
};

impl Project {
    pub(crate) fn import_screenplay_file(
        &mut self,
        work: &str,
        title: &str,
        command: &str,
        source: &Parsed,
    ) -> Result<Snapshot, String> {
        self.verify()?;
        screenplay::import(
            &mut self.db,
            &self.binding.id,
            &self.binding.actor,
            work,
            title,
            command,
            source,
        )
    }

    pub(crate) fn render_screenplay_exchange(
        &self,
        request: &ExportRequest,
    ) -> Result<Rendered, String> {
        self.verify()?;
        interchange::render_saved(&self.db, self.id(), &self.binding.actor, request)
    }
}
