use super::Project;
use crate::atlas::{self, Data, Generation, GenerationRequest, Request, Response};

impl Project {
    pub(crate) fn atlas_directory(&self) -> Result<Data, String> {
        self.verify()?;
        atlas::load(&self.db, self.id())
    }
    pub(crate) fn atlas_generate_preview(
        &self,
        request: GenerationRequest,
    ) -> Result<Generation, String> {
        self.verify()?;
        atlas::preview(&self.db, self.id(), request)
    }
    pub(crate) fn atlas_commit(
        &mut self,
        document_id: &str,
        request: Request,
    ) -> Result<Response, String> {
        self.verify()?;
        let result = atlas::commit(
            &mut self.db,
            &self.binding.id,
            &self.binding.actor,
            document_id,
            request,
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
        Ok(result)
    }
}
