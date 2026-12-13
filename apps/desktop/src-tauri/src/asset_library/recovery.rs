//! Discover only self-identifying, unregistered deposits. Enumeration grants no write.
use super::{CHANGED, INVALID, Selected, UNAVAILABLE};
use crate::{folder::FolderGuard, save};
use rusqlite::{Connection, params};
use serde::Serialize;
use std::{collections::HashSet, fs, io::ErrorKind};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Candidate {
    key: String,
    sha256: String,
    mime_type: &'static str,
    size: u64,
}
#[derive(Default, Serialize)]
pub(crate) struct RecoveryList {
    candidates: Vec<Candidate>,
    rejected: usize,
}

fn canonical_key(name: &str) -> bool {
    let Some((digest, extension)) = name.strip_prefix("vss-").and_then(|v| v.split_once('.'))
    else {
        return false;
    };
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && matches!(
            extension,
            "png"
                | "jpg"
                | "gif"
                | "webp"
                | "wav"
                | "mp3"
                | "flac"
                | "ogg"
                | "m4a"
                | "mp4"
                | "webm"
                | "bin"
        )
}
fn inspect(directory: &FolderGuard, key: &str) -> Result<(Selected, Candidate), String> {
    if !canonical_key(key) {
        return Err(INVALID.into());
    }
    let mut selected = Selected::open(directory.path().join(key))?;
    let input = selected.inspect()?;
    if input.deposit_name() != key {
        return Err(CHANGED.into());
    }
    selected.recovered = true;
    Ok((
        selected,
        Candidate {
            key: key.to_owned(),
            sha256: input.sha256,
            mime_type: input.media.mime,
            size: input.size,
        },
    ))
}

pub(crate) fn list_candidates(
    db: &Connection,
    root: &FolderGuard,
    project: &str,
) -> Result<RecoveryList, String> {
    root.verify()?;
    let mut result = RecoveryList::default();
    let path = root.path().join("assets");
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(result),
        Err(_) => return Err(UNAVAILABLE.into()),
        Ok(_) => {}
    }
    let directory = FolderGuard::open(&path)?;
    let mut statement = db
        .prepare("SELECT relative_path FROM assets WHERE project_id=?1")
        .map_err(save::sql_error)?;
    let registered = statement
        .query_map([project], |r| r.get::<_, String>(0))
        .map_err(save::sql_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(save::sql_error)?
        .into_iter()
        .map(|s| s.to_ascii_lowercase())
        .collect::<HashSet<_>>();
    for entry in fs::read_dir(directory.path()).map_err(|_| UNAVAILABLE)? {
        let entry = entry.map_err(|_| UNAVAILABLE)?;
        let name = entry.file_name();
        let Some(key) = name.to_str() else { continue };
        if !canonical_key(key) || registered.contains(&format!("assets/{key}")) {
            continue;
        }
        match inspect(&directory, key) {
            Ok((_, candidate)) => result.candidates.push(candidate),
            Err(_) => result.rejected += 1,
        }
    }
    directory.verify()?;
    result.candidates.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(result)
}
pub(crate) fn select_candidate(
    db: &Connection,
    root: &FolderGuard,
    project: &str,
    key: &str,
) -> Result<Selected, String> {
    if !canonical_key(key) {
        return Err(INVALID.into());
    }
    let registered:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM assets WHERE project_id=?1 AND relative_path=?2 COLLATE NOCASE)",
        params![project,format!("assets/{key}")],|r|r.get(0)).map_err(save::sql_error)?;
    if registered {
        return Err("ASSET_ALREADY_REGISTERED".into());
    }
    root.verify()?;
    let directory = FolderGuard::open(&root.path().join("assets"))?;
    inspect(&directory, key).map(|(source, _)| source)
}
