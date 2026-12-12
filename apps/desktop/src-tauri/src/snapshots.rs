//! Chapter checkpoints stored as immutable D10 Document aggregate Revisions.
//!
//! The caller supplies a Work read in its write transaction. In particular, a
//! pre-change Work need not match the placements or block revisions now on disk.
//! Other chapters contribute structure and block-version references, never text.
use crate::{
    history::HistoryEntry,
    ids::{new_id, valid_id},
    manuscripts::Work,
    save::{require_one, sql_error},
};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

const ENVIRONMENT: &str = "development";
const SNAPSHOT_SCHEMA: &str = "vss.chapter_snapshot.v1";
const SUMMARY_SCHEMA: &str = "vss.chapter_history.v1";
const INVALID: &str = "HISTORY_INVALID";
const NOT_FOUND: &str = "HISTORY_NOT_FOUND";
const MAX_REVISION: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;

pub(crate) struct Capture<'a> {
    pub chapter: &'a str,
    pub kind: &'a str,
    pub category: &'a str,
    pub name: &'a str,
    pub note: &'a str,
    pub origin: Option<&'a str>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Summary {
    schema: String,
    chapter_id: String,
    category: String,
    document_revision: i64,
    revision_kind: String,
    name: String,
    note: String,
    chapter_title: String,
    source: String,
    #[serde(deserialize_with = "required_option")]
    source_id: Option<String>,
    chars: usize,
    created_at: i64,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Snapshot {
    schema: String,
    environment_id: String,
    project_id: String,
    revision_id: String,
    revision_number: i64,
    #[serde(deserialize_with = "required_option")]
    parent_revision_id: Option<String>,
    transaction_id: String,
    metadata: Summary,
    work: WorkIdentity,
    document: Document,
    sections: Vec<Section>,
    items: Vec<Item>,
    node_links: Vec<serde_json::Value>,
    target_body: Body,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkIdentity {
    id: String,
    title: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Document {
    id: String,
    work_id: String,
    title: String,
    editor_type: String,
    format: String,
    assembly_mode: String,
    revision: i64,
    updated_at: i64,
    sectioned: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Section {
    id: String,
    document_id: String,
    #[serde(deserialize_with = "required_option")]
    parent_section_id: Option<String>,
    title: String,
    sort_order: usize,
    archived: bool,
    // This is an explicit rendering of the supported chapter metadata, not an
    // inference that an omitted property means an unarchived chapter.
    vss_chapter: u8,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Item {
    id: String,
    document_id: String,
    #[serde(deserialize_with = "required_option")]
    section_id: Option<String>,
    sort_order: usize,
    item_type: String,
    title: String,
    archived: bool,
    #[serde(deserialize_with = "required_option")]
    variant_id: Option<String>,
    #[serde(deserialize_with = "required_option")]
    content_variant_item_id: Option<String>,
    #[serde(deserialize_with = "required_option")]
    document_node_link_id: Option<String>,
    standalone_content: Block,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Block {
    id: String,
    revision: i64,
    block_type: String,
    origin_document_id: String,
    owner_document_id: String,
    #[serde(deserialize_with = "required_option")]
    origin_variant_id: Option<String>,
    #[serde(deserialize_with = "required_option")]
    owner_variant_id: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Body {
    chapter_id: String,
    block_id: String,
    block_revision: i64,
    text: String,
}

struct Revision {
    id: String,
    environment: String,
    project: String,
    subject_type: String,
    subject_id: String,
    number: i64,
    parent: Option<String>,
    transaction: String,
    kind: String,
    summary: Option<String>,
    scope: String,
    schema_version: i64,
    hash: Option<String>,
    integrity: String,
    source: String,
    created_at: i64,
    external: Option<String>,
}

const SELECT_REVISION: &str = "SELECT id,environment_id,project_id,subject_type,subject_id,
    revision_number,parent_revision_id,transaction_id,revision_kind,operation_summary,
    snapshot_scope,snapshot_schema_version,snapshot_hash,integrity_status,source,created_at,
    snapshot_ref FROM revisions";

fn read_revision(row: &Row<'_>) -> rusqlite::Result<Revision> {
    Ok(Revision {
        id: row.get(0)?,
        environment: row.get(1)?,
        project: row.get(2)?,
        subject_type: row.get(3)?,
        subject_id: row.get(4)?,
        number: row.get(5)?,
        parent: row.get(6)?,
        transaction: row.get(7)?,
        kind: row.get(8)?,
        summary: row.get(9)?,
        scope: row.get(10)?,
        schema_version: row.get(11)?,
        hash: row.get(12)?,
        integrity: row.get(13)?,
        source: row.get(14)?,
        created_at: row.get(15)?,
        external: row.get(16)?,
    })
}

fn valid_revision(value: i64) -> bool {
    (1..=MAX_REVISION).contains(&value)
}

// Absence must not be silently interpreted as an explicit null relationship.
fn required_option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

fn valid_origin(origin: &str) -> bool {
    valid_id(origin)
        || origin.strip_prefix("op:").is_some_and(valid_id)
        || origin.strip_prefix("draft:").is_some_and(valid_id)
}

fn category_matches(kind: &str, category: &str) -> bool {
    matches!(
        (kind, category),
        ("initial", "automatic")
            | ("milestone", "automatic" | "structure")
            | ("manual", "manual")
            | ("pre_restore", "pre_restore")
            | ("post_restore", "post_restore")
    )
}

fn source(category: &str) -> &'static str {
    if category == "manual" {
        "user"
    } else {
        "system"
    }
}

fn valid_title(title: &str) -> bool {
    !title.trim().is_empty()
        && title.trim().chars().count() <= 100
        && !title.chars().any(char::is_control)
}

// Ownership is live; historical text, block identity and historical placement
// are authenticated by the sealed snapshot rather than today's content tables.
fn require_owner(db: &Connection, project: &str, work: &Work) -> Result<String, String> {
    if !valid_id(project) || !valid_id(&work.id) || !valid_id(&work.document_id) {
        return Err(INVALID.into());
    }
    db.query_row(
        "SELECT d.title FROM projects p
         JOIN works w ON w.project_id=p.id AND w.deleted_at IS NULL
         JOIN documents d ON d.work_id=w.id AND d.deleted_at IS NULL
         JOIN revision_subjects r ON r.subject_type='document' AND r.subject_id=d.id
           AND r.project_id=p.id AND r.lifecycle_state='active'
         WHERE p.id=?1 AND p.deleted_at IS NULL AND w.id=?2 AND d.id=?3
           AND d.editor_type='novel' AND d.format='prose' AND d.assembly_mode='custom'",
        params![project, work.id, work.document_id],
        |row| row.get(0),
    )
    .optional()
    .map_err(sql_error)?
    .ok_or_else(|| "TARGET_NOT_FOUND".into())
}

fn validate_work(work: &Work, chapter: &str) -> Result<(), String> {
    let mut items = HashSet::new();
    let mut sections = HashSet::new();
    let mut blocks = HashSet::new();
    if !valid_id(chapter)
        || !valid_revision(work.revision)
        || work.updated_at < 0
        || work.title.trim().is_empty()
        || work.chapters.is_empty()
        || (!work.sectioned && work.chapters.len() != 1)
        || work.chapters.iter().all(|c| c.archived)
    {
        return Err(INVALID.into());
    }
    for item in &work.chapters {
        if !valid_id(&item.id)
            || !valid_id(&item.block_id)
            || !valid_title(&item.title)
            || !(1..=work.revision).contains(&item.block_revision)
            || item.updated_at < 0
            || !items.insert(&item.id)
            || !blocks.insert(&item.block_id)
        {
            return Err(INVALID.into());
        }
        match &item.section_id {
            Some(id) if work.sectioned && valid_id(id) && sections.insert(id) => {}
            None if !work.sectioned && !item.archived && item.title == "第一章" => {}
            _ => return Err(INVALID.into()),
        }
    }
    if !work.chapters.iter().any(|item| item.id == chapter) {
        return Err("TARGET_NOT_FOUND".into());
    }
    Ok(())
}

/// Preserve the immediate Document parent even if it is an older, unrelated
/// snapshot format. Such payloads are never interpreted as chapter checkpoints.
fn next_revision(
    db: &Connection,
    project: &str,
    document: &str,
) -> Result<(i64, Option<String>), String> {
    let prior = db
        .query_row(
            "SELECT id,revision_number,environment_id,project_id FROM revisions
             WHERE subject_type='document' AND subject_id=?1 ORDER BY revision_number DESC LIMIT 1",
            [document],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            },
        )
        .optional()
        .map_err(sql_error)?;
    let Some((id, number, environment, owner)) = prior else {
        return Ok((1, None));
    };
    // Legacy D10 IDs are opaque (the schema predates canonical desktop UUIDs).
    // They remain valid immediate parents without becoming readable checkpoints.
    if id.trim().is_empty()
        || !(1..MAX_REVISION).contains(&number)
        || environment != ENVIRONMENT
        || owner != project
    {
        return Err(INVALID.into());
    }
    // Migrated legacy histories may begin above one. New checkpoints still use
    // exactly max+1 and name that immediate parent, as required by D10.
    Ok((number + 1, Some(id)))
}

pub(crate) fn append(
    tx: &Transaction<'_>,
    project: &str,
    work: &Work,
    transaction: &str,
    now: i64,
    capture: Capture<'_>,
) -> Result<String, String> {
    let title = require_owner(tx, project, work)?;
    validate_work(work, capture.chapter)?;
    if !valid_id(transaction)
        || !(0..=MAX_REVISION).contains(&now)
        || !category_matches(capture.kind, capture.category)
        || capture.name.trim().is_empty()
        || capture.origin.is_some_and(|id| !valid_origin(id))
    {
        return Err(INVALID.into());
    }
    let selected = work
        .chapters
        .iter()
        .find(|c| c.id == capture.chapter)
        .ok_or(INVALID)?;
    let (number, parent) = next_revision(tx, project, &work.document_id)?;
    let id = new_id()?;
    let metadata = Summary {
        schema: SUMMARY_SCHEMA.into(),
        chapter_id: selected.id.clone(),
        category: capture.category.into(),
        document_revision: work.revision,
        revision_kind: capture.kind.into(),
        name: capture.name.into(),
        note: capture.note.into(),
        chapter_title: selected.title.clone(),
        source: source(capture.category).into(),
        source_id: capture.origin.map(str::to_owned),
        chars: selected.text.chars().count(),
        created_at: now,
    };
    let summary = serde_json::to_string(&metadata).map_err(|_| INVALID)?;
    let sections = work
        .chapters
        .iter()
        .enumerate()
        .filter_map(|(order, chapter)| {
            chapter.section_id.as_ref().map(|id| Section {
                id: id.clone(),
                document_id: work.document_id.clone(),
                parent_section_id: None,
                title: chapter.title.clone(),
                sort_order: order,
                archived: chapter.archived,
                vss_chapter: 1,
            })
        })
        .collect();
    let items = work
        .chapters
        .iter()
        .map(|chapter| Item {
            id: chapter.id.clone(),
            document_id: work.document_id.clone(),
            section_id: chapter.section_id.clone(),
            sort_order: 0,
            item_type: "standalone_content".into(),
            title: chapter.title.clone(),
            archived: chapter.archived,
            variant_id: None,
            content_variant_item_id: None,
            document_node_link_id: None,
            standalone_content: Block {
                id: chapter.block_id.clone(),
                revision: chapter.block_revision,
                block_type: "vss.plain_text.v1".into(),
                origin_document_id: work.document_id.clone(),
                owner_document_id: work.document_id.clone(),
                origin_variant_id: None,
                owner_variant_id: None,
            },
        })
        .collect();
    let snapshot = Snapshot {
        schema: SNAPSHOT_SCHEMA.into(),
        environment_id: ENVIRONMENT.into(),
        project_id: project.into(),
        revision_id: id.clone(),
        revision_number: number,
        parent_revision_id: parent.clone(),
        transaction_id: transaction.into(),
        metadata,
        work: WorkIdentity {
            id: work.id.clone(),
            title: work.title.clone(),
        },
        document: Document {
            id: work.document_id.clone(),
            work_id: work.id.clone(),
            title,
            editor_type: "novel".into(),
            format: "prose".into(),
            assembly_mode: "custom".into(),
            revision: work.revision,
            updated_at: work.updated_at,
            sectioned: work.sectioned,
        },
        sections,
        items,
        node_links: vec![],
        target_body: Body {
            chapter_id: selected.id.clone(),
            block_id: selected.block_id.clone(),
            block_revision: selected.block_revision,
            text: selected.text.clone(),
        },
    };
    let json = serde_json::to_string(&snapshot).map_err(|_| INVALID)?;
    let hash = format!("{:x}", Sha256::digest(json.as_bytes()));
    require_one(tx.execute(
        "INSERT INTO revisions(id,environment_id,project_id,subject_type,subject_id,revision_number,
          parent_revision_id,transaction_id,revision_kind,operation_summary,snapshot_scope,
          snapshot_schema_version,snapshot_json,snapshot_hash,integrity_status,source,created_at)
         VALUES(?1,?2,?3,'document',?4,?5,?6,?7,?8,?9,'aggregate',1,?10,?11,'verified',?12,?13)",
        params![id, ENVIRONMENT, project, work.document_id, number, parent, transaction, capture.kind,
            summary, json, hash, source(capture.category), now],
    ))?;
    Ok(id)
}

fn parse_summary(revision: &Revision) -> Result<Summary, String> {
    let raw = revision.summary.as_deref().ok_or(INVALID)?;
    // Reject positional-array struct representations as well as unknown fields.
    if !raw.trim_start().starts_with('{') {
        return Err(INVALID.into());
    }
    let summary: Summary = serde_json::from_str(raw).map_err(|_| INVALID)?;
    if summary.schema != SUMMARY_SCHEMA
        || !valid_id(&summary.chapter_id)
        || !category_matches(&revision.kind, &summary.category)
        || summary.revision_kind != revision.kind
        || summary.source != revision.source
        || summary.source != source(&summary.category)
        || summary.name.trim().is_empty()
        || !valid_title(&summary.chapter_title)
        || !valid_revision(summary.document_revision)
        || summary.created_at != revision.created_at
        || summary
            .source_id
            .as_deref()
            .is_some_and(|id| !valid_origin(id))
    {
        return Err(INVALID.into());
    }
    Ok(summary)
}

fn validate_revision(
    db: &Connection,
    revision: &Revision,
    project: &str,
    work: &Work,
) -> Result<(), String> {
    if !valid_id(&revision.id)
        || revision.environment != ENVIRONMENT
        || revision.project != project
        || revision.subject_type != "document"
        || revision.subject_id != work.document_id
        || !valid_revision(revision.number)
        || !valid_id(&revision.transaction)
        || revision.scope != "aggregate"
        || revision.schema_version != 1
        || revision.integrity != "verified"
        || revision.external.is_some()
        || !(0..=MAX_REVISION).contains(&revision.created_at)
        || !revision.hash.as_deref().is_some_and(|hash| {
            hash.len() == 64
                && hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        })
    {
        return Err(INVALID.into());
    }
    if revision.number == 1 {
        if revision.parent.is_some() {
            return Err(INVALID.into());
        }
    } else {
        let valid: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM revisions WHERE id=?1 AND environment_id=?2 AND project_id=?3
               AND subject_type='document' AND subject_id=?4 AND revision_number=?5)",
            params![revision.parent, ENVIRONMENT, project, work.document_id, revision.number - 1],
            |row| row.get(0),
        ).map_err(sql_error)?;
        if !valid {
            return Err(INVALID.into());
        }
    }
    Ok(())
}

// Append is allowed before the command receipt exists, but no committed preview
// may be detached from its concrete EditSession and primary command operation.
fn validate_transaction(db: &Connection, revision: &Revision, work: &Work) -> Result<(), String> {
    let count: i64 = db.query_row(
        "SELECT count(*) FROM command_receipts r
         JOIN edit_sessions s ON s.id=r.session_id AND s.environment_id=r.environment_id AND s.project_id=r.project_id
         JOIN edit_operations e ON e.id=r.operation_id AND e.environment_id=r.environment_id AND e.project_id=r.project_id
           AND e.session_id=s.id AND e.transaction_id=r.transaction_id AND e.operation_group_id=r.operation_group_id
           AND e.command_id=r.command_id
           AND e.operation_type=r.command_type AND e.sequence_no=1 AND e.source='user'
         WHERE r.environment_id=?1 AND r.project_id=?2 AND r.transaction_id=?3
           AND r.result_schema_version=1
           AND s.document_id=?4 AND s.variant_id IS NULL AND s.editor_type='novel'
           AND s.status='closed' AND s.closed_at IS NOT NULL
           AND ((e.target_type='document' AND e.target_id=?4) OR (e.target_type='work' AND e.target_id=?5))",
        params![ENVIRONMENT, revision.project, revision.transaction, work.document_id, work.id],
        |row| row.get(0),
    ).map_err(sql_error)?;
    if count != 1 {
        return Err(INVALID.into());
    }
    Ok(())
}

pub(crate) fn list(
    db: &Connection,
    project: &str,
    work: &Work,
    chapter: &str,
) -> Result<Vec<HistoryEntry>, String> {
    require_owner(db, project, work)?;
    if !valid_id(chapter) || !work.chapters.iter().any(|c| c.id == chapter) {
        return Err("TARGET_NOT_FOUND".into());
    }
    // Return only compact metadata. The second marker prevents a damaged summary
    // from disguising one of our snapshots as an unrelated legacy payload.
    let sql = format!("{SELECT_REVISION} WHERE subject_type='document' AND subject_id=?1
       AND (CASE WHEN json_valid(operation_summary) THEN json_extract(operation_summary,'$.schema') END=?2
         OR json_extract(snapshot_json,'$.schema')=?3) ORDER BY revision_number DESC");
    let mut statement = db.prepare(&sql).map_err(sql_error)?;
    let rows = statement
        .query_map(
            params![work.document_id, SUMMARY_SCHEMA, SNAPSHOT_SCHEMA],
            read_revision,
        )
        .map_err(sql_error)?;
    let mut result = Vec::new();
    for row in rows {
        let revision = row.map_err(sql_error)?;
        validate_revision(db, &revision, project, work)?;
        let summary = parse_summary(&revision)?;
        if summary.chapter_id != chapter {
            continue;
        }
        result.push(HistoryEntry {
            id: revision.id,
            kind: summary.category,
            name: summary.name,
            note: summary.note,
            chapter_title: summary.chapter_title,
            source: summary.source,
            created_at: revision.created_at,
            revision: summary.document_revision,
            chars: summary.chars,
        });
    }
    Ok(result)
}

fn validate_snapshot(
    snapshot: &Snapshot,
    revision: &Revision,
    summary: &Summary,
    project: &str,
    work: &Work,
) -> Result<(), String> {
    if snapshot.schema != SNAPSHOT_SCHEMA
        || snapshot.environment_id != ENVIRONMENT
        || snapshot.project_id != project
        || snapshot.revision_id != revision.id
        || snapshot.revision_number != revision.number
        || snapshot.parent_revision_id != revision.parent
        || snapshot.transaction_id != revision.transaction
        || &snapshot.metadata != summary
        || snapshot.work.id != work.id
        || snapshot.work.title.trim().is_empty()
        || snapshot.document.id != work.document_id
        || snapshot.document.work_id != work.id
        || snapshot.document.title.trim().is_empty()
        || snapshot.document.editor_type != "novel"
        || snapshot.document.format != "prose"
        || snapshot.document.assembly_mode != "custom"
        || snapshot.document.revision != summary.document_revision
        || snapshot.document.updated_at < 0
        || !snapshot.node_links.is_empty()
        || snapshot.items.is_empty()
        || snapshot.items.iter().all(|item| item.archived)
        || (snapshot.document.sectioned && snapshot.sections.len() != snapshot.items.len())
        || (!snapshot.document.sectioned
            && (!snapshot.sections.is_empty() || snapshot.items.len() != 1))
    {
        return Err(INVALID.into());
    }
    let mut items = HashSet::new();
    let mut sections = HashSet::new();
    let mut blocks = HashSet::new();
    for (order, item) in snapshot.items.iter().enumerate() {
        let block = &item.standalone_content;
        if !valid_id(&item.id)
            || !items.insert(&item.id)
            || item.document_id != work.document_id
            || item.sort_order != 0
            || item.item_type != "standalone_content"
            || !valid_title(&item.title)
            || item.variant_id.is_some()
            || item.content_variant_item_id.is_some()
            || item.document_node_link_id.is_some()
            || !valid_id(&block.id)
            || !blocks.insert(&block.id)
            || !(1..=snapshot.document.revision).contains(&block.revision)
            || block.block_type != "vss.plain_text.v1"
            || block.origin_document_id != work.document_id
            || block.owner_document_id != work.document_id
            || block.origin_variant_id.is_some()
            || block.owner_variant_id.is_some()
        {
            return Err(INVALID.into());
        }
        match &item.section_id {
            Some(id) if snapshot.document.sectioned => {
                let section = snapshot.sections.get(order).ok_or(INVALID)?;
                if !valid_id(id)
                    || !sections.insert(id)
                    || &section.id != id
                    || section.document_id != work.document_id
                    || section.parent_section_id.is_some()
                    || section.title != item.title
                    || section.sort_order != order
                    || section.archived != item.archived
                    || section.vss_chapter != 1
                {
                    return Err(INVALID.into());
                }
            }
            None if !snapshot.document.sectioned && !item.archived && item.title == "第一章" => {
            }
            _ => return Err(INVALID.into()),
        }
    }
    let target = snapshot
        .items
        .iter()
        .find(|item| item.id == summary.chapter_id)
        .ok_or(INVALID)?;
    if target.title != summary.chapter_title
        || snapshot.target_body.chapter_id != target.id
        || snapshot.target_body.block_id != target.standalone_content.id
        || snapshot.target_body.block_revision != target.standalone_content.revision
        || snapshot.target_body.text.chars().count() != summary.chars
    {
        return Err(INVALID.into());
    }
    Ok(())
}

pub(crate) fn preview(
    db: &Connection,
    project: &str,
    work: &Work,
    chapter: &str,
    id: &str,
) -> Result<String, String> {
    require_owner(db, project, work)?;
    if !valid_id(id) || !valid_id(chapter) || !work.chapters.iter().any(|c| c.id == chapter) {
        return Err(NOT_FOUND.into());
    }
    let sql = format!(
        "{SELECT_REVISION} WHERE id=?1 AND environment_id=?2 AND project_id=?3 AND subject_type='document' AND subject_id=?4"
    );
    let revision = db
        .query_row(
            &sql,
            params![id, ENVIRONMENT, project, work.document_id],
            read_revision,
        )
        .optional()
        .map_err(sql_error)?
        .ok_or(NOT_FOUND)?;
    validate_revision(db, &revision, project, work)?;
    let summary = parse_summary(&revision)?;
    if summary.chapter_id != chapter {
        return Err(NOT_FOUND.into());
    }
    validate_transaction(db, &revision, work)?;
    let raw: String = db
        .query_row(
            "SELECT snapshot_json FROM revisions WHERE id=?1",
            [id],
            |row| row.get(0),
        )
        .map_err(sql_error)?;
    let hash = format!("{:x}", Sha256::digest(raw.as_bytes()));
    if revision.hash.as_deref() != Some(hash.as_str()) || !raw.trim_start().starts_with('{') {
        return Err(INVALID.into());
    }
    let snapshot: Snapshot = serde_json::from_str(&raw).map_err(|_| INVALID)?;
    validate_snapshot(&snapshot, &revision, &summary, project, work)?;
    Ok(snapshot.target_body.text)
}
