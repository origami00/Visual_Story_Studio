use super::Project;
use crate::project_search::{
    self,
    runtime::{SearchState, Ticket},
    *,
};
impl Project {
    pub(crate) fn search_catalog(&self, scope: &Scope) -> Result<Catalog, String> {
        self.verify()?;
        if self.id() != scope.project_id {
            return Err("SEARCH_TARGET_UNAVAILABLE".into());
        }
        let data = project_search::catalog(&self.db, scope)?;
        self.verify()?;
        Ok(data)
    }
    pub(crate) fn capture_search(
        &self,
        request: Query,
        state: &SearchState,
        ticket: &Ticket,
    ) -> Result<Page, String> {
        self.verify()?;
        if self.id() != request.project_id {
            return Err("SEARCH_TARGET_UNAVAILABLE".into());
        }
        let _connection = state.attach(ticket, &self.db)?;
        let data = project_search::capture(&self.db, request, &ticket.flag)?;
        self.verify()?;
        state.publish(ticket, data)
    }
    pub(crate) fn search_page(
        &self,
        state: &SearchState,
        request: &PageRequest,
    ) -> Result<Page, String> {
        self.verify()?;
        let data = state.get(self.id(), &request.snapshot_id)?;
        let _reader = state.reader(&data, &self.db)?;
        project_search::catalog(
            &self.db,
            &Scope {
                project_id: self.id().into(),
                work_id: data.query.work_id.clone(),
                document_id: data.query.document_id.clone(),
            },
        )?;
        let result = data.page(request.offset)?;
        self.verify()?;
        Ok(result)
    }
    pub(crate) fn resolve_search(
        &self,
        state: &SearchState,
        request: &ResolveRequest,
    ) -> Result<Resolution, String> {
        self.verify()?;
        let data = state.get(self.id(), &request.snapshot_id)?;
        let _reader = state.reader(&data, &self.db)?;
        let result = project_search::resolve(&self.db, &data, &request.hit_id)?;
        self.verify()?;
        Ok(result)
    }
    pub(crate) fn follow_search(
        &self,
        state: &SearchState,
        request: &FollowRequest,
    ) -> Result<Target, String> {
        self.verify()?;
        let data = state.get(self.id(), &request.snapshot_id)?;
        let _reader = state.reader(&data, &self.db)?;
        let result =
            project_search::follow(&self.db, &data, &request.hit_id, &request.reference_id)?;
        self.verify()?;
        Ok(result)
    }
    pub(crate) fn return_search(&self, state: &SearchState, token: &str) -> Result<Target, String> {
        self.verify()?;
        let data = state.get(self.id(), token)?;
        let _reader = state.reader(&data, &self.db)?;
        let result = project_search::origin(&self.db, &data)?;
        self.verify()?;
        Ok(result)
    }
}
