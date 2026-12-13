use super::Project;
use crate::boards::{self, Graph, Request};
impl Project {
    pub(crate) fn visual_boards(
        &self,
        work: &str,
        reference_board: Option<&str>,
    ) -> Result<Graph, String> {
        self.verify()?;
        boards::read(&self.db, self.id(), work, reference_board)
    }
    #[cfg(windows)]
    pub(crate) fn board_handoff(
        &self,
        request: &boards::handoff::Request,
    ) -> Result<boards::handoff::Rendered, String> {
        self.verify()?;
        let rendered =
            boards::handoff::render(&self.db, self.id(), request, |tx, asset, version| {
                crate::asset_library::preview_handoff(
                    tx,
                    &self.directory,
                    self.id(),
                    asset,
                    version,
                )
            })?;
        self.verify()?;
        Ok(rendered)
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
