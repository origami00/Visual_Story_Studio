//! Development-only commands for an already authenticated, bound desktop project.
mod import;
mod scoped;

pub use import::import_manuscript;

use crate::{
    ids,
    manuscripts::{self, Chapter, Work},
};
use rusqlite::{
    Connection, ErrorCode, OptionalExtension, Transaction, TransactionBehavior, params,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const ENVIRONMENT: &str = "development";
const MAX_REVISION: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;
const SQL_FAILED: &str = "MIGRATION_SQL_FAILED";

#[derive(Clone, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportChapter {
    pub title: String,
    pub text: String,
}

#[derive(Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportManuscript {
    pub name: String,
    pub chapters: Vec<ImportChapter>,
    pub command_id: String,
}

pub(crate) fn sql_error(error: rusqlite::Error) -> String {
    match error.sqlite_error_code() {
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => "PROJECT_BUSY",
        _ => SQL_FAILED,
    }
    .into()
}

pub(crate) fn require_one(result: rusqlite::Result<usize>) -> Result<(), String> {
    match result.map_err(sql_error)? {
        1 => Ok(()),
        _ => Err(SQL_FAILED.into()),
    }
}

pub(crate) struct Effect {
    pub result: Value,
    pub forward: Value,
    pub inverse: Value,
    pub group: String,
}

pub(crate) struct Command<'a> {
    project: &'a str,
    id: &'a str,
    kind: &'static str,
    source: &'static str,
    hash: String,
    session: String,
    transaction: String,
    target_hint: Option<(&'static str, String)>,
}

pub(crate) struct SealedReceipt {
    pub result_json: String,
    pub transaction_id: String,
    pub operation_group_id: String,
}

impl<'a> Command<'a> {
    pub(crate) fn new(
        project: &'a str,
        actor: &str,
        id: &'a str,
        kind: &'static str,
        payload: Value,
    ) -> Result<Self, String> {
        Self::new_bound(project, actor, id, kind, payload, "user")
    }

    pub(crate) fn new_cli(
        project: &'a str,
        actor: &str,
        id: &'a str,
        payload: Value,
    ) -> Result<Self, String> {
        Self::new_bound(
            project,
            actor,
            id,
            "document.rename",
            payload,
            "desktop_cli",
        )
    }

    pub(crate) fn new_cli_save(
        project: &'a str,
        actor: &str,
        id: &'a str,
        transaction: &str,
        payload: Value,
    ) -> Result<Self, String> {
        if !ids::valid_id(transaction) {
            return Err("COMMAND_INVALID".into());
        }
        let mut command =
            Self::new_bound(project, actor, id, "chapter.save", payload, "desktop_cli")?;
        command.transaction = transaction.into();
        Ok(command)
    }

    pub(crate) fn new_cli_chapter(
        project: &'a str,
        actor: &str,
        id: &'a str,
        action: &crate::chapters::ChapterAction,
        payload: Value,
    ) -> Result<Self, String> {
        use crate::chapters::ChapterAction;
        match action {
            ChapterAction::Create { .. }
            | ChapterAction::Move { .. }
            | ChapterAction::Split { .. }
            | ChapterAction::Merge => {
                Self::new_bound(project, actor, id, action.kind(), payload, "desktop_cli")
            }
            _ => Err("COMMAND_INVALID".into()),
        }
    }

    fn new_bound(
        project: &'a str,
        actor: &str,
        id: &'a str,
        kind: &'static str,
        payload: Value,
        source: &'static str,
    ) -> Result<Self, String> {
        if !ids::valid_id(actor) {
            return Err("COMMAND_PERMISSION_DENIED".into());
        }
        if !ids::valid_id(id) || !ids::valid_id(project) {
            return Err("COMMAND_INVALID".into());
        }
        let target_hint = payload
            .get("document_id")
            .or_else(|| payload.get("documentId"))
            .and_then(Value::as_str)
            .map(|id| ("document", id.to_owned()))
            .or_else(|| {
                payload
                    .get("variant_id")
                    .or_else(|| payload.get("variantId"))
                    .and_then(Value::as_str)
                    .map(|id| ("content_variant", id.to_owned()))
            });
        let hash = Self::request_digest(project, actor, id, kind, &payload, source)?;
        Ok(Self {
            project,
            id,
            kind,
            source,
            hash,
            session: ids::new_id()?,
            transaction: ids::new_id()?,
            target_hint,
        })
    }

    pub(crate) fn request_digest(
        project: &str,
        actor: &str,
        id: &str,
        kind: &str,
        payload: &Value,
        source: &str,
    ) -> Result<String, String> {
        // Generated IDs and timestamps are execution details, excluded from the digest.
        let bytes = serde_jcs::to_vec(&json!({
            "schema_version": 1,
            "environment_id": ENVIRONMENT,
            "project_id": project,
            "command_id": id,
            "command_type": kind,
            "payload": payload,
            "actor": {"id": actor, "source": source}
        }))
        .map_err(|_| "COMMAND_INVALID".to_owned())?;
        Ok(format!("{:x}", Sha256::digest(&bytes)))
    }

    pub(crate) fn session(&self) -> &str {
        &self.session
    }

    pub(crate) fn transaction(&self) -> &str {
        &self.transaction
    }

    pub(crate) fn replay(&self, tx: &Connection) -> Result<Option<Value>, String> {
        self.replay_bound(tx, None)
    }

    /// A session's document is the editing context, not the target of a
    /// character, event, comment or other domain operation. Bind both here.
    /// For generated IDs the recorded result supplies the authoritative ID.
    pub(crate) fn replay_scoped(
        &self,
        tx: &Connection,
        document: &str,
        target: &str,
        id: Option<&str>,
    ) -> Result<Option<Value>, String> {
        self.replay_bound(tx, Some((document, target, id)))
    }

    fn replay_bound(
        &self,
        tx: &Connection,
        scope: Option<(&str, &str, Option<&str>)>,
    ) -> Result<Option<Value>, String> {
        self.receipt_bound(tx, scope)?
            .map(|receipt| {
                serde_json::from_str(&receipt.result_json).map_err(|_| SQL_FAILED.into())
            })
            .transpose()
    }

    /// The batch must recover a single transaction while retaining an
    /// independent command receipt for the exact document of each edit.
    pub(crate) fn sealed_document_receipt(
        &self,
        tx: &Transaction<'_>,
        document: &str,
    ) -> Result<Option<SealedReceipt>, String> {
        self.receipt_bound(tx, Some((document, "document", Some(document))))
    }

    fn receipt_bound(
        &self,
        tx: &Connection,
        scope: Option<(&str, &str, Option<&str>)>,
    ) -> Result<Option<SealedReceipt>, String> {
        let receipt = tx
            .query_row(
                "SELECT r.request_hash, r.command_type, r.result_schema_version, r.result_json,
                        EXISTS(SELECT 1 FROM edit_operations o JOIN edit_sessions s ON s.id=o.session_id
                          WHERE o.id=r.operation_id AND o.command_id=r.command_id
                          AND o.operation_type=r.command_type AND o.session_id=r.session_id
                          AND o.project_id=r.project_id AND o.environment_id=r.environment_id
                          AND o.transaction_id=r.transaction_id AND o.operation_group_id=r.operation_group_id
                          AND s.status='closed' AND s.environment_id=r.environment_id AND s.project_id=r.project_id
                          AND ((s.document_id IS NOT NULL AND s.variant_id IS NULL AND EXISTS(
                            SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id
                            WHERE d.id=s.document_id AND w.project_id=r.project_id AND w.deleted_at IS NULL
                              AND d.editor_type=s.editor_type AND d.deleted_at IS NULL AND (d.status<>'archived' OR (r.command_type IN ('screenplay.node_archive','screenplay.node_restore') AND d.status='archived' AND d.settings_json=?9))
                              AND (r.command_type NOT LIKE 'screenplay.%' OR d.editor_type='screenplay')
                              AND (r.command_type NOT LIKE 'assembly.%' OR d.editor_type='assembly')
                              AND ((r.command_type NOT LIKE 'chapter.%' AND r.command_type NOT LIKE 'history.%'
                                    AND r.command_type<>'document.save') OR d.editor_type='novel')))
                            OR (s.variant_id IS NOT NULL AND s.document_id IS NULL AND EXISTS(
                              SELECT 1 FROM content_variants v JOIN story_nodes n ON n.id=v.node_id
                              JOIN works w ON w.id=n.work_id WHERE v.id=s.variant_id
                                AND v.editor_type=s.editor_type AND w.project_id=r.project_id
                                AND v.deleted_at IS NULL AND v.status IN('active','draft') AND n.deleted_at IS NULL
                                AND w.deleted_at IS NULL AND w.archived_at IS NULL)))
                          AND o.sequence_no=1
                          AND (r.command_type<>'work.import' OR (o.target_type='work'
                            AND s.document_id=json_extract(r.result_json,'$.document_id')
                            AND s.editor_type='novel'))
                          AND ((?6 IS NOT NULL AND s.document_id=?6 AND s.variant_id IS NULL
                            AND o.target_type=?7
                            AND o.target_id=COALESCE(?8,json_extract(r.result_json,'$.recordId'),json_extract(r.result_json,'$.id'))
                            AND EXISTS(SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id
                              WHERE d.id=?6 AND w.project_id=r.project_id AND d.deleted_at IS NULL AND (d.status<>'archived' OR (r.command_type IN ('screenplay.node_archive','screenplay.node_restore') AND d.status='archived' AND d.settings_json=?9))
                                AND w.deleted_at IS NULL AND w.archived_at IS NULL))
                          OR (?6 IS NULL AND (?4 IS NULL OR (o.target_type=?4 AND o.target_id=?5))
                            AND ((o.target_type='document' AND s.document_id=o.target_id AND s.variant_id IS NULL
                              AND EXISTS(SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id WHERE d.id=o.target_id
                                AND d.editor_type=s.editor_type AND d.deleted_at IS NULL AND (d.status<>'archived' OR (r.command_type IN ('screenplay.node_archive','screenplay.node_restore') AND d.status='archived' AND d.settings_json=?9))
                                AND w.project_id=r.project_id AND w.deleted_at IS NULL AND w.archived_at IS NULL)
                              AND (r.command_type NOT IN ('screenplay.create','screenplay.import','assembly.create','screenplay.node_create') OR o.target_id=json_extract(r.result_json,'$.documentId')))
                            OR (o.target_type='content_variant' AND s.variant_id=o.target_id AND s.document_id IS NULL
                              AND (r.command_type<>'variant.create' OR o.target_id=json_extract(r.result_json,'$.variant_id')))
                            OR (o.target_type='work' AND r.command_type IN
                                ('work.create','work.import','work.rename','work.archive','work.restore','structure.edit')
                              AND s.variant_id IS NULL AND o.target_id=json_extract(r.result_json,'$.work_id')
                              AND EXISTS(SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id
                                WHERE d.id=s.document_id AND d.work_id=o.target_id AND w.project_id=r.project_id)))))),
                        r.transaction_id, r.operation_group_id
                 FROM command_receipts r
                 WHERE r.environment_id=?1 AND r.project_id=?2 AND r.command_id=?3",
                params![ENVIRONMENT, self.project, self.id,
                    self.target_hint.as_ref().map(|t|t.0),self.target_hint.as_ref().map(|t|t.1.as_str()),
                    scope.map(|s|s.0),scope.map(|s|s.1),scope.and_then(|s|s.2),crate::screenplay::node::SETTINGS],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, bool>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, Option<String>>(6)?,
                    ))
                },
            )
            .optional()
            .map_err(sql_error)?;
        let Some((sealed_hash, kind, version, result_json, linked, transaction_id, group)) =
            receipt
        else {
            if tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM edit_operations
                 WHERE environment_id=?1 AND project_id=?2 AND command_id=?3)",
                    params![ENVIRONMENT, self.project, self.id],
                    |row| row.get::<_, bool>(0),
                )
                .map_err(sql_error)?
            {
                return Err("HISTORY_INVALID".into());
            }
            return Ok(None);
        };
        if sealed_hash != self.hash {
            return Err("IDEMPOTENCY_KEY_REUSED".into());
        }
        let Some(operation_group_id) = group else {
            return Err(SQL_FAILED.into());
        };
        if kind != self.kind || version != 1 || !linked {
            return Err(SQL_FAILED.into());
        }
        Ok(Some(SealedReceipt {
            result_json,
            transaction_id,
            operation_group_id,
        }))
    }

    /// A new Work must already exist inside this transaction for the EditSession
    /// foreign key. Every first execution has one session and one primary operation.
    pub(crate) fn commit(
        self,
        tx: Transaction<'_>,
        work: &Work,
        now: i64,
        effect: Effect,
    ) -> Result<(), String> {
        self.start(&tx, work, now)?;
        self.finish(tx, work, now, effect)
    }

    // A SaveCheckpoint must reference the open session in this same transaction.
    pub(crate) fn start(&self, tx: &Transaction<'_>, work: &Work, now: i64) -> Result<(), String> {
        require_one(tx.execute(
            "INSERT INTO edit_sessions
                (id, environment_id, project_id, editor_type, document_id, started_at, last_activity_at)
             SELECT ?1, ?2, ?3, editor_type, id, ?4, ?4 FROM documents
             WHERE id=?5 AND work_id=?6 AND deleted_at IS NULL AND status<>'archived'
               AND EXISTS(SELECT 1 FROM works w WHERE w.id=?6 AND w.project_id=?3 AND w.deleted_at IS NULL)",
            params![self.session, ENVIRONMENT, self.project, now, work.document_id, work.id],
        ))
    }

    pub(crate) fn finish(
        self,
        tx: Transaction<'_>,
        work: &Work,
        now: i64,
        effect: Effect,
    ) -> Result<(), String> {
        self.record(&tx, work, now, effect)?;
        tx.commit()
            .map_err(|_| "MIGRATION_COMMIT_UNKNOWN".to_owned())
    }

    /// A caller can record multiple independently replayable edits in a single transaction.
    pub(crate) fn record(
        self,
        tx: &Transaction<'_>,
        work: &Work,
        now: i64,
        effect: Effect,
    ) -> Result<(), String> {
        self.record_mapped(tx, work, now, effect, None)
    }

    // Trusted replacement provenance avoids guessing between repeated
    // quotations when a batch has several disjoint changes in one chapter.
    pub(crate) fn record_mapped(
        self,
        tx: &Transaction<'_>,
        work: &Work,
        now: i64,
        mut effect: Effect,
        mapping: Option<crate::annotations::Mapping<'_>>,
    ) -> Result<(), String> {
        if self.kind.starts_with("chapter.") && self.kind != "chapter.save" {
            crate::structure_undo::seal::bind(tx, work, &mut effect)?;
        }
        let adjustments = crate::annotations::on_record(
            tx,
            self.project,
            work,
            self.kind,
            now,
            &effect,
            mapping,
        )?;
        let (target_type, target_id) = if matches!(
            self.kind,
            "work.create"
                | "work.import"
                | "work.rename"
                | "work.archive"
                | "work.restore"
                | "structure.edit"
        ) {
            ("work", &work.id)
        } else {
            ("document", &work.document_id)
        };
        self.record_target(tx, target_type, target_id, now, effect, &adjustments)
    }

    pub(crate) fn commit_variant(
        self,
        tx: Transaction<'_>,
        variant: &str,
        now: i64,
        effect: Effect,
    ) -> Result<(), String> {
        self.start_variant(&tx, variant, now)?;
        self.finish_variant(tx, variant, now, effect)
    }
    pub(crate) fn start_variant(
        &self,
        tx: &Transaction<'_>,
        variant: &str,
        now: i64,
    ) -> Result<(), String> {
        require_one(tx.execute("INSERT INTO edit_sessions(id,environment_id,project_id,editor_type,variant_id,started_at,last_activity_at)
          SELECT ?1,?2,?3,v.editor_type,v.id,?4,?4 FROM content_variants v JOIN story_nodes n ON n.id=v.node_id JOIN works w ON w.id=n.work_id
          WHERE v.id=?5 AND w.project_id=?3 AND v.deleted_at IS NULL AND n.deleted_at IS NULL AND w.deleted_at IS NULL AND w.archived_at IS NULL",
          params![self.session,ENVIRONMENT,self.project,now,variant]))
    }
    pub(crate) fn finish_variant(
        self,
        tx: Transaction<'_>,
        variant: &str,
        now: i64,
        effect: Effect,
    ) -> Result<(), String> {
        self.record_target(&tx, "content_variant", variant, now, effect, &[])?;
        tx.commit().map_err(|_| "MIGRATION_COMMIT_UNKNOWN".into())
    }

    fn record_target(
        self,
        tx: &Transaction<'_>,
        target_type: &str,
        target_id: &str,
        now: i64,
        effect: Effect,
        adjustments: &[crate::annotations::Adjustment],
    ) -> Result<(), String> {
        let Effect {
            result,
            forward,
            inverse,
            group,
        } = effect;
        let session = &self.session;
        let transaction = &self.transaction;
        let operation = ids::new_id()?;

        // 003 defers the operation FK. Its trigger validates the receipt, session,
        // transaction and group when we insert the primary operation below.
        require_one(tx.execute(
            "INSERT INTO command_receipts
                (environment_id, project_id, command_id, session_id, command_type, request_hash,
                 result_json, result_schema_version, transaction_id, operation_group_id,
                 operation_id, completed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?9, ?10, ?11)",
            params![
                ENVIRONMENT,
                self.project,
                self.id,
                session,
                self.kind,
                self.hash,
                result.to_string(),
                transaction,
                group,
                operation,
                now,
            ],
        ))?;
        require_one(tx.execute(
            "INSERT INTO edit_operations
                (id, environment_id, project_id, session_id, transaction_id, operation_group_id,
                 sequence_no, target_type, target_id, operation_type, operation_data_json,
                 inverse_data_json, source, command_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8, ?9, ?10, ?11, ?14, ?12, ?13)",
            params![
                operation,
                ENVIRONMENT,
                self.project,
                session,
                transaction,
                group,
                target_type,
                target_id,
                self.kind,
                forward.to_string(),
                inverse.to_string(),
                self.id,
                now,
                if self.kind.ends_with("checkpoint.stage") || self.source == "desktop_cli" {
                    "system"
                } else {
                    "user"
                },
            ],
        ))?;
        if self.kind == "variant.primary" {
            crate::variants::record_demotion(tx, &operation, target_id, &result)?;
        }
        crate::annotations::record_adjustments(
            tx,
            self.project,
            session,
            transaction,
            &group,
            now,
            adjustments,
        )?;
        if target_type == "document" {
            crate::screenplay::node::record_change(tx, target_id, transaction)?;
            if matches!(
                self.kind,
                "screenplay.node_archive" | "screenplay.node_restore"
            ) {
                crate::screenplay::node::lifecycle::record(tx, target_id, transaction)?;
            }
        }
        require_one(tx.execute(
            "UPDATE edit_sessions SET status='closed', closed_at=?1, revision=revision+1
             WHERE id=?2 AND status='open'",
            params![now, session],
        ))
    }
}

/// The sealed creation result identifies the work. Fetch its current contents
/// on replay so a delayed response can never replace later edits with a blank draft.
pub fn create_work(
    db: &mut Connection,
    project: &str,
    actor: &str,
    name: &str,
    command_id: &str,
) -> Result<Work, String> {
    let command = Command::new(
        project,
        actor,
        command_id,
        "work.create",
        json!({"name": name}),
    )?;
    create_once(db, command, |tx, now| {
        let work = manuscripts::create(tx, project, name, now)?;
        let forward = json!({"name": work.title, "document_id": work.document_id});
        Ok((work, forward))
    })
}

fn create_once(
    db: &mut Connection,
    command: Command<'_>,
    create: impl FnOnce(&Transaction<'_>, i64) -> Result<(Work, Value), String>,
) -> Result<Work, String> {
    let project = command.project;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let active: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1 AND deleted_at IS NULL)",
            [project],
            |row| row.get(0),
        )
        .map_err(sql_error)?;
    if !active {
        return Err("TARGET_NOT_FOUND".into());
    }
    // An invalid or unreadable import receipt cannot prove rollback. Once
    // found, a failed refresh cannot undo that earlier commit either.
    let importing = command.kind == "work.import";
    let replay = match command.replay(&tx) {
        Err(error) if importing && error == SQL_FAILED => return Err("HISTORY_INVALID".into()),
        outcome => outcome?,
    };
    if let Some(reply) = replay {
        let current = read_created_work(tx, project, &reply);
        return if importing {
            current.map_err(|_| "MIGRATION_COMMIT_UNKNOWN".into())
        } else {
            current
        };
    }
    let now = ids::now_ms();
    let (work, forward) = create(&tx, now)?;
    let effect = Effect {
        group: ids::new_id()?,
        result: json!({"work_id": work.id, "document_id": work.document_id}),
        forward,
        inverse: json!({"work_id": work.id, "deleted": true}),
    };
    command.commit(tx, &work, now, effect)?;
    Ok(work)
}

fn read_created_work(tx: Transaction<'_>, project: &str, reply: &Value) -> Result<Work, String> {
    let document = reply["document_id"].as_str().ok_or(SQL_FAILED)?;
    let work = manuscripts::get(&tx, project, document)?;
    if reply["work_id"].as_str() != Some(work.id.as_str()) {
        return Err(SQL_FAILED.into());
    }
    tx.commit().map_err(sql_error)?;
    Ok(work)
}

/// Old document.save digests are byte-compatible and only apply to a single
/// root item. Chapter-aware requests always name their stable placement.
#[derive(Clone, Copy)]
pub struct Edit<'a> {
    pub document: &'a str,
    pub chapter: Option<&'a str>,
    pub expected: i64,
    pub text: &'a str,
    pub command: &'a str,
}

pub fn selected<'a>(work: &'a Work, chapter: Option<&str>) -> Result<&'a Chapter, String> {
    match (chapter, work.chapters.as_slice()) {
        (None, [only]) if only.section_id.is_none() && !only.archived => Ok(only),
        (None, _) => Err("REVISION_CONFLICT".into()),
        (Some(id), chapters) => chapters
            .iter()
            .find(|c| c.id == id && !c.archived)
            .ok_or_else(|| "TARGET_NOT_FOUND".to_owned()),
    }
}

impl<'a> Edit<'a> {
    // Older saves have no per-delta body digest. Their immutable receipt still
    // seals the command envelope, including the exact submitted text.
    pub(crate) fn verify_digest(
        self,
        project: &'a str,
        actor: &str,
        digest: &str,
    ) -> Result<(), String> {
        if self.prepare(project, actor)?.hash != digest {
            return Err("HISTORY_INVALID".into());
        }
        Ok(())
    }

    pub(crate) fn prepare(self, project: &'a str, actor: &str) -> Result<Command<'a>, String> {
        if !ids::valid_id(self.document)
            || self.chapter.is_some_and(|id| !ids::valid_id(id))
            || !(1..=MAX_REVISION).contains(&self.expected)
        {
            return Err("COMMAND_INVALID".into());
        }
        let mut payload = json!({
            "document_id": self.document, "expected_revision": self.expected, "text":self.text
        });
        let kind = if let Some(chapter) = self.chapter {
            payload["chapter_id"] = json!(chapter);
            "chapter.save"
        } else {
            "document.save"
        };
        Command::new(project, actor, self.command, kind, payload)
    }

    fn receipt(self, tx: &Transaction<'_>, command: &Command<'_>) -> Result<Option<i64>, String> {
        let Some(reply) = command.replay(tx)? else {
            return Ok(None);
        };
        if reply["document_id"].as_str() != Some(self.document)
            || reply["chapter_id"].as_str() != self.chapter
            || reply["revision"].as_i64() != Some(self.expected + 1)
            || self.expected >= MAX_REVISION
        {
            return Err(SQL_FAILED.into());
        }
        Ok(Some(self.expected + 1))
    }
}

/// Once a draft changes, check its previous attempt without ever reapplying it.
pub fn check(
    db: &mut Connection,
    project: &str,
    actor: &str,
    edit: Edit<'_>,
    previous: &str,
) -> Result<bool, String> {
    let command = edit.prepare(project, actor)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Deferred)
        .map_err(sql_error)?;
    let current = manuscripts::get(&tx, project, edit.document)?;
    let chapter = selected(&current, edit.chapter)?;
    let saved = edit.receipt(&tx, &command)?;
    let text = if saved.is_some() { edit.text } else { previous };
    if current.revision != saved.unwrap_or(edit.expected) || chapter.text != text {
        return Err("REVISION_CONFLICT".into());
    }
    tx.commit().map_err(sql_error)?;
    Ok(saved.is_some())
}

pub fn save(
    db: &mut Connection,
    project: &str,
    actor: &str,
    edit: Edit<'_>,
) -> Result<i64, String> {
    let command = edit.prepare(project, actor)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let work = manuscripts::get(&tx, project, edit.document)?;
    let chapter = selected(&work, edit.chapter)?;
    if let Some(revision) = edit.receipt(&tx, &command)? {
        tx.commit().map_err(sql_error)?;
        return Ok(revision);
    }
    if work.revision != edit.expected || edit.expected >= MAX_REVISION {
        return Err("REVISION_CONFLICT".into());
    }
    let now = ids::now_ms().max(work.updated_at).max(chapter.updated_at);
    let revision = manuscripts::set_text(&tx, &work, chapter, edit.text, now)?;
    let (forward, inverse) = changes(chapter, edit.text);
    let mut result = json!({"document_id":work.document_id,"revision":revision});
    if let Some(id) = edit.chapter {
        result["chapter_id"] = json!(id);
    }
    crate::checkpoints::retire(&tx, project, actor, &work, &chapter.id, now)?;
    crate::history::on_save(
        &tx,
        project,
        &work,
        chapter,
        command.transaction(),
        now,
        &forward,
    )?;
    command.commit(
        tx,
        &work,
        now,
        Effect {
            result,
            forward,
            inverse,
            group: ids::new_id()?,
        },
    )?;
    Ok(revision)
}

/// Keep both directions small and bind new deltas to the precise before/after
/// bytes. Older unsectioned saves still use the original command digest.
pub(crate) fn changes(chapter: &Chapter, text: &str) -> (Value, Value) {
    let (mut forward, mut inverse) = splice(&chapter.text, text);
    for (change, body, revision) in [
        (&mut forward, text, chapter.block_revision + 1),
        (&mut inverse, chapter.text.as_str(), chapter.block_revision),
    ] {
        change["chapter_id"] = json!(chapter.id);
        change["block_id"] = json!(chapter.block_id);
        change["block_revision"] = json!(revision);
        change["sha256"] = json!(format!("{:x}", Sha256::digest(body.as_bytes())));
        change["chars"] = json!(body.chars().count());
    }
    (forward, inverse)
}

/// Offsets and lengths count UTF-8 bytes. Match whole characters and exclude the
/// common prefix before finding the suffix so repeated substrings cannot overlap.
fn splice(before: &str, after: &str) -> (Value, Value) {
    fn common(a: impl Iterator<Item = char>, b: impl Iterator<Item = char>) -> usize {
        a.zip(b)
            .take_while(|(a, b)| a == b)
            .map(|(ch, _)| ch.len_utf8())
            .sum()
    }
    let start = common(before.chars(), after.chars());
    let (old, new) = (&before[start..], &after[start..]);
    let suffix = common(old.chars().rev(), new.chars().rev());
    let removed = &old[..old.len() - suffix];
    let inserted = &new[..new.len() - suffix];
    let edit = |delete_bytes: usize, insert: &str| {
        json!({
            "offset_bytes": start,
            "delete_bytes": delete_bytes,
            "insert": insert
        })
    };
    (edit(removed.len(), inserted), edit(inserted.len(), removed))
}

pub(crate) fn linked_history_transaction(
    db: &Connection,
    project: &str,
    kind: &str,
    target: &str,
    transaction: &str,
) -> Result<bool, String> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM edit_operations o JOIN command_receipts r ON r.operation_id=o.id AND r.command_id=o.command_id AND r.session_id=o.session_id AND r.transaction_id=o.transaction_id AND r.operation_group_id=o.operation_group_id AND r.command_type=o.operation_type AND r.project_id=o.project_id AND r.environment_id=o.environment_id JOIN edit_sessions s ON s.id=o.session_id AND s.project_id=o.project_id AND s.environment_id=o.environment_id WHERE o.project_id=?1 AND o.environment_id='development' AND o.target_type=?2 AND o.target_id=?3 AND o.transaction_id=?4 AND s.status='closed' AND ((?2='document' AND s.document_id=?3 AND s.variant_id IS NULL AND EXISTS(SELECT 1 FROM documents d WHERE d.id=?3 AND d.editor_type=s.editor_type)) OR(?2='content_variant' AND s.variant_id=?3 AND s.document_id IS NULL AND EXISTS(SELECT 1 FROM content_variants v WHERE v.id=?3 AND v.editor_type=s.editor_type))))",params![project,kind,target,transaction],|r|r.get(0)).map_err(sql_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipt_replay_checks_the_real_active_document_type_without_rewriting_history() {
        let (mut db, project) = crate::studio_tests::migrated_memory();
        let actor = ids::new_id().unwrap();
        let work = create_work(
            &mut db,
            &project,
            &actor,
            "合成重放类型",
            &ids::new_id().unwrap(),
        )
        .unwrap();
        let command = ids::new_id().unwrap();
        let edit = Edit {
            document: &work.document_id,
            chapter: Some(&work.chapters[0].id),
            expected: work.revision,
            text: "保留原稿",
            command: &command,
        };
        save(&mut db, &project, &actor, edit).unwrap();
        let repeated = || Edit {
            document: &work.document_id,
            chapter: Some(&work.chapters[0].id),
            expected: work.revision,
            text: "保留原稿",
            command: &command,
        };
        save(&mut db, &project, &actor, repeated()).unwrap();
        let count: i64 = db
            .query_row("SELECT count(*) FROM command_receipts", [], |r| r.get(0))
            .unwrap();
        db.execute("UPDATE edit_sessions SET editor_type='screenplay' WHERE id=(SELECT session_id FROM command_receipts WHERE command_id=?1)",[&command]).unwrap();
        assert!(save(&mut db, &project, &actor, repeated()).is_err());
        assert_eq!(
            manuscripts::get(&db, &project, &work.document_id)
                .unwrap()
                .chapters[0]
                .text,
            "保留原稿"
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM command_receipts", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            count
        );
        db.execute("UPDATE edit_sessions SET editor_type='novel' WHERE id=(SELECT session_id FROM command_receipts WHERE command_id=?1)",[&command]).unwrap();
        db.execute(
            "UPDATE documents SET status='archived' WHERE id=?1",
            [&work.document_id],
        )
        .unwrap();
        assert!(save(&mut db, &project, &actor, repeated()).is_err());
    }

    #[test]
    fn script_receipts_and_history_reject_a_mismatched_session_editor_type() {
        let (mut db, project) = crate::studio_tests::migrated_memory();
        let actor = ids::new_id().unwrap();
        let work = create_work(
            &mut db,
            &project,
            &actor,
            "合成剧本上下文",
            &ids::new_id().unwrap(),
        )
        .unwrap();
        let command = ids::new_id().unwrap();
        let script =
            crate::screenplay::create(&mut db, &project, &actor, &work.id, "剧本", &command)
                .unwrap();
        assert!(
            !crate::screenplay_history::list(&db, &project, &work.id, &script.document_id)
                .unwrap()
                .is_empty()
        );
        db.execute(
            "UPDATE edit_sessions SET editor_type='novel' WHERE document_id=?1",
            [&script.document_id],
        )
        .unwrap();
        assert!(
            crate::screenplay::create(&mut db, &project, &actor, &work.id, "剧本", &command)
                .is_err()
        );
        assert!(
            crate::screenplay_history::list(&db, &project, &work.id, &script.document_id).is_err()
        );
        assert_eq!(
            crate::screenplay::get(&db, &project, &script.document_id)
                .unwrap()
                .revision,
            1
        );
    }

    #[test]
    fn splice_round_trips_utf8_and_omits_unchanged_text() {
        fn apply(input: &str, edit: &Value) -> String {
            let mut output = input.to_owned();
            let start = edit["offset_bytes"].as_u64().unwrap() as usize;
            let end = start + edit["delete_bytes"].as_u64().unwrap() as usize;
            output.replace_range(start..end, edit["insert"].as_str().unwrap());
            output
        }
        for (before, after) in [
            ("甲🙂\r\n尾", "甲🙃好\r\n尾"),
            ("一一一", "一一"),
            ("", "新稿"),
            ("删空", ""),
            ("相同", "相同"),
            ("e\u{301}结尾", "é结尾"),
        ] {
            let (forward, inverse) = splice(before, after);
            assert_eq!(apply(before, &forward), after);
            assert_eq!(apply(after, &inverse), before);
        }
        let (forward, inverse) = splice("甲🙂\r\n尾", "甲🙃好\r\n尾");
        assert_eq!(forward["offset_bytes"], 3);
        assert_eq!(forward["delete_bytes"], 4);
        assert_eq!(forward["insert"], "🙃好");
        assert_eq!(inverse["insert"], "🙂");
    }
}
