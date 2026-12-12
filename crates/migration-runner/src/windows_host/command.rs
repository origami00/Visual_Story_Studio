//! CommandService engine exercised by the bound synthetic Windows harness.
//! A trusted adapter must provide authentication before this is exposed outside the harness.
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json, value::RawValue};

use super::{
    ActivationReceipt, Binding, SCHEMA, SQL, WindowsProjectHost, new_operation_id, timestamp,
};
use crate::{Environment, ErrorCode, MigrationError, Result, WithCode, lineage};

const MAX_REVISION: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;

fn valid_title(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 4096 && !value.contains('\0')
}

#[cfg(test)]
pub(super) enum EditOperationFault {
    RejectInsert,
    OmitPrimary,
}

#[cfg(test)]
std::thread_local! {
    // Only the fixture connection sees the SQL fault.
    pub(super) static EDIT_OPERATION_FAULT: std::cell::Cell<Option<EditOperationFault>> =
        const { std::cell::Cell::new(None) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CommandSource {
    User,
    Codex,
}

impl CommandSource {
    fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Codex => "codex",
        }
    }
}

/// The current authenticated principal, supplied by the composing application.
pub(super) struct CommandPrincipal {
    pub id: String,
    pub source: CommandSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CommandTarget<'a> {
    ProjectSummary,
    RenameDocument {
        document_id: &'a str,
        session_id: &'a str,
        expected_revision: i64,
        title: &'a str,
    },
}

/// The verified scope passed to the composing application's authorization policy.
#[derive(Clone, Copy, Debug)]
pub(super) struct CommandAccess<'a> {
    pub environment: Environment,
    pub project_id: &'a str,
    pub registration_id: &'a str,
    pub generation: i64,
    pub command_id: &'a str,
    pub target: CommandTarget<'a>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct CommandReply {
    pub result_json: String,
    pub result_schema_version: i64,
    pub replayed: bool,
}

/// Bind a selected project and a current authorization policy at the trusted
/// application composition boundary. This type performs authorization checks
/// but does not authenticate callers. It has no IPC or network listener.
pub(super) struct CommandService<'a, A> {
    host: &'a WindowsProjectHost,
    project: &'a ActivationReceipt,
    authorize: A,
}

impl<'a, A> CommandService<'a, A>
where
    A: for<'scope> Fn(CommandAccess<'scope>) -> Option<CommandPrincipal>,
{
    /// Use only from trusted native code, with the selected synthetic project's
    /// activation receipt and a policy that checks the current caller on each call.
    pub(super) fn new(
        host: &'a WindowsProjectHost,
        project: &'a ActivationReceipt,
        authorize: A,
    ) -> Self {
        Self {
            host,
            project,
            authorize,
        }
    }

    /// Execute one versioned business command. Even a successful summary
    /// command writes an immutable receipt. Use read_project for a plain read.
    pub(super) fn execute(&self, bytes: &[u8]) -> Result<CommandReply> {
        let request = self.checked_request(bytes)?;
        self.host.run_bound_write_batch(
            &self.project.registration_id,
            self.project.generation,
            |binding| {
                let principal = self.authorize(&request, binding)?;
                let hash = request.digest(&principal)?;
                Ok((principal, hash))
            },
            |tx, (principal, hash)| {
                if let Some(reply) = request.lookup_receipt(tx, &hash)? {
                    return Ok(reply);
                }
                request.apply(tx, &principal, &hash)
            },
        )
    }

    /// Check a lost reply by looking up the receipt with the same request,
    /// current authorization and active registration. A miss does not execute.
    pub(super) fn recover_receipt(&self, bytes: &[u8]) -> Result<Option<CommandReply>> {
        let request = self.checked_request(bytes)?;
        self.host.run_bound_read(
            &self.project.registration_id,
            self.project.generation,
            |db, binding| {
                let principal = self.authorize(&request, binding)?;
                let hash = request.digest(&principal)?;
                request.lookup_receipt(db, &hash)
            },
        )
    }

    fn checked_request(&self, bytes: &[u8]) -> Result<Request> {
        let request = Request::parse(bytes)?;
        let environment = self.host.application.environment;
        if environment == Environment::Production {
            return Err(permission_denied());
        }
        if request.environment_id != environment.id() {
            return Err(MigrationError::new(
                ErrorCode::EnvironmentMismatch,
                "wrong command environment",
            ));
        }
        Ok(request)
    }

    fn authorize(&self, request: &Request, binding: &Binding) -> Result<CommandPrincipal> {
        let bound = &binding.descriptor;
        if binding.verified_schema_version != SCHEMA
            || self.project.project_id != bound.project_id
            || request.project_id != bound.project_id
        {
            return Err(scope_mismatch("wrong command project or schema"));
        }
        let principal = (self.authorize)(CommandAccess {
            environment: self.host.application.environment,
            project_id: &bound.project_id,
            registration_id: &bound.registration_id,
            generation: bound.generation,
            command_id: &request.command_id,
            target: request.body.target(),
        })
        .filter(|caller| identifier(&caller.id))
        .ok_or_else(permission_denied)?;

        // The operator rename has an EditOperation. Codex content writes need
        // their own approved preview and revision path before being enabled.
        if matches!(request.body, CommandBody::RenameDocument(_))
            && principal.source != CommandSource::User
        {
            return Err(permission_denied());
        }
        Ok(principal)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireRequest<'a> {
    schema_version: u32,
    environment_id: String,
    project_id: String,
    command_id: String,
    command_type: String,
    #[serde(borrow)]
    payload: &'a RawValue,
    #[serde(borrow)]
    transport: Option<&'a RawValue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SummaryPayload {}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RenamePayload {
    document_id: String,
    session_id: String,
    expected_revision: i64,
    title: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TransportMetadata {
    #[serde(rename = "timestamp_ms")]
    _timestamp: Option<u64>,
    #[serde(rename = "retry_count")]
    _retry_count: Option<u32>,
}

enum CommandBody {
    ProjectSummary,
    RenameDocument(RenamePayload),
}

impl CommandBody {
    fn name(&self) -> &'static str {
        match self {
            Self::ProjectSummary => "project.summary",
            Self::RenameDocument(_) => "document.rename",
        }
    }

    fn target(&self) -> CommandTarget<'_> {
        match self {
            Self::ProjectSummary => CommandTarget::ProjectSummary,
            Self::RenameDocument(payload) => CommandTarget::RenameDocument {
                document_id: &payload.document_id,
                session_id: &payload.session_id,
                expected_revision: payload.expected_revision,
                title: &payload.title,
            },
        }
    }
}

struct Request {
    environment_id: String,
    project_id: String,
    command_id: String,
    body: CommandBody,
}

impl Request {
    fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > 64 * 1024 {
            return Err(invalid_command());
        }
        let wire: WireRequest<'_> = parse_object(bytes)?;
        if wire.schema_version != 1
            || !identifier(&wire.environment_id)
            || !identifier(&wire.project_id)
            || !identifier(&wire.command_id)
        {
            return Err(invalid_command());
        }
        let payload = wire.payload.get().as_bytes();
        let body = match wire.command_type.as_str() {
            "project.summary" => {
                let _: SummaryPayload = parse_object(payload)?;
                CommandBody::ProjectSummary
            }
            "document.rename" => {
                let rename: RenamePayload = parse_object(payload)?;
                if !identifier(&rename.document_id)
                    || !identifier(&rename.session_id)
                    || !(1..=MAX_REVISION).contains(&rename.expected_revision)
                    || !valid_title(&rename.title)
                {
                    return Err(invalid_command());
                }
                CommandBody::RenameDocument(rename)
            }
            _ => return Err(invalid_command()),
        };
        if let Some(transport) = wire.transport {
            let _: TransportMetadata = parse_object(transport.get().as_bytes())?;
        }
        Ok(Self {
            environment_id: wire.environment_id,
            project_id: wire.project_id,
            command_id: wire.command_id,
            body,
        })
    }

    fn digest(&self, principal: &CommandPrincipal) -> Result<String> {
        let payload = match &self.body {
            CommandBody::ProjectSummary => json!({}),
            CommandBody::RenameDocument(payload) => json!(payload),
        };
        let canonical = serde_jcs::to_vec(&json!({
            "schema_version": 1,
            "environment_id": self.environment_id,
            "project_id": self.project_id,
            "command_id": self.command_id,
            "command_type": self.body.name(),
            "payload": payload,
            "actor": { "id": principal.id, "source": principal.source.as_str() },
        }))
        .map_err(|_| invalid_command())?;
        Ok(lineage::sha256(&canonical))
    }

    fn lookup_receipt(&self, db: &Connection, hash: &str) -> Result<Option<CommandReply>> {
        let existing = db
            .query_row(
                "SELECT request_hash, result_json, result_schema_version
             FROM command_receipts
             WHERE environment_id=?1 AND project_id=?2 AND command_id=?3",
                params![self.environment_id, self.project_id, self.command_id],
                |row| Ok((row.get::<_, String>(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .code(SQL)?;
        let Some((sealed_hash, result_json, result_schema_version)) = existing else {
            return Ok(None);
        };
        if sealed_hash != hash {
            return Err(MigrationError::new(
                ErrorCode::IdempotencyKeyReused,
                "command ID already has a different request",
            ));
        }
        Ok(Some(CommandReply {
            result_json,
            result_schema_version,
            replayed: true,
        }))
    }

    fn apply(
        &self,
        tx: &Transaction<'_>,
        principal: &CommandPrincipal,
        hash: &str,
    ) -> Result<CommandReply> {
        let now = timestamp()?;
        let transaction_id = new_operation_id()?;
        let (result, edit) = match &self.body {
            CommandBody::ProjectSummary => {
                let summary = super::project::project_info(tx, &self.project_id)?;
                (
                    json!({"name": summary.name, "updated_at": summary.updated_at}),
                    None,
                )
            }
            CommandBody::RenameDocument(payload) => {
                let edit = PlannedRename::prepare(tx, self, payload, now)?;
                (edit.result(), Some(edit))
            }
        };
        let result_json = serde_json::to_string(&result).code(SQL)?;
        tx.execute(
            "INSERT INTO command_receipts (environment_id, project_id, command_id, session_id,
                command_type, request_hash, result_json, result_schema_version, transaction_id,
                operation_group_id, operation_id, completed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?9, ?10, ?11)",
            params![
                self.environment_id,
                self.project_id,
                self.command_id,
                edit.as_ref().map(|edit| &edit.payload.session_id),
                self.body.name(),
                hash,
                result_json,
                transaction_id,
                edit.as_ref().map(|edit| &edit.group_id),
                edit.as_ref().map(|edit| &edit.operation_id),
                now,
            ],
        )
        .code(SQL)?;
        if let Some(edit) = edit {
            edit.apply(tx, self, principal, &transaction_id, now)?;
        }
        Ok(CommandReply {
            result_json,
            result_schema_version: 1,
            replayed: false,
        })
    }
}

struct PlannedRename<'a> {
    payload: &'a RenamePayload,
    old_title: String,
    next_revision: i64,
    updated_at: i64,
    sequence_no: i64,
    group_id: String,
    operation_id: String,
}

impl<'a> PlannedRename<'a> {
    fn prepare(
        tx: &Transaction<'_>,
        request: &Request,
        payload: &'a RenamePayload,
        now: i64,
    ) -> Result<Self> {
        let session = tx
            .query_row(
                "SELECT s.document_id, s.status, s.lease_expires_at,
               s.variant_id IS NULL OR EXISTS (
                   SELECT 1 FROM content_variants v
                   JOIN story_nodes n ON n.id=v.node_id
                   JOIN works w ON w.id=n.work_id
                   JOIN documents d ON d.id=s.document_id AND d.work_id=w.id
                   WHERE v.id=s.variant_id AND w.project_id=s.project_id
                     AND v.deleted_at IS NULL AND n.deleted_at IS NULL AND w.deleted_at IS NULL
               )
             FROM edit_sessions s
             WHERE s.id=?1 AND s.environment_id=?2 AND s.project_id=?3",
                params![
                    payload.session_id,
                    request.environment_id,
                    request.project_id
                ],
                |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                        row.get::<_, bool>(3)?,
                    ))
                },
            )
            .optional()
            .code(SQL)?;
        let Some((document_id, status, expires_at, active_variant)) = session else {
            return Err(session_not_open());
        };
        if status != "open" || expires_at.is_some_and(|expires| expires <= now) || !active_variant {
            return Err(session_not_open());
        }
        if document_id.as_deref() != Some(payload.document_id.as_str()) {
            return Err(scope_mismatch("session does not edit this document"));
        }

        let target = tx
            .query_row(
                "SELECT d.title, d.revision, d.updated_at
             FROM documents d
             JOIN works w ON w.id=d.work_id
             JOIN projects p ON p.id=w.project_id
             WHERE d.id=?1 AND p.id=?2 AND d.deleted_at IS NULL
               AND w.deleted_at IS NULL AND p.deleted_at IS NULL",
                params![payload.document_id, request.project_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()
            .code(SQL)?;
        let Some((old_title, revision, updated_at)) = target else {
            return Err(MigrationError::new(
                ErrorCode::TargetNotFound,
                "document is not active in this project",
            ));
        };
        if revision != payload.expected_revision {
            return Err(revision_conflict());
        }
        if old_title == payload.title {
            return Err(MigrationError::new(
                ErrorCode::CommandInvalid,
                "document title is already current",
            ));
        }
        let next_revision = revision
            .checked_add(1)
            .filter(|value| *value <= MAX_REVISION)
            .ok_or_else(revision_conflict)?;
        let max_sequence: i64 = tx
            .query_row(
                "SELECT coalesce(max(sequence_no),0) FROM edit_operations WHERE session_id=?1",
                [&payload.session_id],
                |row| row.get(0),
            )
            .code(SQL)?;
        let sequence_no = max_sequence
            .checked_add(1)
            .ok_or_else(|| MigrationError::new(SQL, "session operation sequence exhausted"))?;
        Ok(Self {
            payload,
            old_title,
            next_revision,
            updated_at: now.max(updated_at),
            sequence_no,
            group_id: new_operation_id()?,
            operation_id: new_operation_id()?,
        })
    }

    fn result(&self) -> Value {
        json!({
            "document_id": self.payload.document_id,
            "title": self.payload.title,
            "revision": self.next_revision,
        })
    }

    fn apply(
        self,
        tx: &Transaction<'_>,
        request: &Request,
        principal: &CommandPrincipal,
        transaction_id: &str,
        now: i64,
    ) -> Result<()> {
        let changed = tx
            .execute(
                "UPDATE documents SET title=?1, revision=?2, updated_at=?3
             WHERE id=?4 AND revision=?5 AND deleted_at IS NULL
               AND EXISTS (SELECT 1 FROM works w WHERE w.id=documents.work_id
                   AND w.project_id=?6 AND w.deleted_at IS NULL)",
                params![
                    self.payload.title,
                    self.next_revision,
                    self.updated_at,
                    self.payload.document_id,
                    self.payload.expected_revision,
                    request.project_id,
                ],
            )
            .code(SQL)?;
        if changed != 1 {
            return Err(revision_conflict());
        }
        let forward = serde_json::to_string(&json!({"title": self.payload.title})).code(SQL)?;
        let inverse = serde_json::to_string(&json!({"title": self.old_title})).code(SQL)?;
        #[cfg(test)]
        if let Some(fault) = EDIT_OPERATION_FAULT.with(std::cell::Cell::take) {
            let trigger = match fault {
                EditOperationFault::RejectInsert =>
                    "CREATE TEMP TRIGGER synthetic_edit_failure BEFORE INSERT ON main.edit_operations
                     BEGIN SELECT raise(ABORT,'synthetic edit log failure'); END;",
                EditOperationFault::OmitPrimary =>
                    "CREATE TEMP TRIGGER synthetic_edit_failure BEFORE INSERT ON main.edit_operations
                     BEGIN SELECT raise(IGNORE); END;",
            };
            tx.execute_batch(trigger).code(SQL)?;
        }
        tx.execute(
            "INSERT INTO edit_operations (id, environment_id, project_id, session_id, transaction_id,
                operation_group_id, sequence_no, target_type, target_id, operation_type,
                operation_data_json, inverse_data_json, source, command_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'document', ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                self.operation_id, request.environment_id, request.project_id, self.payload.session_id,
                transaction_id, self.group_id, self.sequence_no, self.payload.document_id,
                request.body.name(), forward, inverse, principal.source.as_str(), request.command_id, now,
            ],
        ).code(SQL)?;
        Ok(())
    }
}

impl WindowsProjectHost {
    /// Opt the synthetic schema-4 host into the typed package recovery trial.
    pub(super) fn with_inline_rename_recovery(mut self) -> Result<Self> {
        if self.application.environment == Environment::Production
            || self.release.maximum_schema != SCHEMA
        {
            return Err(super::invalid(
                "inline rename recovery requires a nonproduction schema-4 host",
            ));
        }
        self.capture_commands = super::relocate::CommandHistory::InlineDocumentRenames;
        Ok(self)
    }
}

/// Prove that every command payload in this snapshot has the inline meaning
/// defined by document.rename v1. Never resolve strings in a title as paths.
pub(super) fn verify_inline_rename_history(
    db: &Connection,
    context: &crate::MigrationContext,
) -> Result<()> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Title {
        title: String,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct RenameResult {
        document_id: String,
        title: String,
        revision: i64,
    }
    let unsupported = || super::invalid("capture cannot prove inline document.rename history");
    let schema: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .code(SQL)?;
    if context.environment == Environment::Production || schema != SCHEMA {
        return Err(unsupported());
    }
    let (receipts, operations, orphan_session): (i64, i64, bool) = db.query_row(
        "SELECT (SELECT count(*) FROM command_receipts), (SELECT count(*) FROM edit_operations),
                EXISTS(SELECT 1 FROM edit_sessions s WHERE NOT EXISTS
                    (SELECT 1 FROM edit_operations o WHERE o.session_id=s.id))",
        [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ).code(SQL)?;
    if receipts == 0 || operations != receipts || orphan_session {
        return Err(unsupported());
    }
    // The unique receipt.operation_id and operation.id make this join one-to-one.
    // Comparing the matched row count with *both* tables rejects unrelated rows.
    let mut query = db
        .prepare(
            "SELECT o.target_id, r.result_json, o.operation_data_json, o.inverse_data_json,
                d.revision, d.title
           FROM command_receipts r
           JOIN edit_operations o ON o.id=r.operation_id AND o.command_id=r.command_id
                AND o.environment_id=r.environment_id AND o.project_id=r.project_id
                AND o.session_id=r.session_id AND o.transaction_id=r.transaction_id
                AND o.operation_group_id=r.operation_group_id AND o.operation_type=r.command_type
           JOIN edit_sessions s ON s.id=o.session_id AND s.environment_id=o.environment_id
                AND s.project_id=o.project_id AND s.document_id=o.target_id
           JOIN documents d ON d.id=o.target_id JOIN works w ON w.id=d.work_id
          WHERE r.environment_id=?1 AND r.project_id=?2 AND w.project_id=r.project_id
            AND r.command_type='document.rename' AND r.result_schema_version=1
            AND o.source='user' AND o.target_type='document' AND o.status='applied'
            AND o.created_at=r.completed_at AND o.inverse_data_json IS NOT NULL
            AND json(s.metadata_json)='{}'
            AND (s.variant_id IS NULL OR EXISTS (
                 SELECT 1 FROM content_variants v JOIN story_nodes n ON n.id=v.node_id
                  WHERE v.id=s.variant_id AND n.work_id=d.work_id))",
        )
        .code(SQL)?;
    let mut rows = query
        .query(params![context.environment.id(), context.project_id])
        .code(SQL)?;
    let mut matched = 0;
    while let Some(row) = rows.next().code(SQL)? {
        let target: String = row.get(0).code(SQL)?;
        let result: String = row.get(1).code(SQL)?;
        let forward: String = row.get(2).code(SQL)?;
        let inverse: String = row.get(3).code(SQL)?;
        let document_revision: i64 = row.get(4).code(SQL)?;
        let result: RenameResult = parse_object(result.as_bytes()).map_err(|_| unsupported())?;
        let forward: Title = parse_object(forward.as_bytes()).map_err(|_| unsupported())?;
        let inverse: Title = parse_object(inverse.as_bytes()).map_err(|_| unsupported())?;
        if result.document_id != target
            || result.title != forward.title
            || !(2..=MAX_REVISION).contains(&result.revision)
            || result.revision > document_revision
            || (result.revision == document_revision
                && result.title != row.get::<_, String>(5).code(SQL)?)
            || !valid_title(&forward.title)
            || forward.title == inverse.title
        {
            return Err(unsupported());
        }
        matched += 1;
    }
    if matched != receipts {
        return Err(unsupported());
    }
    Ok(())
}

fn parse_object<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T> {
    if bytes.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
        return Err(invalid_command());
    }
    serde_json::from_slice(bytes).map_err(|_| invalid_command())
}

fn identifier(value: &str) -> bool {
    !value.is_empty() && value.trim() == value && !value.chars().any(char::is_control)
}

fn invalid_command() -> MigrationError {
    MigrationError::new(
        ErrorCode::CommandInvalid,
        "invalid or unsupported command envelope",
    )
}

fn permission_denied() -> MigrationError {
    MigrationError::new(
        ErrorCode::CommandPermissionDenied,
        "current command permission is absent",
    )
}

fn scope_mismatch(detail: &'static str) -> MigrationError {
    MigrationError::new(ErrorCode::TargetScopeMismatch, detail)
}

fn session_not_open() -> MigrationError {
    MigrationError::new(
        ErrorCode::SessionNotOpen,
        "edit session is not open in the current project",
    )
}

fn revision_conflict() -> MigrationError {
    MigrationError::new(
        ErrorCode::RevisionConflict,
        "document revision is stale or exhausted",
    )
}
