//! Schema 004 standalone prose. The command adapter owns the transaction and history.
use crate::ids::{new_id, valid_id};
use rusqlite::{Connection, Row, Transaction, params};

const BLOCK_TYPE: &str = "vss.plain_text.v1";
const UNSUPPORTED: &str = "作品包含当前编辑器无法完整读取的内容，已停止操作。";
const CONFLICT: &str = "REVISION_CONFLICT";
const MAX_REVISION: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    pub id: String,
    pub document_id: String,
    pub title: String,
    pub chapters: Vec<Chapter>,
    pub sectioned: bool,
    pub revision: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Chapter {
    // The placement survives both promotion of a legacy draft and block replacement.
    pub id: String,
    pub title: String,
    pub text: String,
    pub archived: bool,
    pub updated_at: i64,
    #[serde(skip)]
    pub section_id: Option<String>,
    #[serde(skip)]
    pub block_id: String,
    #[serde(skip)]
    pub block_revision: i64,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChapterMetadata {
    vss_chapter: u8,
    archived: bool,
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Body<T> {
    text: T,
}

fn database_error(_: rusqlite::Error) -> String {
    "无法访问作品数据，请检查项目文件和磁盘空间。".into()
}

fn require_project(db: &Connection, project: &str) -> Result<(), String> {
    if !valid_id(project) {
        return Err(UNSUPPORTED.into());
    }
    let active: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1 AND deleted_at IS NULL)",
            [project],
            |row| row.get(0),
        )
        .map_err(database_error)?;
    if !active {
        return Err("找不到当前项目。".into());
    }
    Ok(())
}

// Keep unsupported works visible to validation. Filtering to the first matching
// block would allow a partial read to replace a mixed or structured document.
const SELECT_WORK: &str = "
    SELECT w.id, d.id, w.name, d.revision, d.updated_at,
           (SELECT count(*) FROM document_sections WHERE document_id=d.id) AS sections,
           (SELECT count(*) FROM document_items WHERE document_id=d.id) AS items,
           (d.document_type IN ('notes','novel') AND d.editor_type='novel' AND d.format='prose'
            AND d.assembly_mode='custom'
           ) IS TRUE AS supported
    FROM projects p
    JOIN works w ON w.project_id=p.id AND w.deleted_at IS NULL
    LEFT JOIN documents d ON d.work_id=w.id AND d.deleted_at IS NULL
    WHERE p.id=?1 AND p.deleted_at IS NULL AND (?2 IS NULL OR d.id=?2)
      AND (?3 OR w.archived_at IS NULL)
      AND (d.id IS NULL OR d.editor_type NOT IN ('screenplay','assembly'))
    ORDER BY d.updated_at DESC, w.created_at DESC, w.id";

// Start at today's placements and follow provenance backwards. Only a live
// ancestor in this document can explain a block without a placement.
const SELECT_BLOCKS: &str = "
    WITH RECURSIVE lineage(id) AS (
        SELECT standalone_content_block_id FROM document_items WHERE document_id=?1
        UNION
        SELECT r.source_block_id FROM lineage l
        JOIN content_block_relations r ON r.target_block_id=l.id
        JOIN content_blocks source ON source.id=r.source_block_id
        WHERE r.relation_type IN ('split_from','merged_from')
          AND source.origin_document_id=?1 AND source.owner_document_id=?1
          AND source.deleted_at IS NULL
    )
    SELECT b.id AS block_id, b.revision, b.content_json, i.id AS item_id, i.section_id,
           s.title, s.sort_order, s.metadata_json,
           max(b.updated_at,i.updated_at,coalesce(s.updated_at,b.updated_at)) AS chapter_updated,
           (b.origin_document_id=?1 AND b.origin_variant_id IS NULL AND b.owner_variant_id IS NULL
            AND b.block_type=?2 AND t.category='text' AND t.is_container=0
            AND t.schema_version=1 AND t.schema_json IS NULL
            AND NOT EXISTS (SELECT 1 FROM content_variant_items WHERE content_block_id=b.id)
            AND (CASE WHEN i.standalone_content_block_id IS NULL THEN
                b.id IN (SELECT id FROM lineage)
            ELSE
                i.id IS NOT NULL AND i.document_id=?1 AND i.item_type='standalone_content'
                AND i.sort_order=0 AND i.variant_id IS NULL AND i.content_variant_item_id IS NULL
                AND i.document_node_link_id IS NULL
                AND (i.section_id IS NULL OR (s.id IS NOT NULL AND s.parent_section_id IS NULL))
                AND NOT EXISTS (SELECT 1 FROM document_items other
                                WHERE other.standalone_content_block_id=b.id AND other.id IS NOT i.id)
            END)) IS TRUE AS supported
    FROM content_blocks b
    LEFT JOIN content_block_types t ON t.type_key=b.block_type
    LEFT JOIN document_items i ON i.standalone_content_block_id=b.id
    LEFT JOIN document_sections s ON s.id=i.section_id AND s.document_id=?1
    WHERE b.owner_document_id=?1 AND b.deleted_at IS NULL
    ORDER BY s.sort_order";

fn object<T: serde::de::DeserializeOwned>(row: &Row<'_>, column: &str) -> Result<T, String> {
    let json = row
        .get_ref(column)
        .map_err(database_error)?
        .as_str()
        .map_err(|_| UNSUPPORTED)?;
    // Derived struct deserializers also accept positional arrays.
    if !json.trim_start().starts_with('{') {
        return Err(UNSUPPORTED.into());
    }
    serde_json::from_str(json).map_err(|_| UNSUPPORTED.into())
}

fn count_at(row: &Row<'_>, name: &str) -> Result<usize, String> {
    let number: i64 = row.get(name).map_err(database_error)?;
    usize::try_from(number).map_err(|_| UNSUPPORTED.to_owned())
}

fn chapters(
    db: &Connection,
    document: &str,
    revision: i64,
    sections: usize,
) -> Result<Vec<Chapter>, String> {
    let mut statement = db.prepare_cached(SELECT_BLOCKS).map_err(database_error)?;
    let mut rows = statement
        .query(params![document, BLOCK_TYPE])
        .map_err(database_error)?;
    let mut chapters = Vec::new();
    while let Some(row) = rows.next().map_err(database_error)? {
        let block_id: String = row.get("block_id").map_err(database_error)?;
        let block_revision: i64 = row.get("revision").map_err(database_error)?;
        if !row.get::<_, bool>("supported").map_err(database_error)?
            || !valid_id(&block_id)
            || !(1..=revision).contains(&block_revision)
        {
            return Err(UNSUPPORTED.into());
        }
        let body: Body<String> = object(row, "content_json")?;
        let Some(id) = row
            .get::<_, Option<String>>("item_id")
            .map_err(database_error)?
        else {
            if sections == 0 {
                return Err(UNSUPPORTED.into());
            }
            continue;
        };
        let section_id: Option<String> = row.get("section_id").map_err(database_error)?;
        let (title, archived) = match &section_id {
            None if sections == 0 && block_revision == revision => ("第一章".to_owned(), false),
            Some(section) if sections > 0 && valid_id(section) => {
                let metadata: ChapterMetadata = object(row, "metadata_json")?;
                let title: String = row.get("title").map_err(database_error)?;
                if metadata.vss_chapter != 1
                    || count_at(row, "sort_order")? != chapters.len()
                    || title.trim().is_empty()
                    || title.trim().chars().count() > 100
                    || title.chars().any(char::is_control)
                {
                    return Err(UNSUPPORTED.into());
                }
                (title, metadata.archived)
            }
            _ => return Err(UNSUPPORTED.into()),
        };
        if !valid_id(&id) {
            return Err(UNSUPPORTED.into());
        }
        chapters.push(Chapter {
            id,
            title,
            text: body.text,
            archived,
            updated_at: row.get("chapter_updated").map_err(database_error)?,
            section_id,
            block_id,
            block_revision,
        });
    }
    if chapters.len() != sections.max(1) || chapters.iter().all(|chapter| chapter.archived) {
        return Err(UNSUPPORTED.into());
    }
    Ok(chapters)
}

fn read(
    db: &Connection,
    project: &str,
    document: Option<&str>,
    include_archived: bool,
) -> Result<Vec<Work>, String> {
    read_query(db, project, document, include_archived, SELECT_WORK)
}
fn read_query(
    db: &Connection,
    project: &str,
    document: Option<&str>,
    include_archived: bool,
    sql: &str,
) -> Result<Vec<Work>, String> {
    if !valid_id(project) || document.is_some_and(|id| !valid_id(id)) {
        return Err(UNSUPPORTED.into());
    }
    let mut statement = db.prepare_cached(sql).map_err(database_error)?;
    let mut rows = statement
        .query(params![project, document, include_archived])
        .map_err(database_error)?;
    let mut results = Vec::new();
    while let Some(row) = rows.next().map_err(database_error)? {
        let sections = count_at(row, "sections")?;
        if !row.get::<_, bool>("supported").map_err(database_error)?
            || count_at(row, "items")? != sections.max(1)
        {
            return Err(UNSUPPORTED.into());
        }
        let id: String = row.get(0).map_err(database_error)?;
        let document_id: String = row.get(1).map_err(database_error)?;
        let title: String = row.get(2).map_err(database_error)?;
        let revision: i64 = row.get(3).map_err(database_error)?;
        if !valid_id(&id)
            || !valid_id(&document_id)
            || title.trim().is_empty()
            || !(1..=MAX_REVISION).contains(&revision)
        {
            return Err(UNSUPPORTED.into());
        }
        let work = Work {
            chapters: chapters(db, &document_id, revision, sections)?,
            sectioned: sections > 0,
            id,
            document_id,
            title,
            revision,
            updated_at: row.get(4).map_err(database_error)?,
        };
        // Only verified navigation references are accepted alongside standalone
        // prose. A link never grants permission to read a mixed document partially.
        crate::project::structure::validate_links(db, project, &work)?;
        results.push(work);
    }
    Ok(results)
}

/// Classify all live documents once, including siblings the prose editor cannot
/// display. The project opener reuses these exact entries in the same transaction.
pub fn list(
    db: &Connection,
    project: &str,
) -> Result<(Vec<Work>, Vec<crate::documents::Entry>), String> {
    require_project(db, project)?;
    let catalog = crate::documents::list(db, project)?;
    crate::assembly::validate_catalog(db, project, &catalog)?;
    Ok((read(db, project, None, false)?, catalog))
}

pub fn get(db: &Connection, project: &str, document: &str) -> Result<Work, String> {
    read(db, project, Some(document), false)?
        .pop()
        .ok_or_else(|| "当前项目中找不到这份正文。".into())
}

/// Read-only preservation inspection and work metadata may inspect parked manuscripts.
pub(crate) fn get_including_archived(
    db: &Connection,
    project: &str,
    document: &str,
) -> Result<Work, String> {
    read(db, project, Some(document), true)?
        .pop()
        .ok_or_else(|| "当前项目中找不到这份正文。".into())
}

/// Strictly read-only preservation reader. Pre-006 copies have no Work archive
/// column; omit only that unavailable filter, retaining every body/shape check.
/// This cannot be used with a live writable or query-enabled connection.
pub(crate) fn get_preserved(
    db: &Connection,
    project: &str,
    document: &str,
) -> Result<Work, String> {
    if !db.is_readonly(rusqlite::MAIN_DB).map_err(database_error)?
        || !db
            .pragma_query_value(None, "query_only", |r| r.get::<_, bool>(0))
            .map_err(database_error)?
    {
        return Err(UNSUPPORTED.into());
    }
    let has_archive: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('works') WHERE name='archived_at')",
            [],
            |r| r.get(0),
        )
        .map_err(database_error)?;
    let sql = if has_archive {
        SELECT_WORK.to_owned()
    } else {
        SELECT_WORK.replace("(?3 OR w.archived_at IS NULL)", "(?3 OR 1)")
    };
    read_query(db, project, Some(document), true, &sql)?
        .pop()
        .ok_or_else(|| UNSUPPORTED.into())
}
/// The caller must install either the legacy blank placement or the reviewed
/// chapters and read the whole manuscript back in the same transaction.
pub(crate) fn create_document(
    tx: &Transaction<'_>,
    project: &str,
    name: &str,
    now: i64,
) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return Err("请输入有效的作品名称。".into());
    }
    require_project(tx, project)?;
    let duplicate: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM works WHERE project_id=?1 AND deleted_at IS NULL
                           AND archived_at IS NULL AND trim(name)=?2 COLLATE NOCASE)",
            params![project, name],
            |row| row.get(0),
        )
        .map_err(database_error)?;
    if duplicate {
        return Err("当前项目已有同名作品，请换一个名称。".into());
    }

    let work = new_id()?;
    let document = new_id()?;
    tx.execute(
        "INSERT INTO content_block_types(type_key,display_name,created_at,updated_at)
         VALUES(?1,'纯文本',?2,?2) ON CONFLICT(type_key) DO NOTHING",
        params![BLOCK_TYPE, now],
    )
    .map_err(database_error)?;
    tx.execute(
        "INSERT INTO works(id,project_id,name,created_at,updated_at) VALUES(?1,?2,?3,?4,?4)",
        params![work, project, name, now],
    )
    .map_err(database_error)?;
    tx.execute(
        "INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES(?1,?2,'正文',?3,?3)",
        params![document, work, now],
    )
    .map_err(database_error)?;
    Ok(document)
}

pub fn create(tx: &Transaction<'_>, project: &str, name: &str, now: i64) -> Result<Work, String> {
    let document = create_document(tx, project, name, now)?;
    let block = new_id()?;
    let item = new_id()?;
    tx.execute(
        "INSERT INTO content_blocks(id,origin_document_id,owner_document_id,block_type,
                                    content_json,created_at,updated_at)
         VALUES(?1,?2,?2,?3,?4,?5,?5)",
        params![block, document, BLOCK_TYPE, r#"{"text":""}"#, now],
    )
    .map_err(database_error)?;
    tx.execute(
        "INSERT INTO document_items(id,document_id,item_type,standalone_content_block_id,
                                    created_at,updated_at)
         VALUES(?1,?2,'standalone_content',?3,?4,?4)",
        params![item, document, block, now],
    )
    .map_err(database_error)?;
    get(tx, project, &document)
}

/// The command adapter has already loaded this work in the same write transaction.
pub fn set_text(
    tx: &Transaction<'_>,
    work: &Work,
    chapter: &Chapter,
    text: &str,
    now: i64,
) -> Result<i64, String> {
    if !(1..MAX_REVISION).contains(&work.revision)
        || !(1..=work.revision).contains(&chapter.block_revision)
        || !valid_id(&work.id)
        || !valid_id(&work.document_id)
        || !valid_id(&chapter.id)
        || !valid_id(&chapter.block_id)
        || chapter
            .section_id
            .as_deref()
            .is_some_and(|id| !valid_id(id))
        || chapter.archived
        || !work.chapters.contains(chapter)
    {
        return Err(CONFLICT.into());
    }
    let json = serde_json::to_string(&Body { text }).map_err(|_| "正文编码失败。")?;
    let updated = now.max(work.updated_at).max(chapter.updated_at);
    let blocks = tx
        .execute(
            "UPDATE content_blocks SET content_json=?1,updated_at=?2,revision=revision+1
             WHERE id=?3 AND owner_document_id=?4 AND origin_document_id=?4
               AND revision=?5 AND deleted_at IS NULL AND block_type=?6
               AND EXISTS (SELECT 1 FROM document_items
                           WHERE id=?7 AND document_id=?4 AND section_id IS ?8 AND sort_order=0
                             AND item_type='standalone_content' AND standalone_content_block_id=?3)
               AND NOT EXISTS (SELECT 1 FROM document_items
                               WHERE standalone_content_block_id=?3 AND id IS NOT ?7)
               AND NOT EXISTS (SELECT 1 FROM content_variant_items WHERE content_block_id=?3)",
            params![
                json,
                updated,
                chapter.block_id,
                work.document_id,
                chapter.block_revision,
                BLOCK_TYPE,
                chapter.id,
                chapter.section_id
            ],
        )
        .map_err(database_error)?;
    let documents = tx
        .execute(
            "UPDATE documents SET updated_at=?1,revision=revision+1
             WHERE id=?2 AND work_id=?3 AND revision=?4 AND deleted_at IS NULL",
            params![updated, work.document_id, work.id, work.revision],
        )
        .map_err(database_error)?;
    let works = tx
        .execute(
            "UPDATE works SET updated_at=max(updated_at,?1)
             WHERE id=?2 AND deleted_at IS NULL AND archived_at IS NULL
               AND EXISTS (SELECT 1 FROM projects WHERE id=works.project_id AND deleted_at IS NULL)",
            params![updated, work.id],
        )
        .map_err(database_error)?;
    if (blocks, documents, works) != (1, 1, 1) {
        return Err(CONFLICT.into());
    }
    Ok(work.revision + 1)
}
