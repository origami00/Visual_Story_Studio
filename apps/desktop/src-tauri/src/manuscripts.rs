//! Schema 004 standalone prose. The command adapter owns the transaction and history.
use crate::ids::new_id;
use rusqlite::{Connection, Transaction, params};

const BLOCK_TYPE: &str = "vss.plain_text.v1";
const UNSUPPORTED: &str = "作品包含当前编辑器无法完整读取的内容，已停止操作。";
const CONFLICT: &str = "正文版本已变更，请保留当前内容并重新打开作品。";
const MAX_REVISION: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    pub id: String,
    pub document_id: String,
    pub title: String,
    pub text: String,
    pub revision: i64,
    pub updated_at: i64,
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
    SELECT w.id, d.id, w.name, d.revision, d.updated_at, b.id, b.content_json,
           (w.work_type='novel' AND d.editor_type='novel' AND d.format='prose'
            AND d.assembly_mode='custom' AND d.revision=b.revision
            AND i.item_type='standalone_content'
            AND b.origin_document_id=d.id AND b.owner_document_id=d.id
            AND b.deleted_at IS NULL AND b.block_type=?3
            AND t.category='text' AND t.is_container=0 AND t.schema_version=1
            AND t.schema_json IS NULL AND json_type(b.content_json)='object'
            AND NOT EXISTS (SELECT 1 FROM documents other WHERE other.work_id=w.id
                            AND other.deleted_at IS NULL AND other.id IS NOT d.id)
            AND NOT EXISTS (SELECT 1 FROM document_node_links WHERE document_id=d.id)
            AND NOT EXISTS (SELECT 1 FROM document_sections WHERE document_id=d.id)
            AND NOT EXISTS (SELECT 1 FROM document_items other WHERE other.document_id=d.id
                            AND other.id IS NOT i.id)
            AND NOT EXISTS (SELECT 1 FROM content_blocks other WHERE other.owner_document_id=d.id
                            AND other.deleted_at IS NULL AND other.id IS NOT b.id)
           ) IS TRUE AS supported
    FROM projects p
    JOIN works w ON w.project_id=p.id AND w.deleted_at IS NULL
    LEFT JOIN documents d ON d.work_id=w.id AND d.deleted_at IS NULL
    LEFT JOIN document_items i ON i.document_id=d.id AND i.section_id IS NULL AND i.sort_order=0
    LEFT JOIN content_blocks b ON b.id=i.standalone_content_block_id
    LEFT JOIN content_block_types t ON t.type_key=b.block_type
    WHERE p.id=?1 AND p.deleted_at IS NULL AND (?2 IS NULL OR d.id=?2)
    ORDER BY d.updated_at DESC, w.created_at DESC, w.id";

fn read(
    db: &Connection,
    project: &str,
    document: Option<&str>,
) -> Result<Vec<(Work, String)>, String> {
    let mut statement = db.prepare_cached(SELECT_WORK).map_err(database_error)?;
    let mut rows = statement
        .query(params![project, document, BLOCK_TYPE])
        .map_err(database_error)?;
    let mut results = Vec::new();
    while let Some(row) = rows.next().map_err(database_error)? {
        if !row.get::<_, bool>("supported").map_err(database_error)? {
            return Err(UNSUPPORTED.into());
        }
        let json = row
            .get_ref(6)
            .map_err(database_error)?
            .as_str()
            .map_err(|_| UNSUPPORTED)?;
        let body: Body<String> = serde_json::from_str(json).map_err(|_| UNSUPPORTED)?;
        let work = Work {
            id: row.get(0).map_err(database_error)?,
            document_id: row.get(1).map_err(database_error)?,
            title: row.get(2).map_err(database_error)?,
            revision: row.get(3).map_err(database_error)?,
            updated_at: row.get(4).map_err(database_error)?,
            text: body.text,
        };
        if work.title.trim().is_empty() || !(1..=MAX_REVISION).contains(&work.revision) {
            return Err(UNSUPPORTED.into());
        }
        results.push((work, row.get(5).map_err(database_error)?));
    }
    Ok(results)
}

pub fn list(db: &Connection, project: &str) -> Result<Vec<Work>, String> {
    require_project(db, project)?;
    Ok(read(db, project, None)?
        .into_iter()
        .map(|(work, _)| work)
        .collect())
}

fn selected(db: &Connection, project: &str, document: &str) -> Result<(Work, String), String> {
    read(db, project, Some(document))?
        .pop()
        .ok_or_else(|| "当前项目中找不到这份正文。".into())
}

pub fn get(db: &Connection, project: &str, document: &str) -> Result<Work, String> {
    selected(db, project, document).map(|(work, _)| work)
}

pub fn create(tx: &Transaction<'_>, project: &str, name: &str, now: i64) -> Result<Work, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return Err("请输入有效的作品名称。".into());
    }
    require_project(tx, project)?;
    let duplicate: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM works WHERE project_id=?1 AND deleted_at IS NULL
                           AND trim(name)=?2 COLLATE NOCASE)",
            params![project, name],
            |row| row.get(0),
        )
        .map_err(database_error)?;
    if duplicate {
        return Err("当前项目已有同名作品，请换一个名称。".into());
    }

    let work = new_id()?;
    let document = new_id()?;
    let block = new_id()?;
    let item = new_id()?;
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

pub fn set_text(
    tx: &Transaction<'_>,
    project: &str,
    document: &str,
    expected: i64,
    text: &str,
    now: i64,
) -> Result<i64, String> {
    let (work, block) = selected(tx, project, document)?;
    if work.revision != expected || expected >= MAX_REVISION {
        return Err(CONFLICT.into());
    }
    let json = serde_json::to_string(&Body { text }).map_err(|_| "正文编码失败。")?;
    let updated = now.max(work.updated_at);
    let blocks = tx
        .execute(
            "UPDATE content_blocks SET content_json=?1,updated_at=?2,revision=revision+1
             WHERE id=?3 AND owner_document_id=?4 AND revision=?5 AND deleted_at IS NULL",
            params![json, updated, block, document, expected],
        )
        .map_err(database_error)?;
    let documents = tx
        .execute(
            "UPDATE documents SET updated_at=?1,revision=revision+1
             WHERE id=?2 AND work_id=?3 AND revision=?4 AND deleted_at IS NULL",
            params![updated, document, work.id, expected],
        )
        .map_err(database_error)?;
    let works = tx
        .execute(
            "UPDATE works SET updated_at=max(updated_at,?1)
             WHERE id=?2 AND project_id=?3 AND deleted_at IS NULL",
            params![updated, work.id, project],
        )
        .map_err(database_error)?;
    if (blocks, documents, works) != (1, 1, 1) {
        return Err(CONFLICT.into());
    }
    Ok(expected + 1)
}
