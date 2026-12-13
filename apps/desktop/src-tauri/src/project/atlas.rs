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
        let evidence =
            atlas::image_for_new_atlas(&self.db, self.id(), &request).and_then(|frame| {
                if let Some((id, version)) = &frame {
                    self.verify_asset_image(id, version)?;
                }
                Ok(frame)
            });
        let result = atlas::commit(
            &mut self.db,
            &self.binding.id,
            &self.binding.actor,
            document_id,
            request,
            evidence,
        )?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(result)
    }
}
