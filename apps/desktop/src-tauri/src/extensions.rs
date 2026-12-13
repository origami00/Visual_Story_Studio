//! A bounded declarative extension contract. User manifests supply data only.
mod contract;
mod execute;
mod registry;
mod review;
mod selections;
#[cfg(test)]
mod tests;

pub(crate) use contract::Manifest;
pub(crate) use execute::{Preview, RunRequest, calculate};
pub(crate) use registry::{ChangeRequest, Settings, Summary};
pub(crate) use selections::{Selection, SelectionState};

use crate::{ids, manuscripts, save::sql_error};
use rusqlite::Connection;
use std::fs::Metadata;

pub(crate) fn regular_handle(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT,
        };
        if metadata.file_attributes()
            & (FILE_ATTRIBUTE_DEVICE | FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_REPARSE_POINT)
            != 0
        {
            return false;
        }
    }
    metadata.is_file()
}

pub(crate) fn preview_saved(
    db: &Connection,
    project: &str,
    manifest: &Manifest,
    request: &RunRequest,
) -> Result<Preview, String> {
    if request.project_id != project {
        return Err("EXTENSION_PERMISSION_DENIED".into());
    }
    if !ids::valid_id(&request.document_id) || !ids::valid_id(&request.chapter_id) {
        return Err("EXTENSION_DOCUMENT_CHANGED".into());
    }
    let read = db.unchecked_transaction().map_err(sql_error)?;
    let current: bool = read
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id
         WHERE d.id=?1 AND w.project_id=?2 AND d.revision=?3 AND d.deleted_at IS NULL
         AND d.status<>'archived' AND w.deleted_at IS NULL AND w.archived_at IS NULL)",
            rusqlite::params![request.document_id, project, request.document_revision],
            |row| row.get(0),
        )
        .map_err(sql_error)?;
    if !current {
        return Err("EXTENSION_DOCUMENT_CHANGED".into());
    }
    let saved = manuscripts::get(&read, project, &request.document_id)?;
    if saved.revision != request.document_revision {
        return Err("EXTENSION_DOCUMENT_CHANGED".into());
    }
    let chapter = saved
        .chapters
        .iter()
        .find(|chapter| chapter.id == request.chapter_id && !chapter.archived)
        .ok_or("EXTENSION_DOCUMENT_CHANGED")?;
    let result = calculate(manifest, request, &chapter.title, &chapter.text)?;
    read.commit().map_err(sql_error)?;
    Ok(result)
}
