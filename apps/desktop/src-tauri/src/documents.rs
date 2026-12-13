//! Typed catalog: classify every active document before projecting either editor.
//! Never hide an unknown or damaged sibling behind a filtered prose query.
use crate::{ids, save::sql_error};
use rusqlite::{Connection, params};

pub(crate) const UNSUPPORTED: &str = "DOCUMENT_UNSUPPORTED";
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Entry {
    pub document_id: String,
    pub work_id: String,
    pub title: String,
    pub kind: String,
    #[serde(skip)]
    pub(crate) archived: bool,
}
pub(crate) fn list(db: &Connection, project: &str) -> Result<Vec<Entry>, String> {
    if !ids::valid_id(project) {
        return Err(UNSUPPORTED.into());
    }
    let mut query = db.prepare("SELECT w.id,d.id,d.title,d.document_type,d.format,d.editor_type,d.assembly_mode,d.revision,d.status='archived'
        FROM works w LEFT JOIN documents d ON d.work_id=w.id AND d.deleted_at IS NULL
        WHERE w.project_id=?1 AND w.deleted_at IS NULL AND w.archived_at IS NULL ORDER BY d.created_at,d.id").map_err(sql_error)?;
    let mut rows = query.query(params![project]).map_err(sql_error)?;
    let mut result = vec![];
    while let Some(row) = rows.next().map_err(sql_error)? {
        let work: String = row.get(0).map_err(sql_error)?;
        let document: Option<String> = row.get(1).map_err(sql_error)?;
        let document = document.ok_or(UNSUPPORTED)?;
        let title: String = row.get(2).map_err(sql_error)?;
        let typ: String = row.get(3).map_err(sql_error)?;
        let format: String = row.get(4).map_err(sql_error)?;
        let editor: String = row.get(5).map_err(sql_error)?;
        let assembly: String = row.get(6).map_err(sql_error)?;
        let revision: i64 = row.get(7).map_err(sql_error)?;
        let kind = match (
            typ.as_str(),
            format.as_str(),
            editor.as_str(),
            assembly.as_str(),
        ) {
            ("notes" | "novel", "prose", "novel", "custom") => "novel",
            ("novel", "prose", "assembly", "custom") => "assembly",
            ("screenplay", "screenplay", "screenplay", "custom") => "screenplay",
            _ => return Err(UNSUPPORTED.into()),
        };
        if !ids::valid_id(&work)
            || !ids::valid_id(&document)
            || ids::title(&title).is_err()
            || !(1..=serde_jcs::MAX_SAFE_INTEGER as i64).contains(&revision)
        {
            return Err(UNSUPPORTED.into());
        }
        result.push(Entry {
            document_id: document,
            work_id: work,
            title,
            kind: kind.into(),
            archived: row.get(8).map_err(sql_error)?,
        });
    }
    Ok(result)
}
