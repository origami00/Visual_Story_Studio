use super::*;

impl Command<'_> {
    /// The current document is the editing context, never the owner of a project fact.
    /// Domain services check the target's actual ownership and expected revision in tx.
    pub(crate) fn commit_scoped(
        self,
        tx: Transaction<'_>,
        document_id: &str,
        target_type: &'static str,
        target_id: &str,
        now: i64,
        effect: Effect,
    ) -> Result<(), String> {
        if !ids::valid_id(document_id) || !ids::valid_id(target_id) || target_type.is_empty() {
            return Err("COMMAND_INVALID".into());
        }
        let started = tx
            .execute(
                "INSERT INTO edit_sessions
                (id,environment_id,project_id,editor_type,document_id,started_at,last_activity_at)
             SELECT ?1,?2,?3,d.editor_type,d.id,?4,?4
             FROM documents d JOIN works w ON w.id=d.work_id JOIN projects p ON p.id=w.project_id
             WHERE d.id=?5 AND p.id=?3 AND p.deleted_at IS NULL AND d.deleted_at IS NULL AND d.status<>'archived'
               AND w.deleted_at IS NULL AND w.archived_at IS NULL",
                params![self.session, ENVIRONMENT, self.project, now, document_id],
            )
            .map_err(sql_error)?;
        if started != 1 {
            return Err("TARGET_NOT_FOUND".into());
        }
        self.record_target(&tx, target_type, target_id, now, effect, &[])?;
        tx.commit()
            .map_err(|_| "MIGRATION_COMMIT_UNKNOWN".to_owned())
    }
}
