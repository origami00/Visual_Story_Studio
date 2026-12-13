use super::Project;
use crate::extensions::{self, Manifest, Preview, RunRequest};

impl Project {
    pub(crate) fn extension_preview(
        &self,
        manifest: &Manifest,
        request: &RunRequest,
    ) -> Result<Preview, String> {
        self.verify()?;
        extensions::preview_saved(&self.db, self.id(), manifest, request)
    }
}
