use super::{INVALID, LIMIT, UNSUPPORTED, model::*};
use crate::screenplay::{Line, Snapshot};
use quick_xml::{
    Reader, XmlVersion,
    escape::escape,
    events::{BytesStart, Event},
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

type Parsed = Result<(Option<String>, Vec<Line>), String>;
const LAYOUT: &str = "FDX 字体、分页、颜色、修订标记和制作设置留在源文件中。";
const NOTE: &str = "FDX 脚本注释保留在源文件中；正文包含可交换的段落文字。";

#[derive(Default)]
struct Node {
    name: String,
    attrs: BTreeMap<String, String>,
    text: String,
    children: Vec<Node>,
}

fn node(tag: &BytesStart<'_>) -> Result<Node, String> {
    let mut attrs = BTreeMap::new();
    for attr in tag.attributes() {
        let attr = attr.map_err(|_| INVALID)?;
        let key = attr.key.as_ref();
        let value = attr
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|_| INVALID)?;
        if attrs.len() >= 32 || !super::valid_text(&value) {
            return Err(INVALID.into());
        }
        attrs.insert(key.into(), value.into_owned());
    }
    Ok(Node {
        name: tag.name().as_ref().into(),
        attrs,
        ..Node::default()
    })
}

fn add(stack: &mut [Node], root: &mut Option<Node>, node: Node) -> Result<(), String> {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(node);
    } else if root.replace(node).is_some() {
        return Err(INVALID.into());
    }
    Ok(())
}

fn xml(source: &str, warnings: &mut BTreeSet<&'static str>) -> Result<Node, String> {
    let mut reader = Reader::from_str(source);
    reader.config_mut().check_comments = true;
    let mut stack = Vec::<Node>::new();
    let mut root = None;
    let mut declaration = false;
    for _ in 0..220_000 {
        match reader.read_event().map_err(|_| INVALID)? {
            Event::Decl(markup) if stack.is_empty() && root.is_none() && !declaration => {
                if markup.version().map_err(|_| INVALID)?.as_ref() != "1.0"
                    || markup
                        .encoding()
                        .transpose()
                        .map_err(|_| INVALID)?
                        .is_some_and(|value| !value.eq_ignore_ascii_case("UTF-8"))
                {
                    return Err("INTERCHANGE_ENCODING".into());
                }
                declaration = true;
            }
            Event::Start(tag) => {
                if stack.len() >= 24 {
                    return Err(LIMIT.into());
                }
                stack.push(node(&tag)?);
            }
            Event::Empty(tag) => add(&mut stack, &mut root, node(&tag)?)?,
            Event::End(_) => {
                let complete = stack.pop().ok_or(INVALID)?;
                add(&mut stack, &mut root, complete)?;
            }
            Event::Text(content) => {
                let text = content.xml_content(XmlVersion::Implicit1_0);
                if let Some(active) = stack.last_mut() {
                    active.text.push_str(&text);
                } else if !text.trim().is_empty() {
                    return Err(INVALID.into());
                }
            }
            Event::CData(content) => {
                let active = stack.last_mut().ok_or(UNSUPPORTED)?;
                active
                    .text
                    .push_str(&content.xml_content(XmlVersion::Implicit1_0));
            }
            Event::GeneralRef(reference) => {
                let active = stack.last_mut().ok_or(UNSUPPORTED)?;
                let ch = if let Some(numeric) = reference.resolve_char_ref().map_err(|_| INVALID)? {
                    numeric
                } else {
                    match reference.as_ref() {
                        "amp" => '&',
                        "lt" => '<',
                        "gt" => '>',
                        "quot" => '"',
                        "apos" => '\'',
                        _ => return Err(UNSUPPORTED.into()),
                    }
                };
                active.text.push(ch);
                if !super::valid_text(ch.encode_utf8(&mut [0; 4])) {
                    return Err(INVALID.into());
                }
            }
            Event::Comment(_) => {
                warnings.insert(NOTE);
            }
            Event::Eof if stack.is_empty() => return root.ok_or_else(|| INVALID.into()),
            Event::Eof => return Err(INVALID.into()),
            Event::DocType(_) | Event::PI(_) | Event::Decl(_) => return Err(UNSUPPORTED.into()),
        }
    }
    Err(LIMIT.into())
}

fn attributes(
    node: &Node,
    exact: &[&str],
    optional: &[&str],
    warnings: &mut BTreeSet<&'static str>,
) -> Result<(), String> {
    for name in node.attrs.keys() {
        if exact.contains(&name.as_str()) {
            continue;
        }
        if !optional.contains(&name.as_str()) {
            return Err(UNSUPPORTED.into());
        }
        warnings.insert(LAYOUT);
    }
    Ok(())
}

fn body_paragraph(
    paragraph: &Node,
    warnings: &mut BTreeSet<&'static str>,
) -> Result<String, String> {
    if paragraph.name != "Paragraph" || !paragraph.text.trim().is_empty() {
        return Err(UNSUPPORTED.into());
    }
    attributes(
        paragraph,
        &["Type", "Number"],
        &[
            "Alignment",
            "StartsNewPage",
            "Indent",
            "LeftIndent",
            "RightIndent",
            "SpaceBefore",
            "SpaceAfter",
            "Spacing",
            "FirstIndent",
            "KeepWithNext",
            "Color",
            "Background",
            "RevisionID",
            "AdornmentStyle",
        ],
        warnings,
    )?;
    let mut text = String::new();
    for child in &paragraph.children {
        if matches!(child.name.as_str(), "SceneProperties" | "ScriptNote") {
            metadata(child, warnings)?;
            continue;
        }
        if child.name != "Text" || !child.children.is_empty() {
            return Err(UNSUPPORTED.into());
        }
        attributes(
            child,
            &[],
            &[
                "Font",
                "Size",
                "Style",
                "Color",
                "Background",
                "RevisionID",
                "AdornmentStyle",
                "Highlight",
                "Behavior",
                "AllCaps",
                "CharacterStyle",
                "TagNumber",
                "TagNumbers",
            ],
            warnings,
        )?;
        text.push_str(&child.text);
    }
    Ok(text)
}

fn title_page(
    page: &Node,
    warnings: &mut BTreeSet<&'static str>,
) -> Result<Option<String>, String> {
    attributes(page, &[], &[], warnings)?;
    if !page.text.trim().is_empty()
        || page.children.len() != 1
        || page.children[0].name != "Content"
    {
        return Err(UNSUPPORTED.into());
    }
    let content = &page.children[0];
    attributes(content, &[], &[], warnings)?;
    if !content.text.trim().is_empty() {
        return Err(UNSUPPORTED.into());
    }
    let mut title = None;
    for paragraph in &content.children {
        let text = body_paragraph(paragraph, warnings)?;
        if title.is_none() && !text.trim().is_empty() {
            title = Some(text.trim().to_owned());
        }
    }
    warnings.insert("FDX 标题页仅采用首个非空文本作为建议标题，其他字段保留在源文件中。");
    Ok(title)
}

fn metadata(entry: &Node, warnings: &mut BTreeSet<&'static str>) -> Result<(), String> {
    const KNOWN: &[&str] = &[
        "PageLayout",
        "PageSize",
        "Margins",
        "HeaderAndFooter",
        "Header",
        "Footer",
        "FirstPage",
        "ElementSettings",
        "Element",
        "FontSpec",
        "ParagraphSpec",
        "SmartType",
        "Character",
        "Location",
        "Extension",
        "SceneIntro",
        "SceneTime",
        "Transition",
        "MoresAndContinueds",
        "SpellCheck",
        "IgnoredWords",
        "Word",
        "Revisions",
        "Revision",
        "TagData",
        "TagCategories",
        "TagCategory",
        "TagDefinitions",
        "TagDefinition",
        "Tag",
        "Text",
        "Paragraph",
        "Content",
        "SceneProperties",
        "SceneArcBeats",
        "SceneArcBeat",
        "CharacterArcBeats",
        "CharacterArcBeat",
        "ScriptNotes",
        "ScriptNote",
        "DynamicLabel",
        "ParagraphSpacing",
        "ScriptSettings",
        "Cast",
        "CastMember",
    ];
    const ATTRS: &[&str] = &[
        "Type",
        "Enable",
        "Enabled",
        "Font",
        "Size",
        "Style",
        "Color",
        "Background",
        "Alignment",
        "Width",
        "Height",
        "Top",
        "Bottom",
        "Left",
        "Right",
        "FirstLine",
        "SpaceBefore",
        "SpaceAfter",
        "Spacing",
        "Leading",
        "EndOfPage",
        "StartsNewPage",
        "Name",
        "Id",
        "ID",
        "Value",
        "Prefix",
        "Suffix",
        "OriginalUnit",
        "Behavior",
        "Number",
        "Date",
        "Active",
        "Marker",
        "Version",
        "FirstPage",
        "Page",
        "Title",
        "Summary",
        "Synopsis",
        "Length",
        "AdornmentStyle",
        "BackgroundColor",
        "BottomMargin",
        "LeftMargin",
        "RightMargin",
        "TopMargin",
        "HeaderMargin",
        "FooterMargin",
        "BreakDialogueAndActionAtSentences",
        "DocumentLeading",
        "StartingPage",
        "StartPage",
        "FooterFirstPage",
        "FooterVisible",
        "HeaderFirstPage",
        "HeaderVisible",
        "FirstIndent",
        "LeftIndent",
        "RightIndent",
        "BottomOfPageContinue",
        "TopOfPageContinue",
        "SceneContinued",
        "DialogueContinued",
        "SceneContinuedTop",
        "SceneContinuedBottom",
        "ShowSceneContinued",
        "ShowDialogueContinued",
        "ShowMores",
        "AllCaps",
        "CharacterStyle",
        "RevisionID",
    ];
    if !KNOWN.contains(&entry.name.as_str())
        || entry.attrs.keys().any(|key| !ATTRS.contains(&key.as_str()))
    {
        return Err(UNSUPPORTED.into());
    }
    for child in &entry.children {
        metadata(child, warnings)?;
    }
    warnings.insert(
        if matches!(entry.name.as_str(), "ScriptNote" | "ScriptNotes") {
            NOTE
        } else {
            LAYOUT
        },
    );
    Ok(())
}

pub(super) fn parse(source: &str, warnings: &mut BTreeSet<&'static str>) -> Parsed {
    let root = xml(source, warnings)?;
    attributes(
        &root,
        &["DocumentType", "Template", "Version"],
        &[],
        warnings,
    )?;
    if root.name != "FinalDraft"
        || !root.text.trim().is_empty()
        || root.attrs.get("DocumentType").map(String::as_str) != Some("Script")
        || root
            .attrs
            .get("Template")
            .is_some_and(|value| value != "No")
        || !root
            .attrs
            .get("Version")
            .and_then(|s| s.parse::<u16>().ok())
            .is_some_and(|v| (1..=13).contains(&v))
    {
        return Err(UNSUPPORTED.into());
    }
    let mut title = None;
    let mut has_title_page = false;
    let mut content = None;
    for child in root.children {
        match child.name.as_str() {
            "Content" if content.is_none() => content = Some(child),
            "TitlePage" if !has_title_page => {
                has_title_page = true;
                title = title_page(&child, warnings)?;
            }
            "PageLayout" | "HeaderAndFooter" | "ElementSettings" | "SmartType"
            | "MoresAndContinueds" | "SpellCheck" | "Revisions" | "TagData" | "ScriptNotes"
            | "ScriptSettings" | "Cast" => metadata(&child, warnings)?,
            _ => return Err(UNSUPPORTED.into()),
        }
    }
    let content = content.ok_or(INVALID)?;
    attributes(&content, &[], &[], warnings)?;
    if !content.text.trim().is_empty() {
        return Err(INVALID.into());
    }
    let mut lines = Vec::new();
    let mut current: Option<(String, &'static str)> = None;
    for paragraph in content.children {
        let raw = body_paragraph(&paragraph, warnings)?;
        let kind = paragraph
            .attrs
            .get("Type")
            .map(String::as_str)
            .ok_or(UNSUPPORTED)?;
        if kind != "Scene Heading" && paragraph.attrs.contains_key("Number") {
            warnings.insert(LAYOUT);
        }
        let row = match kind {
            "Character" => {
                let (name, delivery, voice) = cue_parts(&raw);
                let mut row = line("character_cue", name)?;
                row.speech = speech(None, delivery);
                current = Some((name.into(), voice));
                row
            }
            "Dialogue" => {
                let (speaker, kind) =
                    current.as_ref().map_or((None, "dialogue"), |(name, kind)| {
                        (Some(name.as_str()), *kind)
                    });
                let mut row = line(kind, raw)?;
                row.speech = speech(speaker, None);
                row
            }
            "Parenthetical" => line("parenthetical", strip_parenthetical(&raw).unwrap_or(&raw))?,
            kind => {
                current = None;
                match kind {
                    "Scene Heading" => heading(&raw, paragraph.attrs.get("Number").cloned())?,
                    "Action" => line("action", raw)?,
                    "Transition" => line("transition", raw)?,
                    "General" | "Shot" | "Lyrics" | "Act Break" | "End of Act" | "New Act" => {
                        warnings.insert("FDX 特殊段落类型按动作段保留原文字。");
                        line("action", raw)?
                    }
                    _ => return Err(UNSUPPORTED.into()),
                }
            }
        };
        push(&mut lines, row)?;
    }
    Ok((title, lines))
}

// XML end-of-line and attribute normalization must not rewrite native author
// characters. Numeric references preserve these values in conforming readers.
fn escaped_text(text: &str) -> String {
    escape(text).replace('\r', "&#13;")
}
fn escaped_attribute(text: &str) -> String {
    escaped_text(text)
        .replace('\n', "&#10;")
        .replace('\t', "&#9;")
}
fn write_para(
    output: &mut String,
    kind: &str,
    text: &str,
    number: Option<&str>,
) -> Result<(), String> {
    if !super::valid_text(text) || number.is_some_and(|value| !super::valid_text(value)) {
        return Err(INVALID.into());
    }
    write!(output, "    <Paragraph Type=\"{kind}\"").map_err(|_| INVALID)?;
    if let Some(number) = number {
        write!(output, " Number=\"{}\"", escaped_attribute(number)).map_err(|_| INVALID)?;
    }
    writeln!(output, "><Text>{}</Text></Paragraph>", escaped_text(text)).map_err(|_| INVALID.into())
}

pub(super) fn render(
    snapshot: &Snapshot,
    warnings: &mut BTreeSet<&'static str>,
) -> Result<String, String> {
    warnings.insert(PROOF_LOSS);
    let mut output = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<FinalDraft DocumentType=\"Script\" Template=\"No\" Version=\"1\">\n  <Content>\n",
    );
    let mut active_voice = "dialogue";
    for (index, row) in snapshot.lines.iter().enumerate() {
        match row.kind.as_str() {
            "scene_heading" => {
                active_voice = "dialogue";
                write_para(
                    &mut output,
                    "Scene Heading",
                    &scene_text(row),
                    row.scene.as_ref().and_then(|entry| entry.number.as_deref()),
                )?;
            }
            "character_cue" => {
                active_voice = following_voice(&snapshot.lines, index);
                write_para(&mut output, "Character", &cue_text(row, active_voice), None)?;
            }
            "parenthetical" => write_para(
                &mut output,
                "Parenthetical",
                &format!("({})", row.text),
                None,
            )?,
            "dialogue" | "voice_over" | "off_screen_dialogue" => {
                if row.kind != active_voice {
                    warnings.insert(VOICE_LOSS);
                }
                write_para(&mut output, "Dialogue", &row.text, None)?;
            }
            kind => {
                active_voice = "dialogue";
                let kind = if kind == "transition" {
                    "Transition"
                } else {
                    "Action"
                };
                write_para(&mut output, kind, &row.text, None)?;
            }
        }
    }
    output.push_str("  </Content>\n  <TitlePage><Content>\n");
    write_para(&mut output, "General", &snapshot.title, None)?;
    output.push_str("  </Content></TitlePage>\n</FinalDraft>\n");
    Ok(output)
}
