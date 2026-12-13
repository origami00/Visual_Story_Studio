use super::Project;
use crate::screenplay::node::lifecycle::{self, Catalog, Outcome, Request};
impl Project {
    pub(crate) fn node_screenplays(&self, work: &str) -> Result<Catalog, String> {
        self.verify()?;
        let result = lifecycle::list(&self.db, self.id(), work)?;
        self.verify()?;
        Ok(result)
    }
    pub(crate) fn node_screenplay_lifecycle(
        &mut self,
        request: &Request,
    ) -> Result<Outcome, String> {
        self.verify()?;
        let result =
            lifecycle::mutate(&mut self.db, &self.binding.id, &self.binding.actor, request)?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(result)
    }
}
