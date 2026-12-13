//! A document session supplies editing context; the operation targets the actual
//! domain entity. Matches the accepted P1-02 commit_scoped protocol.
use super::*;
impl Command<'_> {
    pub(crate) fn commit_scoped(
        self,
        tx: Transaction<'_>,
        document_id: &str,
        target_type: &'static str,
        target_id: &str,
        now: i64,
        effect: Effect,
    ) -> Result<(), String> {
        if !ids::valid_id(document_id) || !ids::valid_id(target_id) || target_type != "comment" {
            return Err("COMMAND_INVALID".into());
        }
        require_one(tx.execute("INSERT INTO edit_sessions(id,environment_id,project_id,editor_type,document_id,started_at,last_activity_at)
          SELECT ?1,?2,?3,d.editor_type,d.id,?4,?4 FROM documents d JOIN works w ON w.id=d.work_id JOIN projects p ON p.id=w.project_id
          WHERE d.id=?5 AND p.id=?3 AND p.deleted_at IS NULL AND d.deleted_at IS NULL AND w.deleted_at IS NULL",
          params![self.session,ENVIRONMENT,self.project,now,document_id]))?;
        self.record_target(&tx, target_type, target_id, now, effect, &[])?;
        tx.commit().map_err(|_| "MIGRATION_COMMIT_UNKNOWN".into())
    }
}
