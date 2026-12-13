use super::{LIMIT, MAX_PARAGRAPHS};
use crate::{
    ids,
    screenplay::{Line, Scene, Speech},
};

pub(super) fn line(kind: &str, text: impl Into<String>) -> Result<Line, String> {
    Ok(Line {
        key: ids::new_id()?,
        kind: kind.into(),
        text: text.into(),
        scene: None,
        speech: None,
        source_keys: None,
        read_only: None,
    })
}

pub(super) fn push(lines: &mut Vec<Line>, value: Line) -> Result<(), String> {
    if lines.len() >= MAX_PARAGRAPHS {
        return Err(LIMIT.into());
    }
    lines.push(value);
    Ok(())
}

pub(super) fn heading(raw: &str, number: Option<String>) -> Result<Line, String> {
    let prefix = [
        ("INT./EXT.", "both"),
        ("INT/EXT.", "both"),
        ("I/E.", "both"),
        ("INT.", "interior"),
        ("EXT.", "exterior"),
    ]
    .into_iter()
    .find(|(prefix, _)| {
        raw.get(..prefix.len())
            .is_some_and(|same| same.eq_ignore_ascii_case(prefix))
            && raw
                .get(prefix.len()..)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
    });
    let mut row = line("scene_heading", raw)?;
    row.scene = Some(if let Some((prefix, setting)) = prefix {
        let rest = raw[prefix.len()..].trim_start();
        let (location, time) = rest.rsplit_once(" - ").map_or((rest, ""), |(a, b)| (a, b));
        row.text.clear();
        Scene {
            setting: Some(setting.into()),
            location: nonempty(location),
            time: nonempty(time),
            number,
        }
    } else {
        Scene {
            setting: None,
            location: None,
            time: None,
            number,
        }
    });
    Ok(row)
}

fn nonempty(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.into())
}

pub(super) fn scene_has_words(row: &Line) -> bool {
    row.scene.as_ref().is_some_and(|scene| {
        scene
            .location
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
    })
}

pub(super) fn scene_text(row: &Line) -> String {
    let Some(scene) = &row.scene else {
        return row.text.clone();
    };
    let prefix = match scene.setting.as_deref() {
        Some("interior") => "INT.",
        Some("exterior") => "EXT.",
        Some("both") => "INT./EXT.",
        _ => "",
    };
    let place = [
        scene.location.as_deref().unwrap_or_default(),
        row.text.as_str(),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let location = [prefix, place.as_str()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    match scene.time.as_deref().filter(|time| !time.is_empty()) {
        Some(time) => format!("{location} - {time}"),
        None => location,
    }
}

pub(super) fn display_text(row: &Line) -> String {
    if row.kind == "scene_heading" {
        scene_text(row)
    } else {
        row.text.clone()
    }
}

pub(super) fn voice(kind: &str) -> &str {
    match kind {
        "voice_over" => "V.O.",
        "off_screen_dialogue" => "O.S.",
        _ => "",
    }
}

pub(super) fn strip_parenthetical(value: &str) -> Option<&str> {
    value
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
        .or_else(|| {
            value
                .strip_prefix('（')
                .and_then(|rest| rest.strip_suffix('）'))
        })
}

pub(super) fn cue_parts(raw: &str) -> (&str, Option<&str>, &'static str) {
    let find_suffix = |raw: &str| {
        let index = raw.rfind(['(', '（'])?;
        let suffix = strip_parenthetical(&raw[index..])?;
        (index > 0 && !suffix.is_empty()).then_some(index)
    };
    let mut name = raw.trim();
    let mut delivery = None;
    let mut kind = "dialogue";
    if let Some(index) = find_suffix(name) {
        let suffix = strip_parenthetical(&name[index..]).unwrap_or_default();
        let value = suffix.replace(['.', ' ', '\t'], "").to_ascii_uppercase();
        kind = match value.as_str() {
            "VO" => "voice_over",
            "OS" => "off_screen_dialogue",
            _ => "dialogue",
        };
        name = name[..index].trim_end();
        delivery = if kind == "dialogue" {
            nonempty(suffix).map(|_| suffix)
        } else {
            find_suffix(name).and_then(|inner| {
                let result = strip_parenthetical(&name[inner..]);
                name = name[..inner].trim_end();
                result
            })
        };
    }
    (name, delivery, kind)
}

pub(super) fn speech(name: Option<&str>, delivery: Option<&str>) -> Option<Speech> {
    if name.is_none() && delivery.is_none() {
        return None;
    }
    Some(Speech {
        character_id: None,
        character_name_snapshot: name.map(str::to_owned),
        delivery: delivery.map(str::to_owned),
        parenthetical: None,
        dialogue_type: None,
    })
}

pub(super) fn cue_text(row: &Line, kind: &str) -> String {
    let mut cue = row.text.clone();
    if let Some(delivery) = row
        .speech
        .as_ref()
        .and_then(|speech| speech.delivery.as_deref())
    {
        cue.push_str(&format!(" ({delivery})"));
    }
    let voice = voice(kind);
    if !voice.is_empty() {
        cue.push_str(&format!(" ({voice})"));
    }
    cue
}

pub(super) const PROOF_LOSS: &str = "交换格式保留剧本文字，可能重排分页、字体和对齐。";
pub(super) const VOICE_LOSS: &str = "一组对白混有不同发声方式，后续对白分组需要核对。";

pub(super) fn is_dialogue(kind: &str) -> bool {
    matches!(kind, "dialogue" | "voice_over" | "off_screen_dialogue")
}

pub(super) fn following_voice(lines: &[Line], cue: usize) -> &str {
    lines[cue + 1..]
        .iter()
        .find(|line| line.kind != "parenthetical")
        .map(|line| line.kind.as_str())
        .filter(|kind| is_dialogue(kind))
        .unwrap_or("dialogue")
}
