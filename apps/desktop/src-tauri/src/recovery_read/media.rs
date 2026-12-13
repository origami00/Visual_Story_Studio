//! Visual asset metadata from an already verified, physically read-only copy.
//! The renderer selects an identity and hash, never a file or a disk location.
use super::{INVALID, LIMIT, Reader, ids, params, sql_error};
use crate::asset_library;
use rusqlite::Row;
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::color_png;

const STALE: &str = "RECOVERY_COPY_STALE";
const MAX_SAFE: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;

const VERSIONS: &str = "SELECT v.id AS cursor,v.asset_id,v.version_no,i.title,v.source_name,
    f.mime_type,f.file_size,f.hash,f.availability_status,f.relative_path
    FROM asset_library_versions v
    JOIN asset_library_items i ON i.asset_id=v.asset_id AND i.project_id=v.project_id
    JOIN assets f ON f.id=v.file_asset_id AND f.project_id=v.project_id
    WHERE v.project_id=?1 AND f.deleted_at IS NULL AND (f.asset_type='image' OR f.mime_type GLOB 'image/*')";

const LEGACY: &str = "SELECT f.id AS cursor,f.id,NULL,f.file_name,f.file_name,
    f.mime_type,f.file_size,f.hash,f.availability_status,f.relative_path FROM assets f
    WHERE f.project_id=?1 AND f.deleted_at IS NULL AND (f.asset_type='image' OR f.mime_type GLOB 'image/*')";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Target {
    Version {
        asset_id: String,
        version_id: String,
    },
    Inventory {
        asset_id: String,
    },
}

impl Target {
    fn ids(&self) -> (&str, &str) {
        match self {
            Self::Version {
                asset_id,
                version_id,
            } => (asset_id, version_id),
            Self::Inventory { asset_id } => (asset_id, asset_id),
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Selection {
    pub(crate) target: Target,
    pub(crate) expected_sha256: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Entry {
    pub(crate) cursor: String,
    pub(crate) target: Target,
    title: String,
    source_name: String,
    version: Option<i64>,
    pub(crate) mime_type: String,
    pub(crate) size: u64,
    pub(crate) sha256: String,
    recorded_status: String,
    pub(crate) can_preview: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Catalog {
    pub(crate) items: Vec<Entry>,
    pub(crate) next_after: Option<String>,
}

pub(crate) struct FileRecord {
    pub(crate) entry: Entry,
    // Do not serialize this object. Only the verified backup inventory uses it.
    pub(crate) relative: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Image {
    pub(crate) target: Target,
    pub(crate) sha256: String,
    pub(crate) mime_type: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) bytes_base64: String,
}

fn digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn label(value: &str, max_chars: usize) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= max_chars
        && !value.chars().any(char::is_control)
}

fn row(record: &Row<'_>) -> Result<FileRecord, String> {
    let get = |column: usize| record.get::<_, String>(column).map_err(sql_error);
    let cursor = get(0)?;
    let asset_id = get(1)?;
    let version = record.get::<_, Option<i64>>(2).map_err(sql_error)?;
    let title = get(3)?;
    let source_name = get(4)?;
    let mime_type = get(5)?;
    let size = record.get::<_, i64>(6).map_err(sql_error)?;
    let sha256 = get(7)?;
    let recorded_status = get(8)?;
    let relative = get(9)?;
    if !ids::valid_id(&cursor)
        || !ids::valid_id(&asset_id)
        || !digest(&sha256)
        || version.is_some_and(|n| !(1..=MAX_SAFE).contains(&n))
        || !(0..=MAX_SAFE).contains(&size)
        || !label(&title, 256)
        || !label(&source_name, 256)
        || !label(&mime_type, 128)
        || !matches!(
            recorded_status.as_str(),
            "available" | "missing" | "hash_mismatch" | "unverified"
        )
    {
        return Err(INVALID.into());
    }
    let target = if version.is_some() {
        Target::Version {
            asset_id,
            version_id: cursor.clone(),
        }
    } else {
        Target::Inventory { asset_id }
    };
    let size = size as u64;
    let can_preview = asset_library::supports_static_raster(&mime_type, size);
    Ok(FileRecord {
        relative,
        entry: Entry {
            cursor,
            target,
            title,
            source_name,
            version,
            mime_type,
            size,
            sha256,
            recorded_status,
            can_preview,
        },
    })
}

impl Reader<'_> {
    fn media_query(&self) -> Result<Option<&'static str>, String> {
        let schema: i64 = self
            .db
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .map_err(sql_error)?;
        Ok(match schema {
            4 => None,
            5..=15 => Some(LEGACY),
            16.. => Some(VERSIONS),
            _ => return Err(INVALID.into()),
        })
    }

    pub(crate) fn media(&self, after: Option<&str>) -> Result<Catalog, String> {
        let Some(projection) = self.media_query()? else {
            return if after.is_none() {
                Ok(Catalog {
                    items: vec![],
                    next_after: None,
                })
            } else {
                Err(STALE.into())
            };
        };
        if let Some(cursor) = after {
            if !ids::valid_id(cursor)
                || !self
                    .db
                    .prepare(&format!("SELECT 1 FROM ({projection}) WHERE cursor=?2"))
                    .map_err(sql_error)?
                    .exists(params![self.project, cursor])
                    .map_err(sql_error)?
            {
                return Err(STALE.into());
            }
        }
        let sql = format!(
            "SELECT * FROM ({projection}) WHERE (?2 IS NULL OR cursor>?2) ORDER BY cursor LIMIT ?3"
        );
        let mut query = self.db.prepare(&sql).map_err(sql_error)?;
        let mut rows = query
            .query(params![self.project, after, LIMIT as i64 + 1])
            .map_err(sql_error)?;
        let mut items = Vec::new();
        while let Some(next) = rows.next().map_err(sql_error)? {
            items.push(row(next)?.entry);
        }
        let has_more = items.len() > LIMIT;
        items.truncate(LIMIT);
        let next_after = has_more.then(|| items[LIMIT - 1].cursor.clone());
        Ok(Catalog { items, next_after })
    }

    pub(crate) fn media_file(&self, selection: &Selection) -> Result<FileRecord, String> {
        let (asset, cursor) = selection.target.ids();
        if !ids::valid_id(asset) || !ids::valid_id(cursor) || !digest(&selection.expected_sha256) {
            return Err(INVALID.into());
        }
        let projection = self.media_query()?.ok_or(STALE)?;
        let sql = format!("SELECT * FROM ({projection}) WHERE cursor=?2");
        let mut query = self.db.prepare(&sql).map_err(sql_error)?;
        let mut rows = query
            .query(params![self.project, cursor])
            .map_err(sql_error)?;
        let found = row(rows.next().map_err(sql_error)?.ok_or(STALE)?)?;
        if found.entry.target != selection.target || found.entry.sha256 != selection.expected_sha256
        {
            return Err(STALE.into());
        }
        Ok(found)
    }
}
