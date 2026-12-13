//! D10 uncommitted buffers for real screenplay Documents and ContentVariants.
//! Checkpoints are not Revisions; recovering one appends pre/post history.
use crate::{
    ids,
    save::{Command, Effect, require_one, sql_error},
    screenplay::{self, Line, Snapshot},
    variants::{self, Variant},
};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
const SCHEMA: &str = "vss.creative-draft.v1";
const STAGE: &str = "creative.checkpoint.stage";
const INVALID: &str = "RECOVERY_INVALID";
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Body {
    Screenplay {
        work_id: String,
        document_id: String,
        expected_revision: i64,
        lines: Vec<Line>,
    },
    Variant {
        work_id: String,
        node_id: String,
        variant_id: String,
        expected_revision: i64,
        expected_block_revision: i64,
        text: String,
        copy_on_write: bool,
    },
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Stage {
    pub project_id: String,
    pub body: Body,
    pub command_id: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Buffer {
    schema: String,
    actor_id: String,
    project_id: String,
    title: String,
    base_hash: String,
    body: Body,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Draft {
    pub id: String,
    pub hash: String,
    pub entity_type: String,
    pub target_id: String,
    pub base_revision: i64,
    pub title: String,
    pub body: Body,
    pub created_at: i64,
    pub can_restore: bool,
    pub can_discard: bool,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Resolve {
    pub project_id: String,
    pub checkpoint_id: String,
    pub hash: String,
    pub entity_type: String,
    pub target_id: String,
    pub base_revision: i64,
    pub mode: String,
    pub command_id: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Resolution {
    pub checkpoint_id: String,
    pub entity_type: String,
    pub target_id: String,
    pub revision: Option<i64>,
}
pub(crate) enum Current {
    Screenplay(Snapshot),
    Variant(Variant),
}
impl Current {
    fn hash(&self) -> String {
        digest(&match self {Self::Screenplay(s)=>json!(s),Self::Variant(v)=>json!({"project_id":v.project_id,"work_id":v.work_id,"node_id":v.node_id,"variant_id":v.id,"revision":v.revision,"block_id":v.block_id,"block_revision":v.block_revision,"text":v.text,"reference":v.reference,"owner_variant_id":v.owner_variant_id})}.to_string())
    }
    fn revision(&self) -> i64 {
        match self {
            Self::Screenplay(s) => s.revision,
            Self::Variant(v) => v.revision,
        }
    }
    fn title(&self) -> &str {
        match self {
            Self::Screenplay(s) => &s.title,
            Self::Variant(v) => &v.name,
        }
    }
    fn target(&self) -> (&str, &str) {
        match self {
            Self::Screenplay(s) => ("document", &s.document_id),
            Self::Variant(v) => ("content_variant", &v.id),
        }
    }
    fn start(&self, command: &Command<'_>, tx: &Transaction<'_>, now: i64) -> Result<(), String> {
        match self {
            Self::Screenplay(s) => command.start(tx, &s.work(), now),
            Self::Variant(v) => command.start_variant(tx, &v.id, now),
        }
    }
    fn finish(
        self,
        command: Command<'_>,
        tx: Transaction<'_>,
        now: i64,
        effect: Effect,
    ) -> Result<(), String> {
        match self {
            Self::Screenplay(s) => command.finish(tx, &s.work(), now, effect),
            Self::Variant(v) => command.finish_variant(tx, &v.id, now, effect),
        }
    }
    fn capture(
        &self,
        tx: &Transaction<'_>,
        transaction: &str,
        kind: &str,
        now: i64,
    ) -> Result<(), String> {
        match self {
            Self::Screenplay(s) => screenplay::capture(tx, s, transaction, now, kind),
            Self::Variant(v) => variants::capture(tx, v, transaction, kind, now),
        }
    }
    fn json(&self) -> Value {
        match self {
            Self::Screenplay(s) => json!(s),
            Self::Variant(v) => json!(v),
        }
    }
}
impl Body {
    fn target(&self) -> (&str, &str) {
        match self {
            Self::Screenplay { document_id, .. } => ("document", document_id),
            Self::Variant { variant_id, .. } => ("content_variant", variant_id),
        }
    }
    fn expected(&self) -> i64 {
        match self {
            Self::Screenplay {
                expected_revision, ..
            }
            | Self::Variant {
                expected_revision, ..
            } => *expected_revision,
        }
    }
    fn work(&self) -> &str {
        match self {
            Self::Screenplay { work_id, .. } | Self::Variant { work_id, .. } => work_id,
        }
    }
    fn load(&self, db: &Connection, project: &str) -> Result<Current, String> {
        match self {
            Self::Screenplay {
                work_id,
                document_id,
                lines,
                ..
            } => {
                screenplay::validate(lines)?;
                let s = screenplay::get(db, project, document_id)?;
                if &s.work_id != work_id {
                    return Err("COMMAND_PERMISSION_DENIED".into());
                }
                screenplay::validate_sources(db, document_id, lines)?;
                Ok(Current::Screenplay(s))
            }
            Self::Variant {
                work_id,
                node_id,
                variant_id,
                ..
            } => {
                let v = variants::get(db, project, work_id, variant_id)?;
                if &v.node_id != node_id {
                    return Err("COMMAND_PERMISSION_DENIED".into());
                }
                Ok(Current::Variant(v))
            }
        }
    }
    fn matches(&self, current: &Current) -> bool {
        self.expected() == current.revision()
            && match (self, current) {
                (Self::Screenplay { document_id, .. }, Current::Screenplay(s)) => {
                    document_id == &s.document_id
                }
                (
                    Self::Variant {
                        variant_id,
                        expected_block_revision,
                        ..
                    },
                    Current::Variant(v),
                ) => variant_id == &v.id && *expected_block_revision == v.block_revision,
                _ => false,
            }
    }
    fn changed(&self, current: &Current) -> bool {
        match (self, current) {
            (Self::Screenplay { lines, .. }, Current::Screenplay(s)) => lines != &s.lines,
            (
                Self::Variant {
                    text,
                    copy_on_write,
                    ..
                },
                Current::Variant(v),
            ) => text != &v.text || *copy_on_write,
            _ => true,
        }
    }
    fn validate(&self, db: &Connection, current: &Current) -> Result<(), String> {
        if !ids::valid_id(self.work())
            || !ids::valid_id(self.target().1)
            || !(1..serde_jcs::MAX_SAFE_INTEGER as i64).contains(&self.expected())
        {
            return Err("COMMAND_INVALID".into());
        }
        if !self.matches(current) {
            return Err("REVISION_CONFLICT".into());
        }
        if let (Self::Screenplay { lines, .. }, Current::Screenplay(s)) = (self, current) {
            screenplay::validate_cast(db, &s.project_id, lines, &s.lines)?;
        }
        if let (Self::Variant { copy_on_write, .. }, Current::Variant(v)) = (self, current) {
            if v.reference && !*copy_on_write {
                return Err("READ_ONLY".into());
            }
            if !v.reference && *copy_on_write {
                return Err(INVALID.into());
            }
        }
        Ok(())
    }
    fn apply(
        &self,
        tx: &Transaction<'_>,
        current: &Current,
        group: &str,
        now: i64,
    ) -> Result<Current, String> {
        self.validate(tx, current)?;
        match (self, current) {
            (Self::Screenplay { lines, .. }, Current::Screenplay(s)) => Ok(Current::Screenplay(
                screenplay::replace(tx, s, lines, &s.lines, group, now)?,
            )),
            (
                Self::Variant {
                    text,
                    copy_on_write,
                    ..
                },
                Current::Variant(v),
            ) => Ok(Current::Variant(variants::apply(
                tx,
                v,
                text,
                *copy_on_write,
                group,
                now,
            )?)),
            _ => Err(INVALID.into()),
        }
    }
}
fn digest(raw: &str) -> String {
    format!("{:x}", Sha256::digest(raw.as_bytes()))
}
fn valid_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn key(kind: &str, id: &str) -> String {
    format!("{STAGE}:{kind}:{id}")
}
fn payload(body: &Body) -> Value {
    let (kind, id) = body.target();
    json!({"document_id":(kind=="document").then_some(id),"variant_id":(kind=="content_variant").then_some(id),"body":body})
}
struct Stored {
    draft: Draft,
    buffer: Buffer,
    linked: bool,
}
fn stored(
    db: &Connection,
    project: &str,
    actor: &str,
    id: Option<&str>,
) -> Result<Vec<Stored>, String> {
    let mut query=db.prepare("SELECT c.id,c.entity_type,c.entity_id,c.base_revision,c.buffer_json,c.buffer_hash,c.updated_at,c.idempotency_key,c.payload_schema_version,c.checkpoint_no,
 ((c.entity_type='document' AND s.document_id=c.entity_id AND s.variant_id IS NULL) OR(c.entity_type='content_variant' AND s.variant_id=c.entity_id AND s.document_id IS NULL)) AND s.status='closed'
 FROM save_checkpoints c LEFT JOIN edit_sessions s ON s.id=c.session_id AND s.project_id=c.project_id AND s.environment_id=c.environment_id
 WHERE c.environment_id='development' AND c.project_id=?1 AND c.status='available' AND (?2 IS NULL OR c.id=?2)
 AND (c.entity_type='content_variant' OR(c.entity_type='document' AND EXISTS(SELECT 1 FROM documents d WHERE d.id=c.entity_id AND d.editor_type='screenplay')))
 ORDER BY c.updated_at DESC,c.id").map_err(sql_error)?;
    let mut rows = query.query(params![project, id]).map_err(sql_error)?;
    let mut result = vec![];
    while let Some(row) = rows.next().map_err(sql_error)? {
        let id: String = row.get(0).map_err(sql_error)?;
        let kind: String = row.get(1).map_err(sql_error)?;
        let target: String = row.get(2).map_err(sql_error)?;
        let base: i64 = row.get(3).map_err(sql_error)?;
        let raw: String = row.get(4).map_err(sql_error)?;
        let hash: String = row.get(5).map_err(sql_error)?;
        if !ids::valid_id(&id)
            || !raw.starts_with('{')
            || !valid_hash(&hash)
            || hash != digest(&raw)
            || row.get::<_, i64>(8).map_err(sql_error)? != 1
            || row.get::<_, i64>(9).map_err(sql_error)? != 1
            || !row.get::<_, bool>(10).map_err(sql_error)?
        {
            return Err(INVALID.into());
        }
        let buffer: Buffer = serde_json::from_str(&raw).map_err(|_| INVALID)?;
        if buffer.actor_id != actor {
            return Err("COMMAND_PERMISSION_DENIED".into());
        }
        if buffer.schema != SCHEMA
            || buffer.project_id != project
            || buffer.body.target() != (kind.as_str(), target.as_str())
            || buffer.body.expected() != base
            || !valid_hash(&buffer.base_hash)
            || row
                .get::<_, Option<String>>(7)
                .map_err(sql_error)?
                .as_deref()
                != Some(key(&kind, &target).as_str())
        {
            return Err(INVALID.into());
        }
        let scoped:bool=if kind=="document"{db.query_row("SELECT EXISTS(SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id WHERE d.id=?1 AND w.id=?2 AND w.project_id=?3)",params![target,buffer.body.work(),project],|r|r.get(0))}else{db.query_row("SELECT EXISTS(SELECT 1 FROM content_variants v JOIN story_nodes n ON n.id=v.node_id JOIN works w ON w.id=n.work_id WHERE v.id=?1 AND w.id=?2 AND w.project_id=?3)",params![target,buffer.body.work(),project],|r|r.get(0))}.map_err(sql_error)?;
        if !scoped {
            return Err("COMMAND_PERMISSION_DENIED".into());
        }
        let proof:Option<String>=db.query_row("SELECT r.command_id FROM command_receipts r JOIN edit_operations o ON o.id=r.operation_id AND o.command_id=r.command_id AND o.session_id=r.session_id AND o.transaction_id=r.transaction_id AND o.operation_group_id=r.operation_group_id AND o.project_id=r.project_id AND o.environment_id=r.environment_id WHERE r.project_id=?1 AND r.environment_id='development' AND r.command_type=?2 AND o.operation_type=?2 AND o.target_type=?3 AND o.target_id=?4 AND json_extract(o.operation_data_json,'$.buffer_hash')=?5 AND json_extract(r.result_json,'$.checkpoint_id')=?6 LIMIT 1",params![project,STAGE,kind,target,hash,id],|r|r.get(0)).optional().map_err(sql_error)?;
        let linked = if let Some(command_id) = proof {
            let reply = Command::new(project, actor, &command_id, STAGE, payload(&buffer.body))?
                .replay(db)?
                .ok_or(INVALID)?;
            if reply["checkpoint_id"].as_str() != Some(id.as_str())
                || reply["target_id"].as_str() != Some(target.as_str())
                || reply["entity_type"].as_str() != Some(kind.as_str())
                || reply["base_revision"].as_i64() != Some(base)
            {
                return Err(INVALID.into());
            }
            true
        } else {
            false
        };
        let current = buffer.body.load(db, project);
        let can_discard = current.is_ok();
        let can_restore = linked
            && current
                .as_ref()
                .is_ok_and(|c| buffer.body.validate(db, c).is_ok() && buffer.base_hash == c.hash());
        result.push(Stored {
            draft: Draft {
                id,
                hash,
                entity_type: kind,
                target_id: target,
                base_revision: base,
                title: buffer.title.clone(),
                body: buffer.body.clone(),
                created_at: row.get(6).map_err(sql_error)?,
                can_restore,
                can_discard,
            },
            buffer,
            linked,
        });
    }
    Ok(result)
}
/// Archiving a work must not hide an outstanding script or variant draft.
/// Count by the native owner chain, never by the title or untrusted buffer.
pub(crate) fn has_work_drafts(db: &Connection, project: &str, work: &str) -> Result<bool, String> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM save_checkpoints c
         JOIN works w ON w.id=?2 AND w.project_id=c.project_id
         WHERE c.environment_id='development' AND c.project_id=?1 AND c.status='available'
           AND ((c.entity_type='document' AND EXISTS(
                 SELECT 1 FROM documents d WHERE d.id=c.entity_id AND d.work_id=w.id))
             OR (c.entity_type='content_variant' AND EXISTS(
                 SELECT 1 FROM content_variants v JOIN story_nodes n ON n.id=v.node_id
                 WHERE v.id=c.entity_id AND n.work_id=w.id))))",
        params![project, work],
        |row| row.get(0),
    )
    .map_err(sql_error)
}

pub(crate) fn pending(db: &Connection, project: &str, actor: &str) -> Result<Vec<Draft>, String> {
    stored(db, project, actor, None).map(|rows| rows.into_iter().map(|r| r.draft).collect())
}
pub(crate) fn stage(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: &Stage,
) -> Result<(), String> {
    if request.project_id != project {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    let command = Command::new(
        project,
        actor,
        &request.command_id,
        STAGE,
        payload(&request.body),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let (kind, target) = request.body.target();
    if let Some(reply) = command.replay(&tx)? {
        if reply["target_id"].as_str() != Some(target)
            || reply["entity_type"].as_str() != Some(kind)
            || reply["base_revision"].as_i64() != Some(request.body.expected())
        {
            return Err(INVALID.into());
        }
        let retained=match reply.get("checkpoint_id") {
            Some(Value::Null)=>true,
            Some(Value::String(id))=>ids::valid_id(id)&&tx.query_row("SELECT EXISTS(SELECT 1 FROM save_checkpoints c JOIN edit_sessions s ON s.id=c.session_id AND s.project_id=c.project_id AND s.environment_id=c.environment_id WHERE c.id=?1 AND c.project_id=?2 AND c.environment_id='development' AND c.entity_type=?3 AND c.entity_id=?4 AND c.base_revision=?5 AND s.status='closed')",params![id,project,kind,target,request.body.expected()],|r|r.get::<_,bool>(0)).map_err(sql_error)?,
            _=>false,
        };
        if !retained {
            return Err(INVALID.into());
        }
        tx.commit().map_err(sql_error)?;
        return Ok(());
    }
    let current = request.body.load(&tx, project)?;
    request.body.validate(&tx, &current)?;
    let previous = stored(&tx, project, actor, None)?
        .into_iter()
        .find(|r| r.draft.entity_type == kind && r.draft.target_id == target);
    if previous.as_ref().is_some_and(|p| {
        !p.linked || p.buffer.base_hash != current.hash() || !p.buffer.body.matches(&current)
    }) {
        return Err("RECOVERY_PENDING".into());
    }
    let now = ids::now_ms();
    current.start(&command, &tx, now)?;
    let mut checkpoint = previous.as_ref().map(|p| p.draft.id.clone());
    let mut hash = None;
    if !request.body.changed(&current) {
        if let Some(previous) = &previous {
            terminal(&tx, project, &previous.draft, "expired", None, now)?;
        }
    } else {
        let raw = serde_json::to_string(&Buffer {
            schema: SCHEMA.into(),
            actor_id: actor.into(),
            project_id: project.into(),
            title: current.title().into(),
            base_hash: current.hash(),
            body: request.body.clone(),
        })
        .map_err(|_| INVALID)?;
        let sealed = digest(&raw);
        if let Some(previous) = &previous {
            require_one(tx.execute("UPDATE save_checkpoints SET buffer_json=?1,buffer_hash=?2,updated_at=max(updated_at,?3) WHERE id=?4 AND status='available' AND buffer_hash=?5",params![raw,sealed,now,previous.draft.id,previous.draft.hash]))?;
        } else {
            let id = ids::new_id()?;
            require_one(tx.execute("INSERT INTO save_checkpoints(id,environment_id,project_id,session_id,checkpoint_no,entity_type,entity_id,base_revision,buffer_json,buffer_hash,idempotency_key,created_at,updated_at) VALUES(?1,'development',?2,?3,1,?4,?5,?6,?7,?8,?9,?10,?10)",params![id,project,command.session(),kind,target,current.revision(),raw,sealed,key(kind,target),now]))?;
            checkpoint = Some(id);
        }
        hash = Some(sealed);
    }
    let effect = Effect {
        result: json!({"checkpoint_id":checkpoint,"entity_type":kind,"target_id":target,"base_revision":current.revision()}),
        forward: json!({"checkpoint_id":checkpoint,"buffer_hash":hash}),
        inverse: json!({"previous_hash":previous.map(|p|p.draft.hash)}),
        group: ids::new_id()?,
    };
    current.finish(command, tx, now, effect)
}
fn terminal(
    tx: &Transaction<'_>,
    project: &str,
    draft: &Draft,
    status: &str,
    transaction: Option<&str>,
    now: i64,
) -> Result<(), String> {
    require_one(tx.execute("UPDATE save_checkpoints SET status=?1,idempotency_key=NULL,updated_at=max(updated_at,?2),consumed_at=CASE WHEN ?1='consumed' THEN max(updated_at,?2) END,recovery_transaction_id=?3 WHERE id=?4 AND project_id=?5 AND environment_id='development' AND entity_type=?6 AND entity_id=?7 AND base_revision=?8 AND status='available' AND buffer_hash=?9",params![status,now,transaction,draft.id,project,draft.entity_type,draft.target_id,draft.base_revision,draft.hash]))
}
pub(crate) fn retire(
    tx: &Transaction<'_>,
    project: &str,
    actor: &str,
    before: &Current,
    now: i64,
) -> Result<(), String> {
    for stored in stored(tx, project, actor, None)? {
        if stored.draft.entity_type == before.target().0
            && stored.draft.target_id == before.target().1
            && stored.buffer.base_hash == before.hash()
            && stored.buffer.body.matches(before)
        {
            terminal(tx, project, &stored.draft, "expired", None, now)?;
        }
    }
    Ok(())
}
pub(crate) fn resolve(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: &Resolve,
) -> Result<Resolution, String> {
    if request.project_id != project
        || !ids::valid_id(&request.checkpoint_id)
        || !ids::valid_id(&request.target_id)
        || !valid_hash(&request.hash)
        || !["document", "content_variant"].contains(&request.entity_type.as_str())
        || !["restore", "discard"].contains(&request.mode.as_str())
    {
        return Err("COMMAND_INVALID".into());
    }
    let kind = if request.mode == "restore" {
        "creative.recover"
    } else {
        "creative.discard"
    };
    let command = Command::new(
        project,
        actor,
        &request.command_id,
        kind,
        json!({"document_id":(request.entity_type=="document").then_some(&request.target_id),"variant_id":(request.entity_type=="content_variant").then_some(&request.target_id),"request":request}),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    if let Some(reply) = command.replay(&tx)? {
        let result: Resolution = serde_json::from_value(reply).map_err(|_| INVALID)?;
        if result.checkpoint_id != request.checkpoint_id
            || result.entity_type != request.entity_type
            || result.target_id != request.target_id
        {
            return Err(INVALID.into());
        }
        tx.commit().map_err(sql_error)?;
        return Ok(result);
    }
    let row = stored(&tx, project, actor, Some(&request.checkpoint_id))?
        .pop()
        .ok_or("RECOVERY_NOT_FOUND")?;
    let draft = &row.draft;
    if draft.hash != request.hash
        || draft.entity_type != request.entity_type
        || draft.target_id != request.target_id
        || draft.base_revision != request.base_revision
    {
        return Err("REVISION_CONFLICT".into());
    }
    let before = row.buffer.body.load(&tx, project)?;
    let now = ids::now_ms();
    let group = ids::new_id()?;
    let (current, forward, inverse, revision) = if request.mode == "restore" {
        if !draft.can_restore {
            return Err("REVISION_CONFLICT".into());
        }
        before.capture(&tx, command.transaction(), "pre_restore", now)?;
        let after = row.buffer.body.apply(&tx, &before, &group, now)?;
        after.capture(&tx, command.transaction(), "post_restore", now)?;
        terminal(
            &tx,
            project,
            draft,
            "consumed",
            Some(command.transaction()),
            now,
        )?;
        let revision = Some(after.revision());
        let forward = json!({"checkpoint_id":draft.id,"snapshot":after.json()});
        let inverse = json!({"snapshot":before.json()});
        (after, forward, inverse, revision)
    } else {
        terminal(&tx, project, draft, "discarded", None, now)?;
        (
            before,
            json!({"checkpoint_id":draft.id,"status":"discarded"}),
            json!({"checkpoint_id":draft.id,"buffer_hash":draft.hash}),
            None,
        )
    };
    let result = Resolution {
        checkpoint_id: draft.id.clone(),
        entity_type: draft.entity_type.clone(),
        target_id: draft.target_id.clone(),
        revision,
    };
    current.start(&command, &tx, now)?;
    current.finish(
        command,
        tx,
        now,
        Effect {
            result: json!(result),
            forward,
            inverse,
            group,
        },
    )?;
    Ok(result)
}
#[cfg(test)]
#[path = "creative_recovery_tests.rs"]
mod tests;
