use super::{Manifest, Settings, Summary};
use crate::ids;
use serde::Serialize;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const TOKEN_LIFETIME: Duration = Duration::from_secs(5 * 60);

struct Pending {
    id: String,
    inspected: Instant,
    manifest: Manifest,
}

#[derive(Clone, Default)]
pub(crate) struct SelectionState(Arc<Mutex<Option<Pending>>>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Selection {
    selection: String,
    file_name: String,
    manifest: Manifest,
    manifest_sha256: String,
}

impl SelectionState {
    pub(crate) fn issue(&self, file_name: String, manifest: Manifest) -> Result<Selection, String> {
        let id = ids::new_id()?;
        let manifest_sha256 = manifest.digest()?;
        *self.0.lock().map_err(|_| "EXTENSION_BUSY")? = Some(Pending {
            id: id.clone(),
            inspected: Instant::now(),
            manifest: manifest.clone(),
        });
        Ok(Selection {
            selection: id,
            file_name,
            manifest,
            manifest_sha256,
        })
    }

    pub(crate) fn release(&self, token: &str) -> Result<(), String> {
        let mut pending = self.0.lock().map_err(|_| "EXTENSION_BUSY")?;
        if pending.as_ref().is_some_and(|entry| entry.id == token) {
            pending.take();
        }
        Ok(())
    }

    pub(crate) fn install(
        &self,
        settings: &Settings,
        token: &str,
        manifest_sha256: &str,
        expected_revision: i64,
        command_id: &str,
    ) -> Result<Summary, String> {
        let pending = self.0.lock().map_err(|_| "EXTENSION_BUSY")?;
        let selected = pending
            .as_ref()
            .filter(|entry| entry.id == token && entry.inspected.elapsed() < TOKEN_LIFETIME)
            .ok_or("EXTENSION_SELECTION_EXPIRED")?;
        if selected.manifest.digest()? != manifest_sha256 {
            return Err("EXTENSION_CONFLICT".into());
        }
        settings.install(expected_revision, command_id, selected.manifest.clone())
    }
}
