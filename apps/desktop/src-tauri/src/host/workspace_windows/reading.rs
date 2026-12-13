use super::*;
use sha2::{Digest, Sha256};

const STALE: &str = "对照章节或阅读位置已经改变。请刷新原面板并重试。";

/// A transient line anchor for the handoff only. It is deliberately not a
/// Spec field: future template restores should open the normal chapter view.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Resume {
    paragraph: i32,
    permille: u16,
    text_sha256: String,
}

impl Resume {
    fn verify(&self, text: &str) -> Result<(), String> {
        if self.paragraph < -1 || self.permille > 1000 || self.text_sha256.len() != 64 {
            return Err(STALE.into());
        }
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        if self.paragraph >= 0
            && normalized
                .split('\n')
                .nth(self.paragraph as usize)
                .is_none()
            || format!("{:x}", Sha256::digest(normalized.as_bytes())) != self.text_sha256
        {
            return Err(STALE.into());
        }
        Ok(())
    }
}

impl OpenSlots {
    pub(super) fn check(&self) -> Result<(), String> {
        if self.specs.is_empty() && !self.replace
            || self.specs.len() > MAX_SLOTS
            || self
                .specs
                .iter()
                .any(|spec| spec.placement.is_some_and(|hint| !hint.valid()))
            || self.resume.is_some()
                && (self.replace
                    || self.specs.len() != 1
                    || self.specs[0].role != Role::Reference
                    || self.specs[0].placement.is_some())
        {
            return Err(INVALID.into());
        }
        Ok(())
    }

    pub(super) fn prepare(
        &self,
        windows: &WorkspaceWindows,
        view: &ProjectView,
    ) -> Result<(Preparation, Vec<String>), String> {
        self.check()?;
        if view.summary.id != self.project_id {
            return Err(DENIED.into());
        }
        for spec in &self.specs {
            let (_, chapter) = saved_target(view, &spec.target)?;
            if let Some(position) = &self.resume {
                position.verify(&chapter.text)?;
            }
        }
        let (prepared, old) =
            windows.reserve(&self.project_id, &self.specs, self.replace, self.light)?;
        if let Some(position) = &self.resume {
            let mut registry = windows.0.lock().map_err(|_| DENIED)?;
            registry
                .slots
                .get_mut(&prepared.labels[0])
                .ok_or(DENIED)?
                .resume = Some(position.clone());
        }
        Ok((prepared, old))
    }
}

impl WorkspaceWindows {
    pub(super) fn read_bound(&self, label: &str, view: &ProjectView) -> Result<Pane, String> {
        let slot = self.slot(label)?;
        if slot.project != view.summary.id {
            return Err(DENIED.into());
        }
        let mut content = pane(view, &slot.spec, slot.light)?;
        if let Some(position) = slot.resume {
            position.verify(&content.text)?;
            content.resume = Some(position);
        }
        content.delivery = self.delivery(label, &content.target, content.document_revision)?;
        Ok(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalized_paragraph_handles_lone_cr_crlf_supplementary_and_trailing_blanks() {
        let mut resume = Resume {
            paragraph: 3,
            permille: 1000,
            text_sha256: format!("{:x}", Sha256::digest("潮🌊\n\n山\n".as_bytes())),
        };
        resume.verify("潮🌊\r\n\n山\r").unwrap();
        assert!(resume.verify("潮🌊\r\n\n山").is_err());
        resume.paragraph = 4;
        assert!(resume.verify("潮🌊\r\n\n山\r").is_err());
        resume.paragraph = -2;
        assert!(resume.verify("潮🌊\r\n\n山\r").is_err());
        resume.paragraph = -1;
        resume.permille = 1001;
        assert!(resume.verify("潮🌊\r\n\n山\r").is_err());
    }

    #[test]
    fn cannot_use_a_reading_handoff_to_replace_other_windows() {
        let mut request = OpenSlots {
            project_id: ids::new_id().unwrap(),
            specs: vec![],
            replace: true,
            light: false,
            resume: Some(Resume {
                paragraph: 1,
                permille: 0,
                text_sha256: "a".repeat(64),
            }),
        };
        assert!(request.check().is_err());
        request.specs.push(Spec {
            role: Role::Reference,
            target: Target {
                work_id: ids::new_id().unwrap(),
                document_id: ids::new_id().unwrap(),
                chapter_id: ids::new_id().unwrap(),
            },
            placement: None,
        });
        assert!(request.check().is_err());
        request.replace = false;
        request.check().unwrap();
        request.specs[0].role = Role::Navigator;
        assert!(request.check().is_err());
    }
}
