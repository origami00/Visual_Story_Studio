use super::contract::{Action, Heading, Manifest, Rule, Severity};
use serde::{Deserialize, Serialize};

const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;
const MAX_FINDINGS: usize = 500;

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct RunRequest {
    pub project_id: String,
    pub document_id: String,
    pub chapter_id: String,
    pub document_revision: i64,
    pub registry_revision: i64,
    pub extension_id: String,
    pub manifest_sha256: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Preview {
    project_id: String,
    document_id: String,
    chapter_id: String,
    document_revision: i64,
    extension_id: String,
    manifest_sha256: String,
    chapter_title: String,
    output: Output,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Output {
    Review {
        findings: Vec<Finding>,
        truncated: bool,
    },
    Formatted {
        text: String,
    },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Finding {
    rule_id: String,
    label: String,
    severity: Severity,
    line: usize,
    column: usize,
    characters: usize,
    excerpt: String,
}

fn lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn finding(rule: &Rule, line: &str, line_id: usize, position: usize, count: usize) -> Finding {
    let (rule_id, label, severity) = rule.info();
    let start = position.saturating_sub(40);
    let prefix = if start > 0 { "…" } else { "" };
    let mut chars = line.chars().skip(start);
    let visible = chars.by_ref().take(140).collect::<String>();
    let suffix = if chars.next().is_some() { "…" } else { "" };
    Finding {
        rule_id: rule_id.into(),
        label: label.into(),
        severity,
        line: line_id,
        column: position + 1,
        characters: count,
        excerpt: format!("{prefix}{visible}{suffix}"),
    }
}

fn order_review(mut findings: Vec<Finding>, truncated: bool) -> Output {
    findings.sort_by_key(|row| (row.line, row.column));
    Output::Review {
        findings,
        truncated,
    }
}

fn review(text: &str, rules: &[Rule]) -> Output {
    let text = lines(text);
    let mut findings = Vec::new();
    for (index, line) in text.split('\n').enumerate() {
        let line_id = index + 1;
        for rule in rules {
            match rule {
                Rule::Literal { needle, .. } => {
                    let mut last = 0;
                    let mut column = 0;
                    let count = needle.chars().count();
                    for (byte, _) in line.match_indices(needle) {
                        if findings.len() == MAX_FINDINGS {
                            return order_review(findings, true);
                        }
                        column += line[last..byte].chars().count();
                        findings.push(finding(rule, line, line_id, column, count));
                        last = byte;
                    }
                }
                Rule::MaxLineLength { characters, .. } => {
                    let limit = usize::from(*characters);
                    let count = line.chars().count();
                    if count > limit {
                        if findings.len() == MAX_FINDINGS {
                            return order_review(findings, true);
                        }
                        findings.push(finding(rule, line, line_id, limit, count - limit));
                    }
                }
            }
        }
    }
    order_review(findings, false)
}

pub(crate) fn calculate(
    manifest: &Manifest,
    request: &RunRequest,
    title: &str,
    saved_text: &str,
) -> Result<Preview, String> {
    if saved_text.len() > MAX_TEXT_BYTES {
        return Err("EXTENSION_INPUT_TOO_LARGE".into());
    }
    let output = match &manifest.action {
        Action::Review { rules } => review(saved_text, rules),
        Action::FormatPreview {
            heading,
            normalize_line_endings,
        } => {
            let prefix = match heading {
                Heading::None => String::new(),
                Heading::Plain => format!("{title}\n\n"),
                Heading::Markdown => format!("# {title}\n\n"),
            };
            let document = if *normalize_line_endings {
                lines(saved_text)
            } else {
                saved_text.into()
            };
            Output::Formatted {
                text: prefix + &document,
            }
        }
    };
    Ok(Preview {
        project_id: request.project_id.clone(),
        document_id: request.document_id.clone(),
        chapter_id: request.chapter_id.clone(),
        document_revision: request.document_revision,
        extension_id: request.extension_id.clone(),
        manifest_sha256: request.manifest_sha256.clone(),
        chapter_title: title.into(),
        output,
    })
}
