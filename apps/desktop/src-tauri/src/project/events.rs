use super::Project;
use crate::events::{self, Graph, Request};

impl Project {
    pub(crate) fn event_graph(&self) -> Result<Graph, String> {
        self.verify()?;
        events::read(&self.db, self.id())
    }

    pub(crate) fn edit_event_graph(&mut self, request: &Request) -> Result<Graph, String> {
        self.verify()?;
        let result = events::mutate(&mut self.db, &self.binding.id, &self.binding.actor, request)?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(result)
    }
}
