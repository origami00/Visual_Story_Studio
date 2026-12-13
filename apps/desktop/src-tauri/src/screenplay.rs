//! Standalone and node-owned screenplay persistence over existing D03/D10 tables. All durable
//! identities are native allocations. Browser keys identify occurrences only.
pub(crate) mod node;
use crate::{
    documents, ids,
    manuscripts::Work,
    save::{Command, Effect, require_one, sql_error},
};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
const INVALID: &str = "INVALID_SCRIPT";
const MAX: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;
const KINDS: &[&str] = &[
    "scene_heading",
    "action",
    "character_cue",
    "dialogue",
    "parenthetical",
    "transition",
    "voice_over",
    "off_screen_dialogue",
];
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Scene {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setting: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Speech {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_name_snapshot: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parenthetical: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dialogue_type: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Line {
    pub key: String,
    pub kind: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene: Option<Scene>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speech: Option<Speech>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_keys: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Snapshot {
    pub kind: String,
    pub project_id: String,
    pub work_id: String,
    pub document_id: String,
    pub revision: i64,
    pub title: String,
    pub lines: Vec<Line>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub kind: String,
    pub project_id: String,
    pub work_id: String,
    pub document_id: String,
    pub expected_revision: i64,
    pub command_id: String,
    pub lines: Vec<Line>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Receipt {
    pub kind: String,
    pub project_id: String,
    pub work_id: String,
    pub document_id: String,
    pub command_id: String,
    pub revision: i64,
}
pub(crate) fn valid_line_key(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 256 && !s.contains('\0')
}
fn block_type(kind: &str) -> String {
    format!("vss.screenplay.{kind}.v1")
}
pub(crate) fn validate(lines: &[Line]) -> Result<(), String> {
    let mut keys = HashSet::new();
    if lines.is_empty() || lines.len() > 100_000 {
        return Err(INVALID.into());
    }
    for line in lines {
        if !valid_line_key(&line.key)
            || !keys.insert(&line.key)
            || !KINDS.contains(&line.kind.as_str())
            || line.read_only == Some(true)
        {
            return Err(INVALID.into());
        }
        if let Some(scene) = &line.scene
            && (line.kind != "scene_heading"
                || scene
                    .setting
                    .as_deref()
                    .is_some_and(|s| !["interior", "exterior", "both"].contains(&s)))
        {
            return Err(INVALID.into());
        }
        if let Some(speech) = &line.speech {
            if ![
                "character_cue",
                "dialogue",
                "voice_over",
                "off_screen_dialogue",
            ]
            .contains(&line.kind.as_str())
            {
                return Err(INVALID.into());
            }
            if speech
                .character_id
                .as_deref()
                .is_some_and(|id| !ids::valid_id(id))
            {
                return Err("INVALID_CHARACTER".into());
            }
            if speech.dialogue_type.as_deref().is_some_and(|s| {
                ![
                    "normal",
                    "voice_over",
                    "inner",
                    "phone",
                    "broadcast",
                    "group",
                    "anonymous",
                ]
                .contains(&s)
            }) {
                return Err(INVALID.into());
            }
        }
        if let Some(sources) = &line.source_keys {
            let distinct: HashSet<_> = sources.iter().collect();
            if distinct.len() != sources.len()
                || sources.iter().any(|s| !valid_line_key(s) || s == &line.key)
            {
                return Err("INVALID_SOURCE".into());
            }
        }
    }
    Ok(())
}
fn character_id(line: &Line) -> Option<&str> {
    line.speech.as_ref()?.character_id.as_deref()
}

/// Confirm D06 ownership inside the caller's read or write transaction. The
/// preserved rows must come from a verified snapshot of this same document.
pub(crate) fn validate_cast(
    db: &Connection,
    project: &str,
    lines: &[Line],
    preserved: &[Line],
) -> Result<(), String> {
    if !lines.iter().any(|line| character_id(line).is_some()) {
        return Ok(());
    }
    let old: HashMap<_, _> = preserved
        .iter()
        .filter_map(|line| character_id(line).map(|id| (line.key.as_str(), id)))
        .collect();
    let mut lookup = db
        .prepare_cached("SELECT status<>'archived' AND deleted_at IS NULL FROM characters WHERE id=?1 AND project_id=?2")
        .map_err(sql_error)?;
    let mut known = HashMap::new();
    for line in lines {
        let Some(id) = character_id(line) else {
            continue;
        };
        let available = if let Some(available) = known.get(id) {
            *available
        } else {
            let available: bool = lookup
                .query_row(params![id, project], |row| row.get(0))
                .optional()
                .map_err(sql_error)?
                .ok_or("INVALID_CHARACTER")?;
            known.insert(id, available);
            available
        };
        if !available && old.get(line.key.as_str()).copied() != Some(id) {
            return Err("INVALID_CHARACTER".into());
        }
    }
    Ok(())
}

impl Snapshot {
    pub(crate) fn work(&self) -> Work {
        Work {
            id: self.work_id.clone(),
            document_id: self.document_id.clone(),
            title: self.title.clone(),
            chapters: vec![],
            sectioned: false,
            revision: self.revision,
            updated_at: 0,
        }
    }
}
impl Request {
    fn command<'a>(&'a self, project: &'a str, actor: &str) -> Result<Command<'a>, String> {
        if self.kind != "screenplay"
            || self.project_id != project
            || !ids::valid_id(&self.work_id)
            || !ids::valid_id(&self.document_id)
            || !(1..MAX).contains(&self.expected_revision)
        {
            return Err(INVALID.into());
        }
        validate(&self.lines)?;
        Command::new(
            project,
            actor,
            &self.command_id,
            "screenplay.save",
            json!(self),
        )
    }
    fn receipt(&self) -> Receipt {
        Receipt {
            kind: self.kind.clone(),
            project_id: self.project_id.clone(),
            work_id: self.work_id.clone(),
            document_id: self.document_id.clone(),
            command_id: self.command_id.clone(),
            revision: self.expected_revision + 1,
        }
    }
}
// Return every service-owned historic block too: damaged retained content is
// not silently discarded, and provenance sources remain available after undo.
fn blocks(db: &Connection, document: &str) -> Result<HashMap<String, String>, String> {
    if let Some(owner) = node::binding(db, document)? {
        return node::sources(db, &owner);
    }
    let mut query=db.prepare_cached("SELECT b.id,b.block_type,b.content_json,b.origin_document_id,b.metadata_json,
        t.category,t.is_container,t.schema_version,t.schema_json,
        EXISTS(SELECT 1 FROM content_variant_items WHERE content_block_id=b.id),
        EXISTS(SELECT 1 FROM document_items WHERE standalone_content_block_id=b.id AND document_id<>?1),b.revision
        FROM content_blocks b LEFT JOIN content_block_types t ON t.type_key=b.block_type
        WHERE b.owner_document_id=?1 AND b.deleted_at IS NULL ORDER BY b.rowid").map_err(sql_error)?;
    let mut rows = query.query([document]).map_err(sql_error)?;
    let mut sources = HashMap::new();
    while let Some(row) = rows.next().map_err(sql_error)? {
        let id: String = row.get(0).map_err(sql_error)?;
        let typ: String = row.get(1).map_err(sql_error)?;
        let raw: String = row.get(2).map_err(sql_error)?;
        let metadata: String = row.get(4).map_err(sql_error)?;
        if !raw.trim_start().starts_with('{') {
            return Err(INVALID.into());
        }
        let line: Line = serde_json::from_str(&raw).map_err(|_| INVALID)?;
        validate(std::slice::from_ref(&line))?;
        if !ids::valid_id(&id)
            || typ != block_type(&line.kind)
            || row
                .get::<_, Option<String>>(3)
                .map_err(sql_error)?
                .as_deref()
                != Some(document)
            || serde_json::from_str::<Value>(&metadata).map_err(|_| INVALID)?
                != json!({"vss_screenplay":1})
            || row.get::<_, String>(5).map_err(sql_error)? != "text"
            || row.get::<_, bool>(6).map_err(sql_error)?
            || row.get::<_, i64>(7).map_err(sql_error)? != 1
            || row
                .get::<_, Option<String>>(8)
                .map_err(sql_error)?
                .is_some()
            || row.get::<_, bool>(9).map_err(sql_error)?
            || row.get::<_, bool>(10).map_err(sql_error)?
            || row.get::<_, i64>(11).map_err(sql_error)? != 1
        {
            return Err(INVALID.into());
        }
        sources.insert(line.key, id);
    }
    Ok(sources)
}
pub(crate) fn get(db: &Connection, project: &str, document: &str) -> Result<Snapshot, String> {
    let catalog = documents::list(db, project)?;
    let entry = catalog
        .iter()
        .find(|d| d.document_id == document && d.kind == "screenplay")
        .ok_or("TARGET_NOT_FOUND")?;
    read_catalog_entry(db, project, entry)
}

/// Caller classified this entry against the bound project. Standalone get()
/// validates the full catalog; a project snapshot can reuse its validated entry.
pub(crate) fn read_catalog_entry(
    db: &Connection,
    project: &str,
    entry: &documents::Entry,
) -> Result<Snapshot, String> {
    let document = entry.document_id.as_str();
    // A project reopen executes this query once per script on the same connection.
    // Reuse the statement only. Each execution reads the caller's current snapshot.
    let (revision, settings, sections, links): (i64, String, i64, i64) = db
        .prepare_cached(
            "SELECT d.revision,d.settings_json,
            (SELECT count(*) FROM document_sections WHERE document_id=d.id),
            (SELECT count(*) FROM document_node_links WHERE document_id=d.id)
            FROM documents d JOIN works w ON w.id=d.work_id WHERE d.id=?1 AND w.project_id=?2 AND w.id=?3
            AND w.deleted_at IS NULL AND w.archived_at IS NULL AND d.deleted_at IS NULL",
        )
        .map_err(sql_error)?
        .query_row(params![document, project, entry.work_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .map_err(sql_error)?;
    if settings == node::SETTINGS {
        return node::read(db, project, entry, revision);
    }
    if sections != 0
        || links != 0
        || serde_json::from_str::<Value>(&settings).map_err(|_| INVALID)?
            != json!({"vss_screenplay":1})
    {
        return Err(INVALID.into());
    }
    let _ = blocks(db, document)?;
    let mut query = db
        .prepare_cached(
            "SELECT i.id,i.sort_order,b.content_json,
        (i.item_type='standalone_content' AND i.section_id IS NULL AND i.variant_id IS NULL
         AND i.content_variant_item_id IS NULL AND i.document_node_link_id IS NULL
         AND b.owner_document_id=i.document_id AND b.deleted_at IS NULL
         AND (SELECT count(*) FROM document_items WHERE standalone_content_block_id=b.id)=1) IS TRUE
        FROM document_items i LEFT JOIN content_blocks b ON b.id=i.standalone_content_block_id
        WHERE i.document_id=?1 ORDER BY i.sort_order",
        )
        .map_err(sql_error)?;
    let mut rows = query.query([document]).map_err(sql_error)?;
    let mut lines = vec![];
    while let Some(row) = rows.next().map_err(sql_error)? {
        if !ids::valid_id(&row.get::<_, String>(0).map_err(sql_error)?)
            || row.get::<_, i64>(1).map_err(sql_error)? != lines.len() as i64
            || !row.get::<_, bool>(3).map_err(sql_error)?
        {
            return Err(INVALID.into());
        }
        let raw: String = row.get(2).map_err(sql_error)?;
        if !raw.trim_start().starts_with('{') {
            return Err(INVALID.into());
        }
        lines.push(serde_json::from_str(&raw).map_err(|_| INVALID)?);
    }
    validate(&lines)?;
    validate_cast(db, project, &lines, &lines)?;
    Ok(Snapshot {
        kind: "screenplay".into(),
        project_id: project.into(),
        work_id: entry.work_id.clone(),
        document_id: document.into(),
        revision,
        title: entry.title.clone(),
        lines,
    })
}
fn insert_line(
    tx: &Transaction<'_>,
    document: &str,
    line: &Line,
    index: usize,
    now: i64,
) -> Result<String, String> {
    let block = ids::new_id()?;
    let typ = block_type(&line.kind);
    tx.execute("INSERT INTO content_block_types(type_key,display_name,created_at,updated_at) VALUES(?1,?2,?3,?3) ON CONFLICT(type_key) DO NOTHING",params![typ,line.kind,now]).map_err(sql_error)?;
    require_one(tx.execute("INSERT INTO content_blocks(id,origin_document_id,owner_document_id,block_type,content_json,metadata_json,created_at,updated_at) VALUES(?1,?2,?2,?3,?4,'{\"vss_screenplay\":1}',?5,?5)",params![block,document,typ,serde_json::to_string(line).map_err(|_|INVALID)?,now]))?;
    require_one(tx.execute("INSERT INTO document_items(id,document_id,item_type,standalone_content_block_id,sort_order,created_at,updated_at) VALUES(?1,?2,'standalone_content',?3,?4,?5,?5)",params![ids::new_id()?,document,block,index as i64,now]))?;
    Ok(block)
}
pub(crate) fn capture(
    tx: &Transaction<'_>,
    snapshot: &Snapshot,
    transaction: &str,
    now: i64,
    kind: &str,
) -> Result<(), String> {
    let parent:Option<(String,i64)>=tx.query_row("SELECT id,revision_number FROM revisions WHERE subject_type='document' AND subject_id=?1 ORDER BY revision_number DESC LIMIT 1",[&snapshot.document_id],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(sql_error)?;
    let number = parent
        .as_ref()
        .map_or(Some(1), |p| p.1.checked_add(1))
        .filter(|n| (1..=MAX).contains(n))
        .ok_or("HISTORY_INVALID")?;
    let raw = if let Some(owner) = node::binding(tx, &snapshot.document_id)? {
        node::capture(tx, snapshot, &owner)?
    } else {
        let mut query=tx.prepare("SELECT i.id,i.sort_order,b.id,b.block_type,b.revision,b.origin_document_id,b.owner_document_id FROM document_items i JOIN content_blocks b ON b.id=i.standalone_content_block_id WHERE i.document_id=?1 ORDER BY i.sort_order").map_err(sql_error)?;
        let placements=query.query_map([&snapshot.document_id],|row|Ok(json!({"id":row.get::<_,String>(0)?,"documentId":snapshot.document_id,"sortOrder":row.get::<_,i64>(1)?,"itemType":"standalone_content","standaloneContentBlockId":row.get::<_,String>(2)?,"blockType":row.get::<_,String>(3)?,"blockRevision":row.get::<_,i64>(4)?,"originDocumentId":row.get::<_,String>(5)?,"ownerDocumentId":row.get::<_,String>(6)?}))).map_err(sql_error)?.collect::<Result<Vec<_>,_>>().map_err(sql_error)?;
        if placements.len() != snapshot.lines.len() {
            return Err("HISTORY_INVALID".into());
        }
        serde_json::to_string(&json!({"schema":"vss.screenplay_snapshot.v1","document":snapshot,"items":placements,"sections":[],"nodeLinks":[]})).map_err(|_| INVALID)?
    };
    require_one(tx.execute("INSERT INTO revisions(id,environment_id,project_id,subject_type,subject_id,revision_number,parent_revision_id,transaction_id,revision_kind,operation_summary,snapshot_scope,snapshot_json,snapshot_hash,created_at) VALUES(?1,'development',?2,'document',?3,?4,?5,?6,?10,'剧本保存','aggregate',?7,?8,?9)",params![ids::new_id()?,snapshot.project_id,snapshot.document_id,number,parent.map(|p|p.0),transaction,raw,format!("{:x}",Sha256::digest(raw.as_bytes())),now,kind]))
}
pub(crate) fn create(
    db: &mut Connection,
    project: &str,
    actor: &str,
    work: &str,
    title: &str,
    command_id: &str,
) -> Result<Snapshot, String> {
    create_with_seed(db, project, actor, work, title, command_id, None)
}

pub(crate) fn import(
    db: &mut Connection,
    project: &str,
    actor: &str,
    work: &str,
    title: &str,
    command_id: &str,
    source: &crate::interchange::Parsed,
) -> Result<Snapshot, String> {
    validate(&source.lines)?;
    if source.lines.iter().any(|line| character_id(line).is_some()) {
        return Err("INVALID_CHARACTER".into());
    }
    create_with_seed(db, project, actor, work, title, command_id, Some(source))
}

fn create_with_seed(
    db: &mut Connection,
    project: &str,
    actor: &str,
    work: &str,
    title: &str,
    command_id: &str,
    source: Option<&crate::interchange::Parsed>,
) -> Result<Snapshot, String> {
    let title = ids::title(title)?;
    if !ids::valid_id(work) {
        return Err(INVALID.into());
    }
    let command_kind = if source.is_some() {
        "screenplay.import"
    } else {
        "screenplay.create"
    };
    let payload = match source {
        Some(source) => json!({"work_id":work,"title":title,"source":source.source,"contract":1}),
        None => json!({"work_id":work,"title":title}),
    };
    let command = Command::new(project, actor, command_id, command_kind, payload)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let valid:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM works w JOIN projects p ON p.id=w.project_id WHERE w.id=?1 AND p.id=?2 AND w.deleted_at IS NULL AND w.archived_at IS NULL AND p.deleted_at IS NULL)",params![work,project],|r|r.get(0)).map_err(sql_error)?;
    if !valid {
        return Err("TARGET_NOT_FOUND".into());
    }
    if let Some(reply) = command.replay(&tx)? {
        let target = reply["documentId"].as_str().ok_or(INVALID)?;
        let active: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM documents WHERE id=?1 AND work_id=?2 AND deleted_at IS NULL AND status<>'archived')",
            params![target,work], |row| row.get(0),
        ).map_err(sql_error)?;
        if !active {
            return Err("TARGET_NOT_FOUND".into());
        }
        let snapshot = get(&tx, project, target)?;
        if snapshot.work_id != work {
            return Err("HISTORY_INVALID".into());
        }
        tx.commit().map_err(sql_error)?;
        return Ok(snapshot);
    }
    documents::list(&tx, project)?;
    let document = ids::new_id()?;
    let now = ids::now_ms();
    require_one(tx.execute("INSERT INTO documents(id,work_id,title,document_type,format,editor_type,settings_json,created_at,updated_at) VALUES(?1,?2,?3,'screenplay','screenplay','screenplay','{\"vss_screenplay\":1}',?4,?4)",params![document,work,title,now]))?;
    if let Some(source) = source {
        for (index, line) in source.lines.iter().enumerate() {
            insert_line(&tx, &document, line, index, now)?;
        }
    } else {
        let line = Line {
            key: ids::new_id()?,
            kind: "action".into(),
            text: String::new(),
            scene: None,
            speech: None,
            source_keys: None,
            read_only: None,
        };
        insert_line(&tx, &document, &line, 0, now)?;
    }
    let snapshot = get(&tx, project, &document)?;
    capture(&tx, &snapshot, command.transaction(), now, "initial")?;
    let forward = match source {
        Some(source) => json!({"created":snapshot,"source":source.source}),
        None => json!({"created":snapshot}),
    };
    command.commit(
        tx,
        &snapshot.work(),
        now,
        Effect {
            result: json!({"documentId":document}),
            forward,
            inverse: json!({"documentId":document,"deleted":true}),
            group: ids::new_id()?,
        },
    )?;
    Ok(snapshot)
}
pub(crate) fn validate_sources(
    db: &Connection,
    document: &str,
    lines: &[Line],
) -> Result<HashMap<String, String>, String> {
    validate(lines)?;
    let sources = blocks(db, document)?;
    for line in lines {
        if line
            .source_keys
            .as_ref()
            .is_some_and(|keys| keys.iter().any(|k| !sources.contains_key(k)))
        {
            return Err("INVALID_SOURCE".into());
        }
    }
    Ok(sources)
}
pub(crate) fn replace(
    tx: &Transaction<'_>,
    before: &Snapshot,
    lines: &[Line],
    preserved: &[Line],
    group: &str,
    now: i64,
) -> Result<Snapshot, String> {
    let sources = validate_sources(tx, &before.document_id, lines)?;
    let owner = node::binding(tx, &before.document_id)?;
    validate_cast(tx, &before.project_id, lines, preserved)?;
    tx.execute(
        "DELETE FROM document_items WHERE document_id=?1",
        [&before.document_id],
    )
    .map_err(sql_error)?;
    if let Some(owner) = &owner {
        node::prepare(tx, owner, now)?;
    }
    for (index, line) in lines.iter().enumerate() {
        let block = if let Some(owner) = &owner {
            node::insert(tx, owner, line, index, now)?
        } else {
            insert_line(tx, &before.document_id, line, index, now)?
        };
        let mut origins = HashSet::new();
        if let Some(id) = sources.get(&line.key) {
            origins.insert(id);
        }
        for key in line.source_keys.iter().flatten() {
            origins.insert(sources.get(key).ok_or("INVALID_SOURCE")?);
        }
        for source in origins {
            require_one(tx.execute("INSERT INTO content_block_relations(id,source_block_id,target_block_id,relation_type,operation_group_id,created_at) VALUES(?1,?2,?3,'transformed_from',?4,?5)",params![ids::new_id()?,source,block,group,now]))?;
        }
    }
    require_one(tx.execute("UPDATE documents SET revision=revision+1,updated_at=max(updated_at,?1) WHERE id=?2 AND revision=?3 AND deleted_at IS NULL",params![now,before.document_id,before.revision]))?;
    tx.execute(
        "UPDATE works SET updated_at=max(updated_at,?1) WHERE id=?2",
        params![now, before.work_id],
    )
    .map_err(sql_error)?;
    get(tx, &before.project_id, &before.document_id)
}
pub(crate) fn save(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: &Request,
) -> Result<Receipt, String> {
    let command = request.command(project, actor)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let before = get(&tx, project, &request.document_id)?;
    if before.work_id != request.work_id {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    if let Some(reply) = command.replay(&tx)? {
        let receipt: Receipt = serde_json::from_value(reply).map_err(|_| "HISTORY_INVALID")?;
        if json!(receipt) != json!(request.receipt()) {
            return Err("HISTORY_INVALID".into());
        }
        tx.commit().map_err(sql_error)?;
        return Ok(receipt);
    }
    if before.revision != request.expected_revision {
        return Err("REVISION_CONFLICT".into());
    }
    let now = ids::now_ms();
    let group = ids::new_id()?;
    let after = replace(&tx, &before, &request.lines, &before.lines, &group, now)?;
    crate::creative_recovery::retire(
        &tx,
        project,
        actor,
        &crate::creative_recovery::Current::Screenplay(before.clone()),
        now,
    )?;
    capture(&tx, &after, command.transaction(), now, "manual")?;
    let receipt = request.receipt();
    command.commit(
        tx,
        &after.work(),
        now,
        Effect {
            result: json!(receipt),
            forward: json!({"schema":"vss.screenplay_edit.v1","snapshot":after}),
            inverse: json!({"schema":"vss.screenplay_edit.v1","snapshot":before}),
            group,
        },
    )?;
    Ok(receipt)
}
/// Only the host's current matching state can acknowledge a live editor save.
pub(crate) fn check(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: &Request,
) -> Result<Option<Receipt>, String> {
    let command = request.command(project, actor)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Deferred)
        .map_err(sql_error)?;
    let current = get(&tx, project, &request.document_id)?;
    if current.work_id != request.work_id {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    let reply = command.replay(&tx)?;
    let receipt = if let Some(value) = reply {
        if value != json!(request.receipt()) {
            return Err("HISTORY_INVALID".into());
        }
        if current.revision != request.expected_revision + 1 || current.lines != request.lines {
            return Err("REVISION_CONFLICT".into());
        }
        Some(request.receipt())
    } else {
        if current.revision != request.expected_revision {
            return Err("REVISION_CONFLICT".into());
        }
        None
    };
    tx.commit().map_err(sql_error)?;
    Ok(receipt)
}
#[cfg(test)]
#[path = "screenplay_tests.rs"]
mod tests;
