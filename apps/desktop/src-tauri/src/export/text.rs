//! Lossless plain text and literal Markdown export. No source text is trimmed.
use super::{Format, LineEnding, Manuscript, Options, Separation};

/// Split all three conventional line endings, keeping every empty final line.
pub(crate) fn lines(text: &str) -> Vec<&str> {
    let mut result = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if matches!(bytes[i], b'\r' | b'\n') {
            result.push(&text[start..i]);
            if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
                i += 1;
            }
            start = i + 1;
        }
        i += 1;
    }
    result.push(&text[start..]);
    result
}

/// Apply only explicitly selected transformations; default is byte-for-byte UTF-8.
pub(crate) fn prose(text: &str, options: &Options) -> String {
    let mut result = String::with_capacity(text.len());
    write_prose(text, options, &mut |piece| result.push_str(piece));
    result
}

fn write_prose(text: &str, options: &Options, send: &mut impl FnMut(&str)) {
    if !options.indent && options.line_ending == LineEnding::Original {
        send(text);
        return;
    }
    let mut start = 0;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if matches!(bytes[i], b'\r' | b'\n') {
            append_line(send, &text[start..i], options.indent);
            let end = if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
                i + 2
            } else {
                i + 1
            };
            send(match options.line_ending {
                LineEnding::Original => &text[i..end],
                LineEnding::Lf => "\n",
                LineEnding::Crlf => "\r\n",
            });
            i = end;
            start = end;
        } else {
            i += 1;
        }
    }
    append_line(send, &text[start..], options.indent);
}

fn append_line(send: &mut impl FnMut(&str), line: &str, indent: bool) {
    if indent && line.chars().next().is_some_and(|c| !c.is_whitespace()) {
        send("　　");
    }
    send(line);
}

fn heading(title: &str) -> String {
    let mut result = String::new();
    for c in title.chars() {
        // Numeric entities are decoded as literal characters, never Markdown syntax.
        if c.is_ascii_punctuation() || c.is_control() || c == ' ' {
            result.push_str(&format!("&#{};", c as u32));
        } else {
            result.push(c);
        }
    }
    result
}

// Indentation and newline conversion cannot change a run of backticks.
// Borrow the longest run to avoid allocating an unbounded fence for a preview.
fn fence_prefix(text: &str) -> &str {
    let mut longest = "``";
    let mut run = 0;
    for (i, byte) in text.bytes().enumerate() {
        if byte == b'`' {
            run += 1;
            if run > longest.len() {
                longest = &text[i + 1 - run..=i];
            }
        } else {
            run = 0;
        }
    }
    longest
}

/// Emit one chapter, including the applicable heading or preceding separator.
/// The review viewport and the published text share this exact output order.
pub(super) fn write_section(
    work: &str,
    chapter: super::Section<'_>,
    first: bool,
    options: &Options,
    send: &mut impl FnMut(&str),
) {
    let markdown = options.format == Format::Markdown;
    let nl = match options.line_ending {
        LineEnding::Crlf => "\r\n",
        _ => "\n",
    };
    if first && options.include_work {
        if markdown {
            send("# ");
            send(&heading(work));
        } else {
            send(work);
        }
        send(nl);
        send(nl);
    }
    if !first && options.separation != Separation::Verbatim {
        send(nl);
        if options.separation != Separation::None {
            send(nl);
        }
        if matches!(options.separation, Separation::Rule | Separation::Page) {
            send(match options.separation {
                Separation::Rule => "---",
                _ if markdown => "<!-- vss-page-break -->",
                _ => "\u{c}",
            });
            send(nl);
            send(nl);
        }
    }
    if options.include_chapter && !chapter.title.is_empty() {
        if markdown {
            send("## ");
            send(&heading(chapter.title));
        } else {
            send(chapter.title);
        }
        send(nl);
        send(nl);
    }
    if markdown {
        let prefix = fence_prefix(chapter.text);
        send(prefix);
        send("`");
        send(nl);
        write_prose(chapter.text, options, send);
        // Keep the wrapper newline even when the body has a final line break.
        send(nl);
        send(prefix);
        send("`");
    } else {
        write_prose(chapter.text, options, send);
    }
}

pub(crate) fn render(book: &Manuscript<'_>, options: &Options) -> Result<Vec<u8>, String> {
    options.validate()?;
    if !matches!(options.format, Format::Txt | Format::Markdown) {
        return Err("此文本导出器不支持所选格式。".into());
    }
    let mut bytes = Vec::new();
    if options.format == Format::Txt && options.bom {
        bytes.extend_from_slice(&[0xef, 0xbb, 0xbf]);
    }
    for (index, chapter) in book.chapters.iter().enumerate() {
        write_section(book.title, *chapter, index == 0, options, &mut |piece| {
            bytes.extend_from_slice(piece.as_bytes());
        });
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::super::Section;
    use super::*;

    fn options() -> Options {
        Options {
            format: Format::Txt,
            split: false,
            include_work: false,
            include_chapter: false,
            separation: Separation::Blank,
            indent: false,
            line_ending: LineEnding::Original,
            bom: false,
            file_stem: String::new(),
        }
    }
    fn export(text: &str, options: &Options) -> String {
        String::from_utf8(
            render(
                &Manuscript {
                    title: "作品",
                    chapters: vec![Section {
                        title: "章节",
                        text,
                    }],
                },
                options,
            )
            .unwrap(),
        )
        .unwrap()
    }
    #[test]
    fn only_body_paragraphs_are_indented() {
        let mut o = options();
        o.include_work = true;
        o.include_chapter = true;
        o.indent = true;
        assert_eq!(export("正文\n\n 尾", &o), "作品\n\n章节\n\n　　正文\n\n 尾");
    }
    #[test]
    fn plain_default_preserves_unicode_and_every_byte() {
        for text in [
            "",
            "\r\n",
            "\r\n\n\r",
            "中文😀e\u{301}\t  \r\n　段落\n\n  尾  \r",
            "# [x](y) <script>&\\`*_\u{0}",
        ] {
            assert_eq!(export(text, &options()), text);
        }
    }
    #[test]
    fn split_preserves_empty_and_mixed_endings() {
        assert_eq!(lines("a\r\nb\rc\n\n"), vec!["a", "b", "c", "", ""]);
        assert_eq!(lines(""), vec![""]);
        assert_eq!(lines("\r\n"), vec!["", ""]);
    }
    #[test]
    fn indentation_preserves_existing_whitespace_and_endings() {
        let mut o = options();
        o.indent = true;
        assert_eq!(
            prose("甲\r\n\n 乙\r\t丙\n　丁\n😀", &o),
            "　　甲\r\n\n 乙\r\t丙\n　丁\n　　😀"
        );
        o.line_ending = LineEnding::Crlf;
        assert_eq!(
            prose("甲\r\n乙\r丙\n", &o),
            "　　甲\r\n　　乙\r\n　　丙\r\n"
        );
        o.line_ending = LineEnding::Lf;
        assert_eq!(prose("\r\n\r\n", &o), "\n\n");
    }
    #[test]
    fn markdown_literal_round_trip_including_fences_and_tail() {
        let mut o = options();
        o.format = Format::Markdown;
        o.bom = true;
        for text in [
            "",
            "\n",
            "  中文\t\r\n\r尾  \n\n",
            "```\n</pre><script>&\n``````\n# 标题\n---",
        ] {
            let rendered = export(text, &o);
            let (fence, rest) = rendered.split_once('\n').unwrap();
            assert!(fence.len() >= 3 && fence.bytes().all(|b| b == b'`'));
            let body = rest.strip_suffix(&format!("\n{fence}")).unwrap();
            assert_eq!(body, text);
            assert!(!rendered.starts_with('\u{feff}'));
        }
    }
    #[test]
    fn headings_escape_markup_and_control_characters() {
        assert_eq!(
            heading("# <&>\n[x]"),
            "&#35;&#32;&#60;&#38;&#62;&#10;&#91;x&#93;"
        );
    }
    #[test]
    fn separators_and_bom_are_explicit() {
        let book = Manuscript {
            title: "作品",
            chapters: vec![
                Section {
                    title: "甲",
                    text: "A",
                },
                Section {
                    title: "乙",
                    text: "B",
                },
            ],
        };
        let mut o = options();
        for (sep, expected) in [
            (Separation::Verbatim, "AB"),
            (Separation::None, "A\nB"),
            (Separation::Blank, "A\n\nB"),
            (Separation::Rule, "A\n\n---\n\nB"),
            (Separation::Page, "A\n\n\u{c}\n\nB"),
        ] {
            o.separation = sep;
            assert_eq!(render(&book, &o).unwrap(), expected.as_bytes());
        }
        o.bom = true;
        assert!(render(&book, &o).unwrap().starts_with(&[0xef, 0xbb, 0xbf]));
        o.include_work = true;
        o.include_chapter = true;
        o.bom = false;
        o.line_ending = LineEnding::Crlf;
        assert!(
            String::from_utf8(render(&book, &o).unwrap())
                .unwrap()
                .starts_with("作品\r\n\r\n甲\r\n\r\nA")
        );
    }
}
