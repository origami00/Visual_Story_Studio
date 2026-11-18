use super::RoundStore;

pub(crate) struct ScopeObservation {
    pub name: String,
    pub repository_id: String,
    pub watermark: i64,
    pub observed_at: String,
}

impl RoundStore {
    pub(crate) async fn observe_scope(
        &mut self,
        project_id: &str,
    ) -> Result<Option<ScopeObservation>, sqlx::Error> {
        let row: Option<(String, String, i64, String)> = sqlx::query_as(
            "SELECT p.name, p.repository_id,
               COALESCE((SELECT MAX(e.sequence_number) FROM development_events e
                         WHERE e.project_id = p.project_id), 0),
               strftime('%Y-%m-%dT%H:%M:%fZ','now')
             FROM projects p WHERE p.project_id = ?",
        )
        .bind(project_id)
        .fetch_optional(&mut self.connection)
        .await?;
        Ok(row.map(
            |(name, repository_id, watermark, observed_at)| ScopeObservation {
                name,
                repository_id,
                watermark,
                observed_at,
            },
        ))
    }

    pub(crate) async fn observation_time(&mut self) -> Result<String, sqlx::Error> {
        sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')")
            .fetch_one(&mut self.connection)
            .await
    }
}
