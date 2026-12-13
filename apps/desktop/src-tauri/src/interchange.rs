//! Bounded local screenplay exchange. Parsing and rendering consume data only.
mod fdx;
mod fidelity;
mod fountain;
mod model;
mod selections;
#[cfg(test)]
mod tests;

pub(crate) use selections::{ExchangeSelections, ImportRequest};

use crate::{
    creative_recovery, ids,
    save::sql_error,
    screenplay::{self, Line, Snapshot},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub(crate) const MAX_INPUT: usize = 4 * 1024 * 1024;
const MAX_OUTPUT: usize = 8 * 1024 * 1024;
const MAX_PARAGRAPHS: usize = 40_000;
const INVALID: &str = "INTERCHANGE_INVALID";
const LIMIT: &str = "INTERCHANGE_LIMIT";
const UNSUPPORTED: &str = "INTERCHANGE_UNSUPPORTED";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Format {
    Fountain,
    Fdx,
}

impl Format {
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Fountain => "fountain",
            Self::Fdx => "fdx",
        }
    }
}

pub(crate) struct Parsed {
    pub source: Source,
    pub suggested_title: String,
    pub lines: Vec<Line>,
    warnings: BTreeSet<&'static str>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Source {
    pub format: Format,
    pub file_name: String,
    pub sha256: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImportPreview {
    pub token: String,
    source: Source,
    suggested_title: String,
    paragraph_count: usize,
    scene_count: usize,
    sample: Vec<Sample>,
    warnings: Vec<&'static str>,
}

#[derive(Serialize)]
struct Sample {
    kind: String,
    text: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ExportRequest {
    pub project_id: String,
    pub work_id: String,
    pub document_id: String,
    pub revision: i64,
    pub format: Format,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExportPreview {
    pub token: String,
    pub file_name: String,
    sample: String,
    truncated: bool,
    warnings: Vec<&'static str>,
    pub source_sha256: String,
    fidelity: fidelity::Report,
}

pub(crate) struct Rendered {
    bytes: String,
    fidelity: fidelity::Report,
    file_name: String,
    warnings: BTreeSet<&'static str>,
}

fn valid_text(text: &str) -> bool {
    !text.chars().any(|ch| {
        ch < ' ' && !matches!(ch, '\n' | '\r' | '\t') || matches!(ch, '\u{fffe}' | '\u{ffff}')
    })
}

fn empty_or_overlong(lines: &[Line]) -> Result<(), String> {
    if lines.len() > MAX_PARAGRAPHS {
        return Err(LIMIT.into());
    }
    if !lines
        .iter()
        .any(|line| !line.text.trim().is_empty() || model::scene_has_words(line))
    {
        return Err(INVALID.into());
    }
    screenplay::validate(lines)
}

pub(crate) fn parse(file_name: &str, bytes: &[u8]) -> Result<Parsed, String> {
    let (file_stem, extension) = file_name.rsplit_once('.').ok_or(UNSUPPORTED)?;
    if file_stem.trim().is_empty() || file_name.contains(['/', '\\', ':']) || !valid_text(file_name)
    {
        return Err(INVALID.into());
    }
    let format = match extension.to_ascii_lowercase().as_str() {
        "fountain" => Format::Fountain,
        "fdx" => Format::Fdx,
        _ => return Err(UNSUPPORTED.into()),
    };
    if bytes.len() > MAX_INPUT {
        return Err(LIMIT.into());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "INTERCHANGE_ENCODING")?;
    let text = text.trim_start_matches('\u{feff}');
    if !valid_text(text) {
        return Err(INVALID.into());
    }
    let mut warnings = BTreeSet::new();
    let (title, lines) = match format {
        Format::Fountain => fountain::parse(text, &mut warnings)?,
        Format::Fdx => fdx::parse(text, &mut warnings)?,
    };
    empty_or_overlong(&lines)?;
    if lines.iter().any(|line| {
        line.kind == "character_cue"
            || line
                .speech
                .as_ref()
                .is_some_and(|s| s.character_name_snapshot.is_some())
    }) {
        warnings.insert("导入人物名仅作为显示文本，不会自动绑定项目人物。");
    }
    let suggested_title = title
        .as_deref()
        .and_then(|name| ids::title(name).ok())
        .or_else(|| ids::title(file_stem).ok())
        .unwrap_or_else(|| "导入剧本".into());
    Ok(Parsed {
        source: Source {
            format,
            file_name: file_name.into(),
            sha256: format!("{:x}", Sha256::digest(bytes)),
        },
        suggested_title,
        lines,
        warnings,
    })
}

impl Parsed {
    pub(crate) fn preview(&self, token: String) -> ImportPreview {
        ImportPreview {
            token,
            source: self.source.clone(),
            suggested_title: self.suggested_title.clone(),
            paragraph_count: self.lines.len(),
            scene_count: self
                .lines
                .iter()
                .filter(|row| row.kind == "scene_heading")
                .count(),
            sample: self
                .lines
                .iter()
                .take(16)
                .map(|row| Sample {
                    kind: row.kind.clone(),
                    text: model::display_text(row).chars().take(300).collect(),
                })
                .collect(),
            warnings: self.warnings.iter().copied().collect(),
        }
    }
}

pub(crate) fn render(snapshot: &Snapshot, format: Format) -> Result<Rendered, String> {
    empty_or_overlong(&snapshot.lines)?;
    let mut remaining = MAX_INPUT;
    for line in &snapshot.lines {
        let scene_fields = line
            .scene
            .iter()
            .flat_map(|scene| {
                [
                    scene.location.as_deref(),
                    scene.time.as_deref(),
                    scene.number.as_deref(),
                ]
            })
            .flatten();
        let delivery = line
            .speech
            .iter()
            .flat_map(|speech| {
                [
                    speech.delivery.as_deref(),
                    speech.character_name_snapshot.as_deref(),
                ]
            })
            .flatten();
        for field in std::iter::once(line.text.as_str())
            .chain(scene_fields)
            .chain(delivery)
        {
            remaining = remaining.checked_sub(field.len()).ok_or(LIMIT)?;
        }
    }
    let mut warnings = BTreeSet::new();
    if snapshot.lines.iter().any(|line| {
        line.source_keys.is_some()
            || line.speech.as_ref().is_some_and(|speech| {
                speech.character_id.is_some()
                    || speech.dialogue_type.is_some()
                    || speech.parenthetical.is_some()
            })
    }) {
        warnings.insert("交换文件仅包含剧本显示文本，人物关联、对话分类和块来源留在项目中。");
    }
    let bytes = match format {
        Format::Fountain => fountain::render(snapshot, &mut warnings),
        Format::Fdx => fdx::render(snapshot, &mut warnings),
    }?;
    if bytes.len() > MAX_OUTPUT {
        return Err(LIMIT.into());
    }
    let fidelity = fidelity::check(snapshot, format, &bytes);
    match fidelity.status {
        fidelity::Status::Differences => {
            warnings.insert("目标格式的回读文字或段落有变化，请核对保真预检。");
        }
        fidelity::Status::Unavailable => {
            warnings.insert("未能在当前限额内完成导出回读，请另行核对目标文件。");
        }
        fidelity::Status::Matched => {}
    }
    Ok(Rendered {
        bytes,
        fidelity,
        file_name: format!(
            "{}.{}",
            crate::copy_text::file_stem(&snapshot.title),
            format.extension()
        ),
        warnings,
    })
}

impl Rendered {
    fn hash(&self) -> String {
        format!("{:x}", Sha256::digest(self.bytes.as_bytes()))
    }

    pub(crate) fn preview(&self, token: String) -> ExportPreview {
        const SAMPLE: usize = 3600;
        ExportPreview {
            token,
            file_name: self.file_name.clone(),
            sample: self.bytes.chars().take(SAMPLE).collect(),
            truncated: self.bytes.chars().nth(SAMPLE).is_some(),
            warnings: self.warnings.iter().copied().collect(),
            source_sha256: self.hash(),
            fidelity: self.fidelity.clone(),
        }
    }

    pub(crate) fn into_bytes(self, digest: &str) -> Result<(String, Vec<u8>), String> {
        if self.hash() != digest || self.fidelity.output_sha256 != digest {
            return Err("INTERCHANGE_CHANGED".into());
        }
        Ok((self.file_name, self.bytes.into_bytes()))
    }
}

pub(crate) fn render_saved(
    db: &rusqlite::Connection,
    project: &str,
    actor: &str,
    request: &ExportRequest,
) -> Result<Rendered, String> {
    if project != request.project_id {
        return Err("INTERCHANGE_CHANGED".into());
    }
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let current: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id
         WHERE d.id=?1 AND w.id=?2 AND w.project_id=?3 AND d.revision=?4
         AND d.deleted_at IS NULL AND d.status<>'archived' AND w.deleted_at IS NULL AND w.archived_at IS NULL)",
        rusqlite::params![request.document_id, request.work_id, project, request.revision],
        |row| row.get(0),
    ).map_err(sql_error)?;
    if !current {
        return Err("INTERCHANGE_CHANGED".into());
    }
    let snapshot = screenplay::get(&tx, project, &request.document_id)?;
    if snapshot.work_id != request.work_id || snapshot.revision != request.revision {
        return Err("INTERCHANGE_CHANGED".into());
    }
    let pending = creative_recovery::pending(&tx, project, actor)?;
    if pending
        .iter()
        .any(|draft| draft.target_id == request.document_id)
    {
        return Err("INTERCHANGE_PENDING_DRAFT".into());
    }
    let result = render(&snapshot, request.format)?;
    tx.commit().map_err(sql_error)?;
    Ok(result)
}
