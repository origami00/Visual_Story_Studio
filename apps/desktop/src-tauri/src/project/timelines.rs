use super::Project;
use crate::timelines::{self, Graph, Request};

impl Project {
    pub(crate) fn read_timeline_graph(&self) -> Result<Graph, String> {
        self.verify()?;
        timelines::read(&self.db, self.id())
    }

    pub(crate) fn mutate_timeline_graph(&mut self, request: &Request) -> Result<Graph, String> {
        if request.project_id != self.id() {
            return Err("COMMAND_PERMISSION_DENIED".into());
        }
        self.verify()?;
        let graph = timelines::mutate(&mut self.db, &self.binding.actor, request)?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(graph)
    }
}
