use super::{INVALID, model::*};
use crate::screenplay::{Line, Snapshot};
use std::collections::BTreeSet;

type Parsed = Result<(Option<String>, Vec<Line>), String>;
const LITERAL: &str =
    "Fountain 扩展标记按可见文字保留；层级、强调、隐藏状态和双对白排版留在源文件中。";
const GROUP: &str = "缺少人物提示或不支持的对白分组按动作文字保留。";
const LINES: &str = "交换文本统一换行，段落分隔和对齐可能与源文件不同。";

fn header(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(':')?;
    const KEYS: &[&str] = &[
        "title",
        "credit",
        "author",
        "authors",
        "source",
        "notes",
        "draft date",
        "contact",
        "copyright",
    ];
    KEYS.iter()
        .any(|known| key.eq_ignore_ascii_case(known))
        .then_some((key, value.trim()))
}

fn scene_candidate(raw: &str) -> bool {
    let words = raw.to_ascii_uppercase();
    ["INT.", "EXT.", "INT./EXT.", "INT/EXT.", "I/E.", "EST."]
        .iter()
        .any(|prefix| {
            words
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
        })
        || raw
            .strip_prefix('.')
            .and_then(|rest| rest.chars().next())
            .is_some_and(char::is_alphanumeric)
}

fn scene_number(raw: &str) -> (&str, Option<String>) {
    if let Some((heading, number)) = raw
        .strip_suffix('#')
        .and_then(|before| before.rsplit_once(" #"))
        && !number.is_empty()
        && number.bytes().any(|byte| byte.is_ascii_alphanumeric())
        && number
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.'))
    {
        return (heading, Some(number.into()));
    }
    (raw, None)
}

fn hidden_in(line: &str, mut hidden: bool) -> bool {
    let mut remaining = line;
    while let Some((_, after)) = remaining.split_once(if hidden { "*/" } else { "/*" }) {
        hidden = !hidden;
        remaining = after;
    }
    hidden
}

fn paragraph(
    group: &[&str],
    warnings: &mut BTreeSet<&'static str>,
    lines: &mut Vec<Line>,
) -> Result<(), String> {
    let initial = group[0].trim_start_matches([' ', '\t']);
    let text = group.join("\n");
    if let Some(rest) = initial.strip_prefix('!') {
        let mut raw = rest.to_owned();
        if group.len() > 1 {
            raw.push('\n');
            raw.push_str(&group[1..].join("\n"));
        }
        if raw.contains(['*', '_']) {
            warnings.insert(LITERAL);
        }
        return push(lines, line("action", raw)?);
    }
    if ["/*", "*/", "[[", "]]"]
        .iter()
        .any(|marker| text.contains(marker))
        || initial.starts_with(['#', '=', '~'])
        || (initial.starts_with('>') && initial.trim_end().ends_with('<'))
        || initial.trim_end().ends_with('^')
    {
        warnings.insert(LITERAL);
        return push(lines, line("action", text)?);
    }
    if text.contains(['*', '_']) {
        warnings.insert(LITERAL);
    }
    if scene_candidate(initial) {
        let (name, number) = scene_number(initial);
        if number.is_none() && initial.ends_with('#') {
            warnings.insert("无法确认的场号保留在标题文字中。");
        }
        let raw = name.strip_prefix('.').unwrap_or(name);
        push(lines, heading(raw, number)?)?;
        if group.len() > 1 {
            warnings.insert("没有空行隔开的场景标题之后，文字按动作保留。");
            push(lines, line("action", group[1..].join("\n"))?)?;
        }
        return Ok(());
    }
    let uppercase =
        |text: &str| text.chars().any(char::is_uppercase) && text.to_uppercase() == text;
    if group.len() == 1
        && (initial.starts_with('>') || initial.ends_with("TO:") && uppercase(initial))
    {
        return push(
            lines,
            line(
                "transition",
                initial.strip_prefix('>').unwrap_or(initial).trim_start(),
            )?,
        );
    }
    let forced = initial.strip_prefix('@');
    let (name, delivery, voice) = cue_parts(forced.unwrap_or(initial));
    if name.is_empty() || forced.is_none() && (group.len() == 1 || !uppercase(name)) {
        return push(lines, line("action", text)?);
    }
    let mut cue = line("character_cue", name)?;
    cue.speech = speech(None, delivery);
    if group.len() == 1 && voice != "dialogue" {
        cue.text = forced.unwrap_or(initial).into();
        cue.speech = None;
    }
    push(lines, cue)?;
    let mut dialogue = Vec::new();
    let flush = |buffer: &mut Vec<&str>, lines: &mut Vec<Line>| {
        if buffer.is_empty() {
            return Ok(());
        }
        let mut row = line(voice, buffer.join("\n"))?;
        row.speech = speech(Some(name), None);
        buffer.clear();
        push(lines, row)
    };
    for raw in &group[1..] {
        let value = raw.trim_start_matches([' ', '\t']);
        if let Some(direction) = strip_parenthetical(value) {
            flush(&mut dialogue, lines)?;
            push(lines, line("parenthetical", direction)?)?;
        } else {
            dialogue.push(if value.is_empty() { raw } else { value });
        }
    }
    flush(&mut dialogue, lines)
}

pub(super) fn parse(source: &str, warnings: &mut BTreeSet<&'static str>) -> Parsed {
    if source.contains('\r') {
        warnings.insert(LINES);
    }
    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");
    let mut input = normalized.split('\n').peekable();
    let mut title = None;
    if input.peek().is_some_and(|first| header(first).is_some()) {
        while let Some((key, value)) = input.peek().and_then(|first| header(first)) {
            if key.eq_ignore_ascii_case("title") && !value.is_empty() {
                title = Some(value.into());
            }
            input.next();
            while input
                .peek()
                .is_some_and(|line| line.starts_with('\t') || line.starts_with("   "))
            {
                input.next();
            }
        }
        warnings.insert("Fountain 标题页只导入标题，其余字段保留在源文件中。");
    }
    let mut result = Vec::new();
    let mut in_hidden_block = false;
    let mut group = Vec::new();
    for line in input {
        if line.is_empty() && !in_hidden_block {
            if !group.is_empty() {
                paragraph(&group, warnings, &mut result)?;
                group.clear();
            }
        } else {
            in_hidden_block = hidden_in(line, in_hidden_block);
            group.push(line);
        }
    }
    if !group.is_empty() {
        paragraph(&group, warnings, &mut result)?;
    }
    Ok((title, result))
}

fn lf(raw: &str) -> String {
    raw.replace("\r\n", "\n").replace('\r', "\n")
}

fn paragraph_text(raw: &str, warnings: &mut BTreeSet<&'static str>) -> String {
    let text = lf(raw);
    if text != raw || text.split('\n').any(str::is_empty) {
        warnings.insert(LINES);
    }
    text.split('\n')
        .map(|line| if line.is_empty() { "  " } else { line })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn render(
    snapshot: &Snapshot,
    warnings: &mut BTreeSet<&'static str>,
) -> Result<String, String> {
    warnings.insert(PROOF_LOSS);
    let mut output = format!("Title: {}", snapshot.title);
    let mut active_voice = None;
    for (index, row) in snapshot.lines.iter().enumerate() {
        if !super::valid_text(&row.text) {
            return Err(INVALID.into());
        }
        if is_dialogue(&row.kind) && active_voice.is_some() {
            if active_voice != Some(row.kind.as_str()) {
                warnings.insert(VOICE_LOSS);
            }
            output.push('\n');
            output.push_str(&paragraph_text(&row.text, warnings));
            continue;
        }
        if row.kind == "parenthetical" && active_voice.is_some() && !row.text.contains(['\r', '\n'])
        {
            output.push_str(&format!("\n({})", row.text));
            continue;
        }
        output.push_str("\n\n");
        active_voice = None;
        let value = match row.kind.as_str() {
            "scene_heading" => {
                let mut value = scene_text(row);
                if value.contains(['\r', '\n'])
                    || !scene_candidate(&value)
                        && !value.chars().next().is_some_and(char::is_alphanumeric)
                {
                    warnings.insert("特殊或多行场景标题在 Fountain 中按动作文字保留。");
                    format!("!{}", paragraph_text(&value, warnings))
                } else {
                    if !scene_candidate(&value) {
                        value.insert(0, '.');
                    }
                    if let Some(number) =
                        row.scene.as_ref().and_then(|entry| entry.number.as_deref())
                    {
                        value.push_str(&format!(" #{number}#"));
                        if scene_number(&value).1.is_none() {
                            warnings.insert("非标准场号写入场景标题文字。");
                        }
                    }
                    value
                }
            }
            "character_cue" if !row.text.trim().is_empty() && !row.text.contains(['\r', '\n']) => {
                let voice = following_voice(&snapshot.lines, index);
                active_voice = Some(voice);
                format!("@{}", cue_text(row, voice))
            }
            "transition" if !row.text.contains(['\r', '\n']) => format!(">{}", row.text),
            "action" => format!("!{}", paragraph_text(&row.text, warnings)),
            _ => {
                warnings.insert(GROUP);
                format!("!{}", paragraph_text(&row.text, warnings))
            }
        };
        if !super::valid_text(&value) {
            return Err(INVALID.into());
        }
        output.push_str(&value);
    }
    output.push('\n');
    Ok(output)
}
