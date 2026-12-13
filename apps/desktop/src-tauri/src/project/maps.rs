use super::Project;
use crate::maps::{self, Data, Marker, PreviewRequest, Request, ResultData};

impl Project {
    pub(crate) fn image_map_directory(&self) -> Result<Data, String> {
        self.verify()?;
        maps::load(&self.db, self.id())
    }
    pub(crate) fn image_map_preview(&self, request: PreviewRequest) -> Result<Vec<Marker>, String> {
        self.verify()?;
        let (asset, version) = request.image_version();
        self.verify_asset_image(asset, version)?;
        maps::preview(&self.db, self.id(), request)
    }
    pub(crate) fn image_map_commit(
        &mut self,
        document_id: &str,
        request: Request,
    ) -> Result<ResultData, String> {
        self.verify()?;
        let evidence = request.image_version().map_or(Ok(()), |(asset, version)| {
            self.verify_asset_image(asset, version).map(|_| ())
        });
        let data = maps::commit(
            &mut self.db,
            &self.binding.id,
            &self.binding.actor,
            document_id,
            request,
            evidence,
        )?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(data)
    }
}
