use super::Project;
use crate::narrative_diagnostics::{self, Checked, Recheck, Report};
impl Project {
    pub(crate) fn narrative_diagnostics(
        &self,
        document: &str,
        work: &str,
    ) -> Result<Report, String> {
        self.verify()?;
        let result = narrative_diagnostics::read(&self.db, self.id(), document, work)?;
        self.verify()?;
        Ok(result)
    }
    pub(crate) fn recheck_narrative_diagnostic(
        &self,
        request: &Recheck,
    ) -> Result<Checked, String> {
        self.verify()?;
        let result = narrative_diagnostics::recheck(&self.db, self.id(), request)?;
        self.verify()?;
        Ok(result)
    }
}
