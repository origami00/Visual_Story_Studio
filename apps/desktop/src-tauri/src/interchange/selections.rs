use super::{ExportPreview, ExportRequest, ImportPreview, Parsed, Rendered};
use crate::ids;
use serde::Deserialize;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const EXPIRED: &str = "INTERCHANGE_PREVIEW_EXPIRED";
const BUSY: &str = "INTERCHANGE_BUSY";
const LIFETIME: Duration = Duration::from_secs(10 * 60);

struct ImportGrant {
    token: String,
    project_id: String,
    expires: Instant,
    source: Parsed,
}

struct ExportGrant {
    token: String,
    expires: Instant,
    request: ExportRequest,
    digest: String,
    finished: Option<String>,
}

#[derive(Default)]
struct Grants {
    import: Option<ImportGrant>,
    export: Option<ExportGrant>,
}

#[derive(Default, Clone)]
pub(crate) struct ExchangeSelections(Arc<Mutex<Grants>>);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ImportRequest {
    pub project_id: String,
    pub work_id: String,
    pub token: String,
    pub source_sha256: String,
    pub title: String,
    pub command_id: String,
}

impl Grants {
    fn export(&mut self, project_id: &str, token: &str) -> Result<&mut ExportGrant, String> {
        self.export
            .as_mut()
            .filter(|grant| {
                grant.token == token
                    && grant.request.project_id == project_id
                    && Instant::now() < grant.expires
            })
            .ok_or_else(|| EXPIRED.into())
    }
}

impl ExchangeSelections {
    pub(crate) fn issue_import(
        &self,
        project_id: String,
        source: Parsed,
    ) -> Result<ImportPreview, String> {
        let token = ids::new_id()?;
        let preview = source.preview(token.clone());
        self.0.lock().map_err(|_| BUSY)?.import = Some(ImportGrant {
            token,
            project_id,
            expires: Instant::now() + LIFETIME,
            source,
        });
        Ok(preview)
    }

    pub(crate) fn import<T>(
        &self,
        request: &ImportRequest,
        commit: impl FnOnce(&Parsed) -> Result<T, String>,
    ) -> Result<T, String> {
        let grants = self.0.lock().map_err(|_| BUSY)?;
        let grant = grants
            .import
            .as_ref()
            .filter(|entry| {
                entry.token == request.token
                    && entry.project_id == request.project_id
                    && Instant::now() < entry.expires
            })
            .ok_or(EXPIRED)?;
        if grant.source.source.sha256 != request.source_sha256 {
            return Err("INTERCHANGE_CHANGED".into());
        }
        commit(&grant.source)
    }

    pub(crate) fn issue_export(
        &self,
        request: ExportRequest,
        rendered: &Rendered,
    ) -> Result<ExportPreview, String> {
        let token = ids::new_id()?;
        let preview = rendered.preview(token.clone());
        self.0.lock().map_err(|_| BUSY)?.export = Some(ExportGrant {
            token,
            expires: Instant::now() + LIFETIME,
            request,
            digest: preview.source_sha256.clone(),
            finished: None,
        });
        Ok(preview)
    }

    pub(crate) fn finished_export(
        &self,
        project: &str,
        token: &str,
    ) -> Result<Option<String>, String> {
        let mut grants = self.0.lock().map_err(|_| BUSY)?;
        Ok(grants.export(project, token)?.finished.clone())
    }

    pub(crate) fn publish(
        &self,
        project: &str,
        token: &str,
        write: impl FnOnce(&ExportRequest, &str) -> Result<String, String>,
    ) -> Result<String, String> {
        let mut grants = self.0.lock().map_err(|_| BUSY)?;
        let plan = grants.export(project, token)?;
        if let Some(finished) = &plan.finished {
            return Ok(finished.clone());
        }
        let path = write(&plan.request, &plan.digest)?;
        plan.finished = Some(path.clone());
        Ok(path)
    }

    pub(crate) fn release(&self, token: &str) -> Result<(), String> {
        let mut grants = self.0.lock().map_err(|_| BUSY)?;
        if grants
            .import
            .as_ref()
            .is_some_and(|grant| grant.token == token)
        {
            grants.import = None;
        }
        if grants
            .export
            .as_ref()
            .is_some_and(|grant| grant.token == token)
        {
            grants.export = None;
        }
        Ok(())
    }
}
