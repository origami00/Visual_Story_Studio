use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub(super) const MAX_MANIFEST: usize = 64 * 1024;
pub(super) const INVALID: &str = "EXTENSION_INVALID";
const CONTRACT_VERSION: u16 = 2;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Capability {
    ReadSavedChapter,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Severity {
    Advice,
    Warning,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Rule {
    Literal {
        id: String,
        label: String,
        needle: String,
        severity: Severity,
    },
    Terminology {
        id: String,
        label: String,
        preferred: String,
        variants: Vec<String>,
        match_mode: TermMode,
        severity: Severity,
    },
    PairedPunctuation {
        id: String,
        label: String,
        pairs: Vec<PunctuationPair>,
        across_lines: bool,
        severity: Severity,
    },
    MaxLineLength {
        id: String,
        label: String,
        characters: u16,
        severity: Severity,
    },
}

impl Rule {
    pub fn info(&self) -> (&str, &str, Severity) {
        match self {
            Self::Literal {
                id,
                label,
                severity,
                ..
            }
            | Self::MaxLineLength {
                id,
                label,
                severity,
                ..
            }
            | Self::Terminology {
                id,
                label,
                severity,
                ..
            }
            | Self::PairedPunctuation {
                id,
                label,
                severity,
                ..
            } => (id, label, *severity),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum TermMode {
    Literal,
    Word,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PunctuationPair {
    pub open: String,
    pub close: String,
}
const PAIRS: &[(&str, &str)] = &[
    ("(", ")"),
    ("[", "]"),
    ("{", "}"),
    ("（", "）"),
    ("【", "】"),
    ("《", "》"),
    ("〈", "〉"),
    ("「", "」"),
    ("『", "』"),
    ("“", "”"),
];
fn term(text: &str) -> bool {
    bounded(text, 80) && text.len() <= 300
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Heading {
    None,
    Plain,
    Markdown,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Action {
    Review {
        rules: Vec<Rule>,
    },
    FormatPreview {
        heading: Heading,
        normalize_line_endings: bool,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Manifest {
    pub(super) contract_version: u16,
    pub(super) extension_id: String,
    pub(super) version: String,
    pub(super) host_requirement: String,
    pub(super) name: String,
    pub(super) publisher: String,
    pub(super) description: String,
    pub(super) capabilities: Vec<Capability>,
    pub(super) action: Action,
}

fn bounded(text: &str, maximum: usize) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= maximum
        && !text.chars().any(char::is_control)
}

fn label_id(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 35
        && label.as_bytes()[0].is_ascii_lowercase()
        && !label.ends_with('-')
        && label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub(super) fn valid_extension_id(id: &str) -> bool {
    id.len() <= 120 && id.split('.').count() >= 3 && id.split('.').all(label_id)
}

pub(super) fn hash<T: Serialize + ?Sized>(entry: &T) -> Result<String, String> {
    let bytes = serde_jcs::to_vec(entry).map_err(|_| INVALID)?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

impl Manifest {
    pub(crate) fn parse(input: &[u8]) -> Result<Self, String> {
        if input.is_empty()
            || input.len() > MAX_MANIFEST
            || input.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{')
        {
            return Err(INVALID.into());
        }
        // All accepted JSON fields have concrete Rust types. Serde rejects
        // duplicate keys, extras, unknown actions and unknown capabilities.
        let value: Self = serde_json::from_slice(input).map_err(|_| INVALID)?;
        value.validate()?;
        if !value.compatible() {
            return Err("EXTENSION_INCOMPATIBLE".into());
        }
        Ok(value)
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        let version_ok =
            Version::parse(&self.version).is_ok_and(|v| v.build.is_empty() && v.pre.is_empty());
        let host_ok =
            self.host_requirement.len() <= 80 && VersionReq::parse(&self.host_requirement).is_ok();
        if !(1..=CONTRACT_VERSION).contains(&self.contract_version)
            || !valid_extension_id(&self.extension_id)
            || !version_ok
            || !host_ok
            || !bounded(&self.name, 100)
            || !bounded(&self.publisher, 100)
            || self.description.len() > 1500
            || self.description.contains('\0')
            || self.capabilities.as_slice() != [Capability::ReadSavedChapter]
        {
            return Err(INVALID.into());
        }
        if let Action::Review { rules } = &self.action {
            if rules.is_empty() || rules.len() > 32 {
                return Err(INVALID.into());
            }
            let mut ids = BTreeSet::new();
            let mut needles = 0;
            for rule in rules {
                if self.contract_version == 1
                    && matches!(
                        rule,
                        Rule::Terminology { .. } | Rule::PairedPunctuation { .. }
                    )
                {
                    return Err(INVALID.into());
                }
                let (id, label, _) = rule.info();
                if !label_id(id) || !ids.insert(id) || !bounded(label, 160) {
                    return Err(INVALID.into());
                }
                let valid = match rule {
                    Rule::Literal { needle, .. } => {
                        needles += 1;
                        !needle.trim().is_empty()
                            && needle.len() <= 300
                            && !needle.chars().any(char::is_control)
                    }
                    Rule::MaxLineLength { characters, .. } => (1..=1000).contains(characters),
                    Rule::Terminology {
                        preferred,
                        variants,
                        ..
                    } => {
                        needles += variants.len() + 1;
                        let mut forms = BTreeSet::from([preferred]);
                        term(preferred)
                            && !variants.is_empty()
                            && variants.len() <= 8
                            && variants.iter().all(|v| term(v) && forms.insert(v))
                    }
                    Rule::PairedPunctuation { pairs, .. } => {
                        let mut marks = BTreeSet::new();
                        !pairs.is_empty()
                            && pairs.len() <= 8
                            && pairs.iter().all(|p| {
                                PAIRS.contains(&(p.open.as_str(), p.close.as_str()))
                                    && marks.insert(&p.open)
                                    && marks.insert(&p.close)
                            })
                    }
                };
                if !valid {
                    return Err(INVALID.into());
                }
            }
            if needles > 64 {
                return Err(INVALID.into());
            }
        }
        if serde_json::to_vec(self).map_err(|_| INVALID)?.len() > MAX_MANIFEST {
            return Err(INVALID.into());
        }
        Ok(())
    }

    pub(super) fn compatible(&self) -> bool {
        Version::parse(env!("CARGO_PKG_VERSION")).is_ok_and(|host| {
            VersionReq::parse(&self.host_requirement).is_ok_and(|range| range.matches(&host))
        })
    }

    pub(crate) fn digest(&self) -> Result<String, String> {
        hash(self)
    }
}
