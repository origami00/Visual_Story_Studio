use super::Project;
use crate::shots::{self, Graph, Request};
impl Project {
    pub(crate) fn shot_list(&self, work: &str) -> Result<Graph, String> {
        self.verify()?;
        shots::read(&self.db, self.id(), work)
    }
    #[cfg(windows)]
    pub(crate) fn edit_exchange(
        &self,
        request: &shots::exchange::Request,
    ) -> Result<shots::exchange::Rendered, String> {
        self.verify()?;
        let rendered = shots::exchange::render(&self.db, self.id(), request, |physical, full| {
            crate::asset_library::inspect_edit_media(&self.directory, physical, full)
        })?;
        self.verify()?;
        Ok(rendered)
    }

    #[cfg(windows)]
    pub(crate) fn edit_shot_list(&mut self, r: &Request) -> Result<Graph, String> {
        self.verify()?;
        let graph = shots::mutate(
            &mut self.db,
            &self.binding.id,
            &self.binding.actor,
            r,
            |tx, asset, version| {
                crate::asset_library::pin_version(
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
