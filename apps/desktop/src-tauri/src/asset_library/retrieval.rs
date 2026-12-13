use super::{Physical, playback::Request, require, storage};
use crate::{copy_text::file_stem, save::sql_error};
use rusqlite::{Connection, params};
use serde::Serialize;
use std::path::Path;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Receipt {
    asset_id: String,
    version_id: String,
    file_name: String,
    sha256: String,
}

fn file_name(source: &str) -> String {
    let source = Path::new(source);
    let stem = source
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("附件");
    let extension = source
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let allowed = [
        "txt", "md", "pdf", "zip", "csv", "docx", "xlsx", "pptx", "json", "psd", "blend", "obj",
        "glb",
    ];
    let extension = if allowed.contains(&extension.as_str()) {
        extension.as_str()
    } else {
        "bin"
    };
    format!("{}.{}", file_stem(stem), extension)
}

fn source(
    db: &Connection,
    project: &str,
    request: &Request,
) -> Result<(String, Physical, String), String> {
    require(project == request.project_id, super::SCOPE)?;
    require(
        storage::revision(db, project)? == request.library_revision,
        "REVISION_CONFLICT",
    )?;
    let (version, file) =
        storage::resolve(db, project, &request.asset_id, Some(&request.version_id))?;
    require(file.kind == "attachment", "ASSET_COPY_UNSUPPORTED")?;
    let source: String = db.query_row(
        "SELECT source_name FROM asset_library_versions WHERE id=?1 AND asset_id=?2 AND project_id=?3",
        params![version, request.asset_id, project], |row| row.get(0),
    ).map_err(sql_error)?;
    Ok((version, file, file_name(&source)))
}

#[cfg(windows)]
pub(super) fn authorize(db: &Connection, project: &str, request: &Request) -> Result<(), String> {
    source(db, project, request).map(drop)
}

pub(super) fn retrieve(
    db: &Connection,
    project: &str,
    request: &Request,
    copy: impl FnOnce(&Physical, &str) -> Result<(), String>,
) -> Result<Receipt, String> {
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let (version_id, file, file_name) = source(&tx, project, request)?;
    copy(&file, &file_name)?;
    tx.commit().map_err(sql_error)?;
    Ok(Receipt {
        asset_id: request.asset_id.clone(),
        version_id,
        file_name,
        sha256: file.sha256,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_common_attachment_names_and_uses_binary_for_active_extensions() {
        assert_eq!(file_name("合成说明.TXT"), "合成说明.txt");
        assert_eq!(file_name("launch.exe"), "launch.bin");
        assert_eq!(file_name("CON.PDF"), "_CON.pdf");
    }
}
