use super::Project;
use crate::asset_library::{self, Graph, ImportRequest, Preview, Request, Selected};

impl Project {
    pub(crate) fn read_asset_library(&self) -> Result<Graph, String> {
        self.verify()?;
        asset_library::read(&self.db, self.id())
    }

    pub(crate) fn import_asset(
        &mut self,
        request: &ImportRequest,
        source: &Selected,
    ) -> Result<Graph, String> {
        if request.project_id != self.id() {
            return Err("COMMAND_PERMISSION_DENIED".into());
        }
        self.verify()?;
        let result = asset_library::import_selected(
            &mut self.db,
            &self.directory,
            &self.binding.actor,
            request,
            source,
        )?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(result)
    }

    pub(crate) fn mutate_asset_library(&mut self, request: &Request) -> Result<Graph, String> {
        if request.project_id != self.id() {
            return Err("COMMAND_PERMISSION_DENIED".into());
        }
        self.verify()?;
        let pin = std::cell::RefCell::new(None);
        let result =
            asset_library::mutate(&mut self.db, &self.binding.actor, request, |physical| {
                pin.replace(Some(asset_library::pin_file(&self.directory, physical)?));
                Ok(())
            })?;
        self.verify().map_err(|_| "MIGRATION_COMMIT_UNKNOWN")?;
        Ok(result)
    }

    pub(crate) fn preview_asset_image(
        &self,
        asset: &str,
        version: Option<&str>,
    ) -> Result<Preview, String> {
        self.verify()?;
        asset_library::preview(&self.db, &self.directory, self.id(), asset, version)
    }

    pub(crate) fn verify_asset_image(
        &self,
        asset_id: &str,
        version_id: &str,
    ) -> Result<(u32, u32), String> {
        self.verify()?;
        asset_library::verify_image(&self.db, &self.directory, self.id(), asset_id, version_id)
    }
}

impl Project {
    pub(crate) fn asset_recovery_candidates(&self) -> Result<asset_library::RecoveryList, String> {
        self.verify()?;
        asset_library::list_candidates(&self.db, &self.directory, self.id())
    }
    pub(crate) fn select_recoverable_asset(&self, key: &str) -> Result<Selected, String> {
        self.verify()?;
        asset_library::select_candidate(&self.db, &self.directory, self.id(), key)
    }
}
