use super::*;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
const STALE: &str = "LAYOUT_EXCHANGE_STALE";
struct Grant {
    token: String,
    expires: Instant,
    checked: Checked,
    finished: Option<String>,
}
#[derive(Default)]
struct State {
    import: Option<Grant>,
    export: Option<Grant>,
}
#[derive(Clone, Default)]
pub(crate) struct Selections(Arc<Mutex<State>>);
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Preview {
    pub token: String,
    pub sha256: String,
    pub bytes: usize,
    pub template: Template,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Confirm {
    pub token: String,
    pub expected_sha256: String,
    pub confirmed: bool,
}
impl Grant {
    fn checked(&self, request: &Confirm) -> Result<&Checked, String> {
        if self.token != request.token
            || Instant::now() >= self.expires
            || self.checked.sha256 != request.expected_sha256
        {
            return Err(STALE.into());
        }
        if !request.confirmed {
            return Err("LAYOUT_EXCHANGE_CONFIRMATION".into());
        }
        Ok(&self.checked)
    }
}
impl Selections {
    pub fn clear_import(&self) -> Result<(), String> {
        self.0.lock().map_err(|_| STALE)?.import = None;
        Ok(())
    }
    fn issue(&self, checked: Checked, imported: bool) -> Result<Preview, String> {
        let token = crate::ids::new_id()?;
        let preview = Preview {
            token: token.clone(),
            sha256: checked.sha256.clone(),
            bytes: checked.bytes.len(),
            template: checked.template.clone(),
        };
        let grant = Some(Grant {
            token,
            expires: Instant::now() + Duration::from_secs(600),
            checked,
            finished: None,
        });
        let mut state = self.0.lock().map_err(|_| STALE)?;
        if imported {
            state.import = grant
        } else {
            state.export = grant
        }
        Ok(preview)
    }
    pub fn inspect(&self, bytes: &[u8]) -> Result<Preview, String> {
        self.clear_import()?;
        self.issue(super::inspect(bytes)?, true)
    }
    pub fn prepare(&self, template: Template) -> Result<Preview, String> {
        self.0.lock().map_err(|_| STALE)?.export = None;
        self.issue(super::export(template)?, false)
    }
    pub fn accept(&self, request: &Confirm, title: String) -> Result<Template, String> {
        super::name(&title)?;
        let state = self.0.lock().map_err(|_| STALE)?;
        let checked = state.import.as_ref().ok_or(STALE)?.checked(request)?;
        Ok(Template {
            name: title,
            layout: checked.template.layout.clone(),
        })
    }
    pub fn finished(&self, request: &Confirm) -> Result<Option<String>, String> {
        let state = self.0.lock().map_err(|_| STALE)?;
        let grant = state.export.as_ref().ok_or(STALE)?;
        grant.checked(request)?;
        Ok(grant.finished.clone())
    }
    pub fn publish(
        &self,
        request: &Confirm,
        write: impl FnOnce(&Checked) -> Result<String, String>,
    ) -> Result<String, String> {
        let mut state = self.0.lock().map_err(|_| STALE)?;
        let grant = state.export.as_mut().ok_or(STALE)?;
        grant.checked(request)?;
        if let Some(path) = &grant.finished {
            return Ok(path.clone());
        }
        let path = write(&grant.checked)?;
        grant.finished = Some(path.clone());
        Ok(path)
    }
    pub fn release(&self, token: &str) -> Result<(), String> {
        let mut state = self.0.lock().map_err(|_| STALE)?;
        if state.import.as_ref().is_some_and(|g| g.token == token) {
            state.import = None;
        }
        if state.export.as_ref().is_some_and(|g| g.token == token) {
            state.export = None;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Template {
        Template {
            name: "公开布局".into(),
            layout: Node::View(View {
                id: "script".into(),
                kind: Kind::Script,
            }),
        }
    }
    #[test]
    fn confirmation_digest_expiry_and_retry_are_bound_to_reviewed_bytes() {
        let selections = Selections::default();
        let preview = selections.prepare(fixture()).unwrap();
        let mut request = Confirm {
            token: preview.token,
            expected_sha256: preview.sha256,
            confirmed: false,
        };
        assert!(
            selections
                .publish(&request, |_| panic!("confirmation missing"))
                .is_err()
        );
        request.confirmed = true;
        assert_eq!(
            selections
                .publish(&request, |_| Ok("Synthetic/layout.json".into()))
                .unwrap(),
            "Synthetic/layout.json"
        );
        assert_eq!(
            selections
                .publish(&request, |_| panic!("duplicate publication"))
                .unwrap(),
            "Synthetic/layout.json"
        );
        selections
            .0
            .lock()
            .unwrap()
            .export
            .as_mut()
            .unwrap()
            .expires = Instant::now() - Duration::from_secs(1);
        assert!(selections.finished(&request).is_err());
        let bytes = super::super::export(fixture()).unwrap().bytes;
        let imported = selections.inspect(&bytes).unwrap();
        let good = Confirm {
            token: imported.token,
            expected_sha256: imported.sha256,
            confirmed: true,
        };
        assert_eq!(
            selections.accept(&good, "新模板".into()).unwrap().name,
            "新模板"
        );
        let bad = Confirm {
            token: good.token.clone(),
            expected_sha256: "0".repeat(64),
            confirmed: true,
        };
        assert!(selections.accept(&bad, "新模板".into()).is_err());
        assert!(selections.inspect(b"{}").is_err());
        assert!(selections.accept(&good, "新模板".into()).is_err());
    }
}
