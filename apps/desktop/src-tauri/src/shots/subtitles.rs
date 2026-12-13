//! Authored dialogue, timed to the saved shot list in exact milliseconds.
use super::Graph;
use crate::ids;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

#[cfg(test)]
mod fixture;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use fixture::dispatch as fixture_dispatch;

const INVALID: &str = "SHOT_SUBTITLES_INVALID";
const LIMIT: &str = "SHOT_SUBTITLES_LIMIT";
const BLOCKED: &str = "SHOT_SUBTITLES_BLOCKED";
#[cfg(any(windows, test))]
const EXISTS: &str = "SHOT_SUBTITLES_EXISTS";
#[cfg(any(windows, test))]
const IO: &str = "SHOT_SUBTITLES_IO";
const MAX_SHOTS: usize = 4096;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_WEBVTT_MS: u128 = serde_jcs::MAX_SAFE_INTEGER as u128;
const MAX_SRT_MS: u128 = 100 * 60 * 60 * 1000 - 1;

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Format {
    Srt,
    Vtt,
}

impl Format {
    fn extension(self) -> &'static str {
        match self {
            Self::Srt => "srt",
            Self::Vtt => "vtt",
        }
    }

    fn limit_ms(self) -> u128 {
        match self {
            Self::Srt => MAX_SRT_MS,
            Self::Vtt => MAX_WEBVTT_MS,
        }
    }

    fn clock(self, ms: u128) -> String {
        let separator = if self == Self::Srt { ',' } else { '.' };
        format!(
            "{:02}:{:02}:{:02}{separator}{:03}",
            ms / 3_600_000,
            ms / 60_000 % 60,
            ms / 1000 % 60,
            ms % 1000
        )
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub project_id: String,
    pub work_id: String,
    shot_revision: i64,
    format: Format,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum Change {
    LineEndings,
    TabsToSpaces,
    BlankLinesRemoved,
    WebVttEntities,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Issue {
    UnknownDuration,
    UnknownStart,
    FormatRange,
    ControlCharacter { code: String },
    OverrideMarkup,
    SubRipMarkup,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    shot_id: String,
    title: String,
    start: Option<String>,
    end: Option<String>,
    cue: Option<usize>,
    text: Option<String>,
    changes: Vec<Change>,
    issues: Vec<Issue>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Preview {
    title: String,
    revision: i64,
    format: Format,
    rows: Vec<Row>,
    cue_count: usize,
    total_timecode: Option<String>,
    blocker: Option<&'static str>,
    file_name: Option<String>,
    pub(crate) seal: Option<String>,
}

pub(crate) struct Rendered {
    pub(crate) preview: Preview,
    payload: Vec<u8>,
}

// SubRip readers disagree about which entity names may omit a semicolon.
fn ambiguous_entity(text: &str) -> bool {
    text.split('&').skip(1).any(|tail| {
        tail.bytes()
            .next()
            .is_some_and(|byte| byte == b'#' || byte.is_ascii_alphanumeric())
    })
}

fn text_for_cue(source: &str, format: Format) -> Result<(Option<String>, Vec<Change>), Issue> {
    if let Some(ch) = source.chars().find(|ch| {
        (ch.is_control() && !matches!(ch, '\r' | '\n' | '\t'))
            || matches!(ch, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
    }) {
        return Err(Issue::ControlCharacter {
            code: format!("U+{:04X}", ch as u32),
        });
    }
    if ["{\\", "\\N", "\\n", "\\h"]
        .iter()
        .any(|mark| source.contains(mark))
    {
        return Err(Issue::OverrideMarkup);
    }
    if format == Format::Srt && (source.contains(['<', '>']) || ambiguous_entity(source)) {
        return Err(Issue::SubRipMarkup);
    }
    if source.trim().is_empty() {
        return Ok((None, Vec::new()));
    }
    let mut changes = Vec::new();
    let mut text = source.to_owned();
    if text.contains('\r') {
        text = text.replace("\r\n", "\n").replace('\r', "\n");
        changes.push(Change::LineEndings);
    }
    if text.contains('\t') {
        text = text.replace('\t', "    ");
        changes.push(Change::TabsToSpaces);
    }
    if text.split('\n').any(|line| line.trim().is_empty()) {
        text = text
            .split('\n')
            .filter(|line| !line.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        changes.push(Change::BlankLinesRemoved);
    }
    if format == Format::Vtt && text.contains(['&', '<', '>']) {
        text = text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        changes.push(Change::WebVttEntities);
    }
    Ok((Some(text), changes))
}

pub(crate) fn render(project: &str, request: &Request, graph: &Graph) -> Result<Rendered, String> {
    if project != request.project_id
        || !ids::valid_id(project)
        || !ids::valid_id(&request.work_id)
        || request.shot_revision < 0
    {
        return Err(INVALID.into());
    }
    if graph.revision != request.shot_revision {
        return Err("REVISION_CONFLICT".into());
    }
    if graph.shots.len() > MAX_SHOTS {
        return Err(LIMIT.into());
    }
    let format = request.format;
    let mut payload = if format == Format::Vtt {
        "WEBVTT\n\n".to_owned()
    } else {
        String::new()
    };
    let mut elapsed = Some(0u128);
    let mut rows = Vec::with_capacity(graph.shots.len());
    let mut cues = 0;
    let mut preview_bytes = 0usize;
    for shot in &graph.shots {
        let mut issues = Vec::new();
        let start = elapsed;
        if start.is_none() {
            issues.push(Issue::UnknownStart);
        }
        elapsed = match (start, shot.duration_ms) {
            (_, Some(duration)) if duration <= 0 => return Err(INVALID.into()),
            (_, None) => {
                issues.push(Issue::UnknownDuration);
                None
            }
            (Some(ms), Some(duration)) => Some(
                ms.checked_add(u128::try_from(duration).map_err(|_| INVALID)?)
                    .ok_or(LIMIT)?,
            ),
            (None, Some(_)) => None,
        };
        if start
            .into_iter()
            .chain(elapsed)
            .any(|ms| ms > format.limit_ms())
        {
            issues.push(Issue::FormatRange);
        }
        let (text, changes) = match text_for_cue(&shot.brief.dialogue, format) {
            Ok(data) => data,
            Err(issue) => {
                issues.push(issue);
                (None, Vec::new())
            }
        };
        preview_bytes = preview_bytes
            .checked_add(text.as_ref().map_or(0, String::len))
            .ok_or(LIMIT)?;
        if preview_bytes > MAX_BYTES {
            return Err(LIMIT.into());
        }
        let start = start.map(|ms| format.clock(ms));
        let end = elapsed.map(|ms| format.clock(ms));
        let cue = if issues.is_empty()
            && let (Some(start), Some(end), Some(text)) = (&start, &end, &text)
        {
            cues += 1;
            writeln!(payload, "{cues}\n{start} --> {end}\n{text}\n").map_err(|_| LIMIT)?;
            if payload.len() > MAX_BYTES {
                return Err(LIMIT.into());
            }
            Some(cues)
        } else {
            None
        };
        rows.push(Row {
            shot_id: shot.id.clone(),
            title: shot.title.clone(),
            start,
            end,
            cue,
            text,
            changes,
            issues,
        });
    }
    let blocker = if rows.is_empty() {
        Some("emptyTable")
    } else if rows.iter().any(|row| !row.issues.is_empty()) {
        Some("shotIssues")
    } else if cues == 0 {
        Some("noDialogue")
    } else {
        None
    };
    let (seal, file_name, payload) = if blocker.is_none() {
        let mut digest = Sha256::new();
        digest.update(b"vss.shot-dialogue-subtitles.v1\0");
        digest.update(serde_json::to_vec(request).map_err(|_| INVALID)?);
        digest.update([0]);
        digest.update(serde_json::to_vec(&(&graph.work_title, &rows)).map_err(|_| INVALID)?);
        digest.update([0]);
        digest.update(payload.as_bytes());
        let seal = format!("{:x}", digest.finalize());
        let file_name = format!("shot-dialogue-{}.{}", &seal[..20], format.extension());
        (Some(seal), Some(file_name), payload.into_bytes())
    } else {
        (None, None, Vec::new())
    };
    Ok(Rendered {
        preview: Preview {
            title: graph.work_title.clone(),
            revision: graph.revision,
            format,
            rows,
            cue_count: cues,
            total_timecode: elapsed.map(|ms| format.clock(ms)),
            blocker,
            file_name,
            seal,
        },
        payload,
    })
}

impl Rendered {
    pub(crate) fn check_seal(&self, seal: &str) -> Result<(), String> {
        let expected = self.preview.seal.as_deref().ok_or(BLOCKED)?;
        if expected != seal {
            return Err("REVISION_CONFLICT".into());
        }
        Ok(())
    }

    pub(crate) fn into_publication(self, seal: &str) -> Result<(String, Vec<u8>), String> {
        self.check_seal(seal)?;
        Ok((self.preview.file_name.ok_or(BLOCKED)?, self.payload))
    }

    #[cfg(windows)]
    pub(crate) fn publish(
        self,
        folder: &crate::folder::FolderGuard,
        seal: &str,
    ) -> Result<String, String> {
        let (name, payload) = self.into_publication(seal)?;
        folder.verify()?;
        let path = folder.path().join(&name);
        if std::fs::symlink_metadata(&path).is_ok() {
            return Err(EXISTS.into());
        }
        let mut contents = Some(payload);
        crate::export::disk::publish_rendered(
            folder,
            std::slice::from_ref(&name),
            None,
            None,
            &std::sync::atomic::AtomicBool::new(false),
            |_| contents.take().ok_or_else(|| IO.into()),
        )
        .map_err(|_| {
            if std::fs::symlink_metadata(&path).is_ok() {
                EXISTS
            } else {
                IO
            }
        })?;
        Ok(name)
    }
}
