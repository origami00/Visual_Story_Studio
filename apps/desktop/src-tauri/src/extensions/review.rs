//! Predictable read-only rules over one normalized chapter. No regex or scripts.
use super::contract::{Rule, TermMode};
use std::collections::{BTreeMap, VecDeque};
pub(super) const LIMIT: usize = 500;
const MAX_DEPTH: usize = 256;
pub(super) struct Source {
    pub text: String,
    pub chars: Vec<char>,
    bytes: Vec<u32>,
    utf16: Vec<u32>,
    pub lines: Vec<u32>,
}
pub(super) struct Hit {
    pub rule: usize,
    pub start: usize,
    pub count: usize,
    pub message: Option<String>,
    pub suggestion: Option<String>,
}
impl Source {
    pub fn new(text: String) -> Self {
        let mut bytes = vec![];
        let mut utf16 = vec![0];
        let mut lines = vec![0];
        let mut chars = vec![];
        let mut units = 0u32;
        for (byte, ch) in text.char_indices() {
            bytes.push(byte as u32);
            chars.push(ch);
            units += ch.len_utf16() as u32;
            utf16.push(units);
            if ch == '\n' {
                lines.push(chars.len() as u32)
            }
        }
        bytes.push(text.len() as u32);
        Self {
            text,
            chars,
            bytes,
            utf16,
            lines,
        }
    }
    pub fn at_byte(&self, byte: usize) -> usize {
        self.bytes
            .binary_search(&(byte as u32))
            .expect("UTF-8 match boundary")
    }
    pub fn line_column(&self, start: usize) -> (usize, usize) {
        let line = self.lines.partition_point(|&at| at as usize <= start) - 1;
        (line + 1, start - self.lines[line] as usize + 1)
    }
    pub fn range(&self, start: usize, count: usize) -> (usize, usize, String) {
        let end = (start + count.min(160)).min(self.chars.len());
        (
            self.utf16[start] as usize,
            self.utf16[end] as usize,
            self.text[self.bytes[start] as usize..self.bytes[end] as usize].into(),
        )
    }
    pub fn excerpt(&self, start: usize) -> String {
        let (line, _) = self.line_column(start);
        let begin = self.lines[line - 1] as usize;
        let end = self
            .lines
            .get(line)
            .map_or(self.chars.len(), |&v| v.saturating_sub(1) as usize);
        let from = start.saturating_sub(40).max(begin);
        let to = (from + 140).min(end);
        format!(
            "{}{}{}",
            if from > begin { "…" } else { "" },
            self.chars[from..to].iter().collect::<String>(),
            if to < end { "…" } else { "" }
        )
    }
}
#[derive(Default)]
struct State {
    next: BTreeMap<char, usize>,
    fail: usize,
    output: Vec<usize>,
}
fn word(c: char) -> bool {
    c.is_alphanumeric()
        || c == '_'
        || matches!(c as u32,0x0300..=0x036f|0x1ab0..=0x1aff|0x1dc0..=0x1dff|0x20d0..=0x20ff|0xfe20..=0xfe2f|0xfe00..=0xfe0f|0xe0100..=0xe01ef|0x200c..=0x200d)
}
fn terms(
    source: &Source,
    index: usize,
    preferred: &str,
    variants: &[String],
    mode: TermMode,
) -> (Vec<Hit>, bool) {
    let forms: Vec<Vec<char>> = std::iter::once(preferred)
        .chain(variants.iter().map(String::as_str))
        .map(|s| s.chars().collect())
        .collect();
    let mut states = vec![State::default()];
    for (form, chars) in forms.iter().enumerate() {
        let mut at = 0;
        for &ch in chars {
            let next = if let Some(&n) = states[at].next.get(&ch) {
                n
            } else {
                let n = states.len();
                states.push(State::default());
                states[at].next.insert(ch, n);
                n
            };
            at = next;
        }
        states[at].output.push(form);
    }
    let mut queue: VecDeque<_> = states[0].next.values().copied().collect();
    while let Some(at) = queue.pop_front() {
        for (ch, to) in states[at].next.clone() {
            let mut fail = states[at].fail;
            while fail != 0 && !states[fail].next.contains_key(&ch) {
                fail = states[fail].fail;
            }
            let fallback = states[fail].next.get(&ch).copied().unwrap_or(0);
            states[to].fail = fallback;
            let inherited = states[fallback].output.clone();
            states[to].output.extend(inherited);
            queue.push_back(to);
        }
    }
    let mut best = vec![u8::MAX; source.chars.len()];
    let mut at = 0;
    for (end, &ch) in source.chars.iter().enumerate() {
        while at != 0 && !states[at].next.contains_key(&ch) {
            at = states[at].fail;
        }
        at = states[at].next.get(&ch).copied().unwrap_or(0);
        for &form in &states[at].output {
            let start = end + 1 - forms[form].len();
            if matches!(mode, TermMode::Word)
                && ((start > 0 && word(source.chars[start - 1]))
                    || source.chars.get(end + 1).copied().is_some_and(word))
            {
                continue;
            }
            let old = best[start];
            if old == u8::MAX || forms[form].len() > forms[old as usize].len() {
                best[start] = form as u8;
            }
        }
    }
    let mut hits = vec![];
    let mut covered = 0;
    for (start, &form) in best.iter().enumerate() {
        if start < covered || form == u8::MAX {
            continue;
        }
        let length = forms[form as usize].len();
        covered = start + length;
        if form == 0 {
            continue;
        }
        if hits.len() == LIMIT {
            return (hits, true);
        }
        let found = forms[form as usize].iter().collect::<String>();
        hits.push(Hit {
            rule: index,
            start,
            count: length,
            message: Some(format!(
                "此处使用「{found}」；作者设置的统一写法为「{preferred}」。可核对是否有意保留。"
            )),
            suggestion: Some(preferred.into()),
        });
    }
    (hits, false)
}
fn pairs(
    source: &Source,
    index: usize,
    marks: &[super::contract::PunctuationPair],
    across: bool,
) -> (Vec<Hit>, bool) {
    let opens: BTreeMap<_, _> = marks
        .iter()
        .enumerate()
        .map(|(i, p)| (p.open.chars().next().unwrap(), i))
        .collect();
    let closes: BTreeMap<_, _> = marks
        .iter()
        .enumerate()
        .map(|(i, p)| (p.close.chars().next().unwrap(), i))
        .collect();
    let mut stack: Vec<(usize, usize)> = vec![];
    let mut hits = vec![];
    for (start, &ch) in source.chars.iter().enumerate() {
        if ch == '\n' && !across {
            for (pair, position) in stack.drain(..) {
                if hits.len() == LIMIT {
                    return (hits, true);
                }
                hits.push(Hit {
                    rule: index,
                    start: position,
                    count: 1,
                    message: Some(format!(
                        "本行的「{}」尚未找到对应的「{}」；请核对是否需要跨行检查。",
                        marks[pair].open, marks[pair].close
                    )),
                    suggestion: None,
                });
            }
            continue;
        }
        if let Some(&pair) = opens.get(&ch) {
            if stack.len() == MAX_DEPTH {
                if hits.len() == LIMIT {
                    return (hits, true);
                }
                hits.push(Hit {
                    rule: index,
                    start,
                    count: 1,
                    message: Some("标点嵌套超过本规则限额，后续未继续检查。".into()),
                    suggestion: None,
                });
                return (hits, true);
            }
            stack.push((pair, start));
        } else if let Some(&pair) = closes.get(&ch) {
            if stack.last().is_some_and(|&(open, _)| open == pair) {
                stack.pop();
            } else {
                if hits.len() == LIMIT {
                    return (hits, true);
                }
                let message = stack.last().map_or_else(
                    || format!("此处的「{ch}」没有前面的对应开标点，请作者核对。"),
                    |&(open, _)| {
                        format!(
                            "此处的「{ch}」与最近未闭合的「{}」不配对，请作者核对。",
                            marks[open].open
                        )
                    },
                );
                hits.push(Hit {
                    rule: index,
                    start,
                    count: 1,
                    message: Some(message),
                    suggestion: None,
                });
            }
        }
    }
    for (pair, start) in stack {
        if hits.len() == LIMIT {
            return (hits, true);
        }
        hits.push(Hit {
            rule: index,
            start,
            count: 1,
            message: Some(format!(
                "「{}」在本章检查范围内尚未找到对应的「{}」，可核对是否有意保留。",
                marks[pair].open, marks[pair].close
            )),
            suggestion: None,
        });
    }
    (hits, false)
}
pub(super) fn scan(source: &Source, rules: &[Rule]) -> (Vec<Hit>, bool) {
    let mut all = vec![];
    let mut truncated = false;
    for (index, rule) in rules.iter().enumerate() {
        let (hits, limited) = match rule {
            Rule::Terminology {
                preferred,
                variants,
                match_mode,
                ..
            } => terms(source, index, preferred, variants, *match_mode),
            Rule::PairedPunctuation {
                pairs: marks,
                across_lines,
                ..
            } => pairs(source, index, marks, *across_lines),
            _ => {
                let mut hits = vec![];
                let mut limited = false;
                for (line, start) in source.lines.iter().copied().enumerate() {
                    let end = source
                        .lines
                        .get(line + 1)
                        .map_or(source.chars.len(), |&n| n.saturating_sub(1) as usize);
                    match rule {
                        Rule::Literal { needle, .. } => {
                            let from = source.bytes[start as usize] as usize;
                            let text = &source.text[from..source.bytes[end] as usize];
                            for (byte, _) in text.match_indices(needle) {
                                if hits.len() == LIMIT {
                                    limited = true;
                                    break;
                                }
                                hits.push(Hit {
                                    rule: index,
                                    start: source.at_byte(from + byte),
                                    count: needle.chars().count(),
                                    message: None,
                                    suggestion: None,
                                });
                            }
                        }
                        Rule::MaxLineLength { characters, .. } => {
                            let length = end - start as usize;
                            let max = usize::from(*characters);
                            if length > max {
                                if hits.len() == LIMIT {
                                    limited = true;
                                    break;
                                }
                                hits.push(Hit {
                                    rule: index,
                                    start: start as usize + max,
                                    count: length - max,
                                    message: None,
                                    suggestion: None,
                                });
                            }
                        }
                        _ => unreachable!(),
                    }
                    if limited {
                        break;
                    }
                }
                (hits, limited)
            }
        };
        all.extend(hits);
        truncated |= limited;
    }
    all.sort_by_key(|h| (h.start, h.rule));
    truncated |= all.len() > LIMIT;
    all.truncate(LIMIT);
    (all, truncated)
}
