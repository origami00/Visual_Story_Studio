use super::*;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::path::Path;

pub(crate) fn dispatch(
    root: &Path,
    db: &Connection,
    project: &str,
    command: &str,
    args: &Value,
) -> Result<Value, String> {
    let directory = root.join("synthetic-shot-subtitles");
    if command == "reopen_shot_subtitles_fixture" {
        if args["projectId"] != project {
            return Err(INVALID.into());
        }
        let name = args["name"].as_str().ok_or(INVALID)?;
        let (stem, ext) = name.rsplit_once('.').ok_or(INVALID)?;
        let fingerprint = stem.strip_prefix("shot-dialogue-").ok_or(INVALID)?;
        if !matches!(ext, "srt" | "vtt")
            || fingerprint.len() != 20
            || !fingerprint
                .bytes()
                .all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
        {
            return Err(INVALID.into());
        }
        return Ok(json!(
            std::fs::read_to_string(directory.join(name)).map_err(|_| IO)?
        ));
    }
    let request: Request = serde_json::from_value(args["request"].clone()).map_err(|_| INVALID)?;
    if request.project_id != project {
        return Err(INVALID.into());
    }
    let graph = super::super::read(db, project, &request.work_id)?;
    let rendered = render(project, &request, &graph)?;
    if command == "preview_shot_subtitles" {
        return Ok(json!(rendered.preview));
    }
    if command != "publish_shot_subtitles" {
        return Err(INVALID.into());
    }
    let seal = args["seal"].as_str().ok_or(INVALID)?;
    rendered.check_seal(seal)?;
    std::fs::create_dir_all(&directory).map_err(|_| IO)?;
    #[cfg(windows)]
    let name = rendered.publish(&crate::folder::FolderGuard::open(&directory)?, seal)?;
    #[cfg(not(windows))]
    let name = {
        use std::io::{ErrorKind, Write};
        let (name, bytes) = rendered.into_publication(seal)?;
        let mut file = tempfile::NamedTempFile::new_in(&directory).map_err(|_| IO)?;
        file.write_all(&bytes).map_err(|_| IO)?;
        file.as_file().sync_all().map_err(|_| IO)?;
        file.persist_noclobber(directory.join(&name))
            .map_err(|failure| {
                if failure.error.kind() == ErrorKind::AlreadyExists {
                    EXISTS
                } else {
                    IO
                }
            })?;
        name
    };
    Ok(json!(name))
}
