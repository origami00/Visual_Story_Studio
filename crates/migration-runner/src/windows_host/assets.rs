//! D09 inventory derived from the sealed project database and pinned files.
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::Read;

use rusqlite::Connection;
use sha2::{Digest, Sha256};

use super::{FileId, Pin, Result, SCHEMA, SQL, WithCode, fs, invalid};
use crate::lineage::D09_SCHEMA;
use crate::{ErrorCode, MigrationError};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AssetRow {
    id: String,
    project_id: String,
    asset_type: String,
    file_name: String,
    relative_path: String,
    mime_type: String,
    file_size: i64,
    hash: String,
    availability_status: String,
    metadata_json: String,
    created_at: i64,
    updated_at: i64,
    deleted_at: Option<i64>,
    revision: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AssetManifest {
    format: u32,
    pub rows: Vec<AssetRow>,
    source_identities: Vec<FileId>,
}

pub(super) struct AssetFile {
    pub relative: String,
    pub bytes: u64,
    pub sha256: String,
    pub pin: Pin,
}

pub(super) struct SealedAssets {
    pub manifest: Option<AssetManifest>,
    pub files: Vec<AssetFile>,
    pub directories: Vec<Pin>,
}

impl SealedAssets {
    /// Compares the archived database rows. Native identities are separately
    /// recorded and checked for each archive or offline candidate.
    pub fn compare_rows(&self, expected: Option<&AssetManifest>) -> Result<()> {
        match (&self.manifest, expected) {
            (None, None) => Ok(()),
            (Some(actual), Some(expected))
                if actual.format == expected.format && actual.rows == expected.rows =>
            {
                Ok(())
            }
            _ => Err(invalid(
                "D09 asset manifest differs from the sealed database inventory",
            )),
        }
    }

    pub fn copy_to(&self, root: &Path, owner: &str) -> Result<()> {
        for file in &self.files {
            let part = parse_relative(&file.relative)?;
            let mut parent = root.join("assets");
            let mut pins = vec![Pin::dir(&parent, owner)?];
            for component in &part[..part.len() - 1] {
                parent.push(component);
                match fs::create_dir(&parent) {
                    Ok(()) => (),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
                    Err(error) => {
                        return Err(MigrationError::new(ErrorCode::DatabasePathInvalid, error));
                    }
                }
                pins.push(Pin::dir(&parent, owner)?);
            }
            let path = parent.join(part.last().expect("asset path has a leaf"));
            let mut output = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .code(ErrorCode::DatabasePathInvalid)?;
            let mut original = file.pin.offline_reader()?;
            if std::io::copy(&mut original, &mut output).code(ErrorCode::DatabasePathInvalid)?
                != file.bytes
            {
                return Err(invalid("D09 asset length changed while copying"));
            }
            output.sync_all().code(ErrorCode::DatabasePathInvalid)?;
        }
        Ok(())
    }
}

pub fn parse_relative(relative: &str) -> Result<Vec<&str>> {
    let mut path = relative.split('/');
    if path.next() != Some("assets") {
        return Err(invalid("D09 relative path must be below assets/"));
    }
    let components: Vec<_> = path.collect();
    if components.is_empty()
        || components.len() > 64
        || components.iter().any(|name| {
            name.is_empty()
                || *name == "."
                || *name == ".."
                || name.ends_with(['.', ' '])
                || name.chars().any(|c| {
                    c.is_control() || matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
                })
                || reserved(name)
        })
    {
        return Err(invalid(format!("unsafe D09 relative path {relative:?}")));
    }
    Ok(components)
}

fn reserved(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    ["COM", "LPT"].iter().any(|prefix| {
        base.strip_prefix(prefix).is_some_and(|suffix| {
            matches!(
                suffix,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}

pub(super) fn seal(
    db: &Connection,
    schema: i64,
    root: &Path,
    owner: &str,
    project: &str,
) -> Result<SealedAssets> {
    let asset_root = root.join("assets");
    if schema == SCHEMA {
        let pin = Pin::dir(&asset_root, owner)?;
        super::relocate::exact_inventory(&asset_root, &[])?;
        return Ok(SealedAssets {
            manifest: None,
            files: Vec::new(),
            directories: vec![pin],
        });
    }
    if schema != D09_SCHEMA {
        return Err(invalid("unsupported D09 inventory schema"));
    }
    let mut stmt = db
        .prepare(
            "SELECT id,project_id,asset_type,file_name,relative_path,mime_type,file_size,hash,
         availability_status,metadata_json,created_at,updated_at,deleted_at,revision
         FROM assets ORDER BY relative_path COLLATE BINARY",
        )
        .code(SQL)?;
    let rows = stmt
        .query_map([], |row| {
            Ok(AssetRow {
                id: row.get(0)?,
                project_id: row.get(1)?,
                asset_type: row.get(2)?,
                file_name: row.get(3)?,
                relative_path: row.get(4)?,
                mime_type: row.get(5)?,
                file_size: row.get(6)?,
                hash: row.get(7)?,
                availability_status: row.get(8)?,
                metadata_json: row.get(9)?,
                created_at: row.get(10)?,
                updated_at: row.get(11)?,
                deleted_at: row.get(12)?,
                revision: row.get(13)?,
            })
        })
        .code(SQL)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .code(SQL)?;
    let mut tree = BTreeMap::<PathBuf, BTreeSet<String>>::new();
    tree.insert(asset_root.clone(), BTreeSet::new());
    let mut files = BTreeMap::new();
    for row in &rows {
        if row.project_id != project {
            return Err(invalid("D09 row belongs to a different project"));
        }
        if row.availability_status != "available" {
            return Err(invalid(format!(
                "D09 {}: {}",
                row.availability_status, row.relative_path
            )));
        }
        let components = parse_relative(&row.relative_path)?;
        let mut parent = asset_root.clone();
        for (index, name) in components.iter().enumerate() {
            tree.entry(parent.clone())
                .or_default()
                .insert((*name).into());
            parent.push(name);
            if index + 1 != components.len() {
                tree.entry(parent.clone()).or_default();
            }
        }
        if files.insert(parent, row).is_some() {
            return Err(invalid("duplicate D09 asset location"));
        }
    }
    let root_pin = Pin::dir(&asset_root, owner)?;
    let volume = root_pin.id.volume_serial;
    let mut directories = vec![root_pin];
    let mut inputs = BTreeMap::new();
    let mut identities = HashSet::new();
    for (dir, names) in tree {
        if super::native_files::absent(&dir)? {
            return Err(invalid(format!("D09 missing directory {}", dir.display())));
        }
        if dir != asset_root {
            let pin = Pin::dir(&dir, owner)?;
            if pin.id.volume_serial != volume {
                return Err(invalid("D09 asset directory left its pinned NTFS volume"));
            }
            directories.push(pin);
        }
        let actual = super::relocate::entries(&dir)?;
        for name in &names {
            if !actual.contains(name) {
                return Err(invalid(format!("D09 missing {}", dir.join(name).display())));
            }
        }
        if actual.len() != names.len() {
            return Err(invalid(format!(
                "D09 unverified asset inventory in {}",
                dir.display()
            )));
        }
        for name in names {
            if let Some(row) = files.get(&dir.join(&name)) {
                let path = dir.join(name);
                let pin = Pin::offline_file(&path, owner)?;
                if pin.id.volume_serial != volume {
                    return Err(invalid("D09 asset file left its pinned NTFS volume"));
                }
                if !identities.insert((pin.id.volume_serial, pin.id.file_id)) {
                    return Err(invalid("D09 asset FileID collision"));
                }
                let mut reader = pin.offline_reader()?;
                let mut hasher = Sha256::new();
                let mut buffer = [0_u8; 65536];
                let mut bytes = 0_u64;
                loop {
                    let read = reader
                        .read(&mut buffer)
                        .code(ErrorCode::DatabasePathInvalid)?;
                    if read == 0 {
                        break;
                    }
                    bytes += read as u64;
                    hasher.update(&buffer[..read]);
                }
                let sha256 = format!("{:x}", hasher.finalize());
                if u64::try_from(row.file_size).ok() != Some(bytes) || sha256 != row.hash {
                    return Err(invalid(format!("D09 hash_mismatch: {}", row.relative_path)));
                }
                inputs.insert(
                    row.relative_path.clone(),
                    AssetFile {
                        relative: row.relative_path.clone(),
                        bytes,
                        sha256,
                        pin,
                    },
                );
            }
        }
    }
    let files = inputs.into_values().collect::<Vec<_>>();
    if files.len() != rows.len() {
        return Err(invalid(
            "D09 asset path cannot be distinguished from a directory",
        ));
    }
    Ok(SealedAssets {
        manifest: Some(AssetManifest {
            format: 1,
            rows,
            source_identities: files.iter().map(|file| file.pin.id).collect(),
        }),
        files,
        directories,
    })
}
