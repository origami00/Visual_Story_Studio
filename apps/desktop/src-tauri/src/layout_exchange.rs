//! UI-AT-12: device layout geometry only, never a project/session snapshot.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
pub(crate) const LIMIT: usize = 32 * 1024;
pub(crate) const INVALID: &str = "LAYOUT_EXCHANGE_INVALID";
pub(crate) const BUDGET: &str = "LAYOUT_EXCHANGE_LIMIT";
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(untagged)]
pub(crate) enum Node {
    View(View),
    Split(Split),
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct View {
    pub id: String,
    pub kind: Kind,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    Tree,
    Script,
    Properties,
    Preview,
    History,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Split {
    pub id: String,
    pub axis: Axis,
    pub ratio: f64,
    pub first: Box<Node>,
    pub second: Box<Node>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Axis {
    X,
    Y,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Template {
    pub name: String,
    pub layout: Node,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct File {
    schema: String,
    name: String,
    layout: Node,
}
#[derive(Clone)]
pub(crate) struct Checked {
    pub template: Template,
    pub bytes: Vec<u8>,
    pub sha256: String,
}
pub(crate) fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub(crate) fn name(value: &str) -> Result<(), String> {
    if value != value.trim()
        || value.is_empty()
        || value.encode_utf16().count() > 40
        || value
            .chars()
            .all(|c| c.is_whitespace() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{feff}'))
        || value.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                || "<>:\"/\\|".contains(c)
        })
    {
        return Err("LAYOUT_EXCHANGE_NAME".into());
    }
    Ok(())
}
fn valid(root: &Node) -> Result<(), String> {
    let mut ids = HashSet::new();
    let mut scripts = 0;
    fn walk<'a>(
        n: &'a Node,
        depth: usize,
        ids: &mut HashSet<&'a str>,
        scripts: &mut usize,
    ) -> Result<(), String> {
        let id = match n {
            Node::View(v) => &v.id,
            Node::Split(s) => &s.id,
        };
        if depth > 24 || ids.len() >= 47 {
            return Err(BUDGET.into());
        }
        if id.is_empty()
            || id.len() > 80
            || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            || !ids.insert(id)
        {
            return Err(INVALID.into());
        }
        match n {
            Node::View(v) => {
                if (v.kind == Kind::Script) != (v.id == "script") {
                    return Err(INVALID.into());
                }
                if v.kind == Kind::Script {
                    *scripts += 1;
                }
            }
            Node::Split(s) => {
                if !s.ratio.is_finite() || s.ratio <= 0.0 || s.ratio >= 1.0 {
                    return Err(INVALID.into());
                }
                walk(&s.first, depth + 1, ids, scripts)?;
                walk(&s.second, depth + 1, ids, scripts)?;
            }
        }
        Ok(())
    }
    walk(root, 0, &mut ids, &mut scripts)?;
    if scripts != 1 {
        return Err(INVALID.into());
    }
    Ok(())
}
fn neutral(root: &Node, next: &mut usize) -> Node {
    *next += 1;
    let serial = *next;
    match root {
        Node::View(v) => Node::View(View {
            id: if v.kind == Kind::Script {
                "script".into()
            } else {
                format!("pane-{serial}")
            },
            kind: v.kind.clone(),
        }),
        Node::Split(s) => Node::Split(Split {
            id: format!("split-{serial}"),
            axis: s.axis.clone(),
            ratio: s.ratio,
            first: Box::new(neutral(&s.first, next)),
            second: Box::new(neutral(&s.second, next)),
        }),
    }
}
pub(crate) fn export(template: Template) -> Result<Checked, String> {
    name(&template.name)?;
    valid(&template.layout)?;
    let template = Template {
        name: template.name,
        layout: neutral(&template.layout, &mut 0),
    };
    let bytes = serde_jcs::to_vec(&File {
        schema: "vss.workspace-layout.v1".into(),
        name: template.name.clone(),
        layout: template.layout.clone(),
    })
    .map_err(|_| INVALID)?;
    if bytes.len() > LIMIT {
        return Err(BUDGET.into());
    }
    Ok(Checked {
        sha256: hash(&bytes),
        template,
        bytes,
    })
}
pub(crate) fn inspect(bytes: &[u8]) -> Result<Checked, String> {
    if bytes.len() > LIMIT {
        return Err(BUDGET.into());
    }
    strict::check(bytes)?;
    // Typed decoding follows a duplicate-aware, bounded streaming preflight.
    let file: File = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    if file.schema != "vss.workspace-layout.v1" {
        return Err("LAYOUT_EXCHANGE_UNSUPPORTED".into());
    }
    name(&file.name)?;
    valid(&file.layout)?;
    if neutral(&file.layout, &mut 0) != file.layout {
        return Err(INVALID.into());
    }
    Ok(Checked {
        template: Template {
            name: file.name,
            layout: file.layout,
        },
        bytes: bytes.to_vec(),
        sha256: hash(bytes),
    })
}
mod grants;
mod strict;
pub(crate) use grants::{Confirm, Preview, Selections};
#[cfg(test)]
mod tests;

#[cfg(test)]
mod stdio;
