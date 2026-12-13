use super::Project;
use crate::curves::{self, CurveView, Request};
impl Project {
    pub(crate) fn curves(&self, document: &str, work: &str) -> Result<CurveView, String> {
        self.verify()?;
        curves::read(&self.db, self.id(), document, work)
    }
    pub(crate) fn curve_evidence(
        &self,
        document: &str,
        work: &str,
        series: &str,
        character: Option<&str>,
    ) -> Result<curves::evidence::Evidence, String> {
        self.verify()?;
        curves::evidence::load(&self.db, self.id(), document, work, series, character)
    }
    pub(crate) fn edit_curves(&mut self, request: &Request) -> Result<CurveView, String> {
        curves::mutate(&self.db, self.id(), &self.binding.actor, request, || {
            self.verify()
        })
    }
    pub(crate) fn curve_history(
        &self,
        document: &str,
        work: &str,
        id: &str,
    ) -> Result<CurveView, String> {
        self.verify()?;
        curves::preview(&self.db, self.id(), document, work, id)
    }
}
