use super::Project;
use crate::boards::{self, Graph, Request};
impl Project {
    pub(crate) fn visual_boards(&self, work: &str) -> Result<Graph, String> {
        self.verify()?;
        boards::read(&self.db, self.id(), work)
    }
    #[cfg(windows)]
    pub(crate) fn save_visual_board(&mut self, r: &Request) -> Result<Graph, String> {
        self.verify()?;
        let graph = boards::save(
            &mut self.db,
            &self.binding.id,
            &self.binding.actor,
            r,
            |tx, asset, version| {
                crate::asset_library::pin_image(
                    tx,
                    &self.directory,
                    &self.binding.id,
                    asset,
                    version,
                )
            },
        )?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(graph)
    }
}
