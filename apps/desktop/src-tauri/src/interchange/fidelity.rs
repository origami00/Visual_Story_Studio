//! Read back the exact final bytes. This is display/paragraph fidelity, never a
//! transfer of project identities, edit permissions, provenance or layout.
use super::{Format, fdx, fountain, model};
use crate::screenplay::{Line, Snapshot};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
const EXAMPLES: usize = 12;
const SAMPLE: usize = 240;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Status {
    Matched,
    Differences,
    Unavailable,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Report {
    pub status: Status,
    pub output_sha256: String,
    pub source_paragraphs: usize,
    pub returned_paragraphs: Option<usize>,
    pub changed_paragraphs: usize,
    pub examples: Vec<Change>,
    pub truncated: bool,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Change {
    pub paragraph: usize,
    pub fields: Vec<&'static str>,
    pub before: Option<Sample>,
    pub after: Option<Sample>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Sample {
    pub kind: String,
    pub text: String,
    pub leading_omitted: bool,
    pub trailing_omitted: bool,
    pub scene_number: Option<String>,
    pub speaker: Option<String>,
    pub delivery: Option<String>,
}
#[derive(PartialEq)]
struct Paragraph {
    kind: String,
    text: String,
    number: Option<String>,
    speaker: Option<String>,
    delivery: Option<String>,
}
fn projection(lines: &[Line]) -> Vec<Paragraph> {
    let mut cue = None;
    lines
        .iter()
        .map(|line| {
            if line.kind == "character_cue" {
                cue = Some(line.text.clone());
            } else if !model::is_dialogue(&line.kind) && line.kind != "parenthetical" {
                cue = None;
            }
            let speech = line.speech.as_ref();
            Paragraph {
                kind: line.kind.clone(),
                text: model::display_text(line),
                number: line.scene.as_ref().and_then(|s| s.number.clone()),
                speaker: model::is_dialogue(&line.kind)
                    .then(|| {
                        speech
                            .and_then(|s| s.character_name_snapshot.clone())
                            .or_else(|| cue.clone())
                    })
                    .flatten(),
                delivery: speech.and_then(|s| s.delivery.clone()),
            }
        })
        .collect()
}
fn short(value: &Option<String>) -> Option<String> {
    value.as_ref().map(|s| s.chars().take(SAMPLE).collect())
}
fn sample(row: &Paragraph, start: usize) -> Sample {
    Sample {
        kind: row.kind.clone(),
        text: row.text.chars().skip(start).take(SAMPLE).collect(),
        leading_omitted: start > 0,
        trailing_omitted: row.text.chars().nth(start + SAMPLE).is_some(),
        scene_number: short(&row.number),
        speaker: short(&row.speaker),
        delivery: short(&row.delivery),
    }
}
fn fields(a: &Paragraph, b: &Paragraph) -> Vec<&'static str> {
    let mut fields = vec![];
    if a.kind != b.kind {
        fields.push("kind");
    }
    if a.text != b.text {
        fields.push("text");
    }
    if a.number != b.number {
        fields.push("sceneNumber");
    }
    if a.speaker != b.speaker {
        fields.push("speaker");
    }
    if a.delivery != b.delivery {
        fields.push("delivery");
    }
    fields
}
pub(super) fn check(snapshot: &Snapshot, format: Format, bytes: &str) -> Report {
    let mut report = Report {
        status: Status::Unavailable,
        output_sha256: format!("{:x}", Sha256::digest(bytes.as_bytes())),
        source_paragraphs: snapshot.lines.len(),
        returned_paragraphs: None,
        changed_paragraphs: 0,
        examples: vec![],
        truncated: false,
    };
    let mut warnings = BTreeSet::new();
    // Internal parsers retain their paragraph/event/depth limits. The generated
    // output has already passed MAX_OUTPUT; no paths or external reads occur.
    let parsed = match format {
        Format::Fdx => fdx::parse(bytes, &mut warnings),
        Format::Fountain => fountain::parse(bytes, &mut warnings),
    };
    let Ok((_, lines)) = parsed else {
        return report;
    };
    let before = projection(&snapshot.lines);
    let after = projection(&lines);
    report.returned_paragraphs = Some(after.len());
    for i in 0..before.len().max(after.len()) {
        let a = before.get(i);
        let b = after.get(i);
        if a == b {
            continue;
        }
        report.changed_paragraphs += 1;
        if report.examples.len() >= EXAMPLES {
            continue;
        }
        let changed = match (a, b) {
            (Some(a), Some(b)) => fields(a, b),
            _ => vec!["paragraph"],
        };
        let start = if let (Some(a), Some(b)) = (a, b) {
            if a.text != b.text {
                a.text
                    .chars()
                    .zip(b.text.chars())
                    .take_while(|(a, b)| a == b)
                    .count()
                    .saturating_sub(40)
            } else {
                0
            }
        } else {
            0
        };
        report.examples.push(Change {
            paragraph: i + 1,
            fields: changed,
            before: a.map(|row| sample(row, start)),
            after: b.map(|row| sample(row, start)),
        });
    }
    report.status = if report.changed_paragraphs == 0 {
        Status::Matched
    } else {
        Status::Differences
    };
    report.truncated = report.changed_paragraphs > report.examples.len();
    report
}
