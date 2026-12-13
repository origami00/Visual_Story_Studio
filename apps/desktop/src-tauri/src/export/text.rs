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
    let mut start = 0;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if matches!(bytes[i], b'\r' | b'\n') {
            append_line(&mut result, &text[start..i], options.indent);
            let end = if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
                i + 2
            } else {
                i + 1
            };
            result.push_str(match options.line_ending {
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
    append_line(&mut result, &text[start..], options.indent);
    result
}

fn append_line(out: &mut String, line: &str, indent: bool) {
    if indent && line.chars().next().is_some_and(|c| !c.is_whitespace()) {
        out.push_str("　　");
    }
    out.push_str(line);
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

fn literal(text: &str, newline: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    let fence = "`".repeat((longest + 1).max(3));
    // Always append one wrapper newline, including when the source already has one.
    format!("{fence}{newline}{text}{newline}{fence}")
}

pub(crate) fn render(book: &Manuscript<'_>, options: &Options) -> Result<Vec<u8>, String> {
    let markdown = match options.format {
        Format::Txt => false,
        Format::Markdown => true,
        _ => return Err("此文本导出器不支持所选格式。".into()),
    };
    let nl = match options.line_ending {
        LineEnding::Crlf => "\r\n",
        _ => "\n",
    };
    let mut out = String::new();
    if options.include_work {
        if markdown {
            out.push_str("# ");
            out.push_str(&heading(book.title));
        } else {
            out.push_str(book.title);
        }
        out.push_str(nl);
        out.push_str(nl);
    }
    for (index, chapter) in book.chapters.iter().enumerate() {
        if index > 0 {
            match options.separation {
                Separation::None => out.push_str(nl),
                Separation::Blank => {
                    out.push_str(nl);
                    out.push_str(nl);
                }
                Separation::Rule => {
                    out.push_str(nl);
                    out.push_str(nl);
                    out.push_str("---");
                    out.push_str(nl);
                    out.push_str(nl);
                }
                Separation::Page => {
                    out.push_str(nl);
                    out.push_str(nl);
                    out.push_str(if markdown {
                        "<!-- vss-page-break -->"
                    } else {
                        "\u{c}"
                    });
                    out.push_str(nl);
                    out.push_str(nl);
                }
            }
        }
        if options.include_chapter && !chapter.title.is_empty() {
            if markdown {
                out.push_str("## ");
                out.push_str(&heading(chapter.title));
            } else {
                out.push_str(chapter.title);
            }
            out.push_str(nl);
            out.push_str(nl);
        }
        let text = prose(chapter.text, options);
        if markdown {
            out.push_str(&literal(&text, nl));
        } else {
            out.push_str(&text);
        }
    }
    let mut bytes = Vec::with_capacity(out.len() + 3);
    if !markdown && options.bom {
        bytes.extend_from_slice(&[0xef, 0xbb, 0xbf]);
    }
    bytes.extend_from_slice(out.as_bytes());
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
