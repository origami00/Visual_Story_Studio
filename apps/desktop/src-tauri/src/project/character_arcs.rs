use super::Project;
use crate::character_arcs::{self, Graph, Request};

impl Project {
    pub(crate) fn read_character_arcs(&self, work_id: &str) -> Result<Graph, String> {
        self.verify()?;
        character_arcs::read(&self.db, self.id(), work_id)
    }

    pub(crate) fn mutate_character_arcs(&mut self, request: &Request) -> Result<Graph, String> {
        if request.project_id != self.id() {
            return Err("COMMAND_PERMISSION_DENIED".into());
        }
        self.verify()?;
        let graph = character_arcs::mutate(&mut self.db, &self.binding.actor, request)?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(graph)
    }
}
