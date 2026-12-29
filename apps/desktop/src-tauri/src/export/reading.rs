use super::archive::pack;
use super::text::prose;
use super::{Format, Manuscript, Options, Separation};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};

const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>";
const XHTML: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" lang="zh-CN" xml:lang="zh-CN">"#;
const CONTAINER: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8"?>"#,
    r#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">"#,
    r#"<rootfiles><rootfile full-path="EPUB/package.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
);
const STYLE: &str = r#"
body {
    margin: 2em auto;
    padding: 0 1em;
    max-width: 42em;
    font-family: "Noto Serif CJK SC", "Songti SC", SimSun, serif;
    line-height: 1.8;
}
nav { margin-bottom: 2em; }
h1, h2, nav a, .prose {
    white-space: pre-wrap;
    white-space: break-spaces;
    overflow-wrap: anywhere;
    tab-size: 4;
}
.chapter-gap { height: 1.8em; }
.chapter-rule { border: 0; border-top: 1px solid; margin: 1.8em 0; }
.chapter-page {
    margin-top: 3.6em;
    page-break-before: always;
    break-before: page;
}
@media print {
    body { margin: 0; padding: 0; max-width: none; }
    .chapter-page { margin-top: 0; }
}
"#;

fn append_text(out: &mut String, text: &str) -> Result<(), String> {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#13;"),
            '\n' => out.push_str("&#10;"),
            '\t' => out.push_str("&#9;"),
            '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}' => {
                out.push(ch);
            }
            _ => return Err("阅读稿包含无法保留的控制字符。".into()),
        }
    }
    Ok(())
}

fn title_element(out: &mut String, tag: &str, title: &str) -> Result<(), String> {
    write!(out, "<{tag}>").unwrap();
    append_text(out, title)?;
    write!(out, "</{tag}>").unwrap();
    Ok(())
}

fn navigation(out: &mut String, book: &Manuscript<'_>, options: &Options) -> Result<(), String> {
    let epub = options.format == Format::Epub;
    if epub {
        out.push_str(r#"<nav epub:type="toc" id="toc"><h1>目录</h1><ol>"#);
    } else {
        out.push_str(r#"<nav aria-label="目录"><ol>"#);
    }
    let path = if epub { "text.xhtml" } else { "" };
    for (index, chapter) in book.chapters.iter().enumerate() {
        let number = index + 1;
        write!(out, r#"<li><a href="{path}#chapter-{number}">"#).unwrap();
        if options.include_chapter && !chapter.title.trim().is_empty() {
            append_text(out, chapter.title)?;
        } else {
            write!(out, "第 {number} 章").unwrap();
        }
        out.push_str("</a></li>");
    }
    out.push_str("</ol></nav>");
    Ok(())
}

fn content(out: &mut String, book: &Manuscript<'_>, options: &Options) -> Result<(), String> {
    out.push_str("<main>");
    if options.include_work {
        title_element(out, "h1", book.title)?;
    }
    let chapter_tag = if options.include_work { "h2" } else { "h1" };
    for (index, chapter) in book.chapters.iter().enumerate() {
        let mut section_class = "";
        if index != 0 {
            match options.separation {
                Separation::None | Separation::Verbatim => {}
                Separation::Blank => out.push_str(r#"<div class="chapter-gap"></div>"#),
                Separation::Rule => out.push_str(r#"<hr class="chapter-rule"/>"#),
                Separation::Page => section_class = r#" class="chapter-page""#,
            }
        }
        let number = index + 1;
        write!(out, r#"<section id="chapter-{number}"{section_class}>"#).unwrap();
        if options.include_chapter && !chapter.title.is_empty() {
            title_element(out, chapter_tag, chapter.title)?;
        }
        out.push_str(r#"<div class="prose" xml:space="preserve">"#);
        append_text(out, &prose(chapter.text, options))?;
        out.push_str("</div></section>");
    }
    out.push_str("</main>");
    Ok(())
}

fn xhtml_header(title: &str) -> String {
    format!(
        r#"{XML}{XHTML}<head><title>{title}</title><link rel="stylesheet" href="style.css"/></head><body>"#
    )
}

fn modification_date(seconds: u64) -> Result<String, String> {
    let mut days = seconds / 86_400;
    let mut year = 1970;
    let leap = |year| year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    while year <= 9999 {
        let year_days = if leap(year) { 366 } else { 365 };
        if days < year_days {
            break;
        }
        days -= year_days;
        year += 1;
    }
    if year > 9999 {
        return Err("系统时间超出 EPUB 日期范围。".into());
    }
    let month_days = [
        31,
        if leap(year) { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut month = 1;
    for length in month_days {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    let day = days + 1;
    let hour = seconds / 3600 % 24;
    let minute = seconds / 60 % 60;
    let second = seconds % 60;
    Ok(format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z"
    ))
}

fn epub(book: &Manuscript<'_>, options: &Options, title: &str) -> Result<Vec<u8>, String> {
    let mut chapter_document = xhtml_header(title);
    content(&mut chapter_document, book, options)?;
    chapter_document.push_str("</body></html>");
    let mut nav_document = xhtml_header("目录");
    navigation(&mut nav_document, book, options)?;
    nav_document.push_str("</body></html>");

    let mut digest = Sha256::new();
    digest.update(chapter_document.as_bytes());
    digest.update(nav_document.as_bytes());
    digest.update(STYLE.as_bytes());
    let identifier = digest.finalize();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "系统时间超出 EPUB 日期范围。".to_string())?;
    let modified = modification_date(now.as_secs())?;
    let package = format!(
        r#"{XML}<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="book-id" xml:lang="zh-CN">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
<dc:identifier id="book-id">urn:sha256:{identifier:x}</dc:identifier>
<dc:title>{title}</dc:title>
<dc:language>zh-CN</dc:language>
<meta property="dcterms:modified">{modified}</meta>
</metadata>
<manifest>
<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
<item id="text" href="text.xhtml" media-type="application/xhtml+xml"/>
<item id="style" href="style.css" media-type="text/css"/>
</manifest>
<spine><itemref idref="text"/></spine>
</package>"#
    );
    pack(vec![
        ("mimetype", b"application/epub+zip".to_vec()),
        ("META-INF/container.xml", CONTAINER.as_bytes().to_vec()),
        ("EPUB/package.opf", package.into_bytes()),
        ("EPUB/nav.xhtml", nav_document.into_bytes()),
        ("EPUB/text.xhtml", chapter_document.into_bytes()),
        ("EPUB/style.css", STYLE.as_bytes().to_vec()),
    ])
}

pub(crate) fn render(book: &Manuscript<'_>, options: &Options) -> Result<Vec<u8>, String> {
    options.validate()?;
    let mut title = String::new();
    if options.include_work && !book.title.trim().is_empty() {
        append_text(&mut title, book.title)?;
    } else {
        title.push_str("阅读稿");
    }
    match options.format {
        Format::Html => {
            let mut out = format!(
                r#"<!doctype html><html lang="zh-CN"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"><title>{title}</title><style>{STYLE}</style></head><body>"#
            );
            navigation(&mut out, book, options)?;
            content(&mut out, book, options)?;
            out.push_str("</body></html>");
            Ok(out.into_bytes())
        }
        Format::Epub => epub(book, options, &title),
        _ => Err("阅读稿格式无效。".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{LineEnding, Section};

    fn options(format: Format) -> Options {
        Options {
            format,
            split: false,
            include_work: true,
            include_chapter: true,
            separation: Separation::Page,
            indent: false,
            line_ending: LineEnding::Original,
            bom: false,
            file_stem: String::new(),
        }
    }

    fn manuscript() -> Manuscript<'static> {
        Manuscript {
            title: "旧城 & 夜",
            chapters: vec![
                Section {
                    title: "<雪>",
                    text: "  第一行 \r\n\r\t第二行\n<img src=x>\r",
                },
                Section {
                    title: "<雪>",
                    text: "",
                },
            ],
        }
    }

    #[test]
    fn html_preserves_whitespace_and_escapes_user_markup() {
        let html =
            String::from_utf8(render(&manuscript(), &options(Format::Html)).unwrap()).unwrap();
        assert!(html.contains("<h1>旧城 &amp; 夜</h1>"));
        assert!(html.contains("<h2>&lt;雪&gt;</h2>"));
        assert!(
            html.contains("  第一行 &#13;&#10;&#13;&#9;第二行&#10;&lt;img src=x&gt;&#13;</div>")
        );
        assert!(html.contains(r##"href="#chapter-2""##));
        assert!(html.contains(r#"<section id="chapter-2" class="chapter-page">"#));
        assert!(!html.contains("<img"));
    }

    #[test]
    fn disabled_titles_stay_out_of_document_and_navigation() {
        let mut opts = options(Format::Html);
        opts.include_work = false;
        opts.include_chapter = false;
        opts.separation = Separation::Blank;
        let html = String::from_utf8(render(&manuscript(), &opts).unwrap()).unwrap();
        assert!(html.contains("<title>阅读稿</title>"));
        assert!(html.contains(">第 2 章</a>"));
        assert!(html.contains(r#"<div class="chapter-gap"></div>"#));
        assert!(!html.contains("旧城") && !html.contains("雪"));
        assert!(!html.contains("<h1>") && !html.contains("<h2>"));
    }

    #[test]
    fn html_applies_indent_and_line_endings_before_escaping() {
        let mut opts = options(Format::Html);
        opts.include_work = false;
        opts.separation = Separation::Rule;
        opts.indent = true;
        opts.line_ending = LineEnding::Lf;
        let html = String::from_utf8(render(&manuscript(), &opts).unwrap()).unwrap();
        assert!(html.contains("<h1>&lt;雪&gt;</h1>"));
        assert!(
            html.contains("  第一行 &#10;&#10;&#9;第二行&#10;　　&lt;img src=x&gt;&#10;</div>")
        );
        assert!(html.contains(r#"<hr class="chapter-rule"/>"#));
    }

    #[test]
    fn epub_has_first_stored_mimetype_and_linked_chapter_anchors() {
        let bytes = render(&manuscript(), &options(Format::Epub)).unwrap();
        assert_eq!(&bytes[..4], b"PK\x03\x04");
        assert_eq!(&bytes[8..10], &[0, 0]);
        assert_eq!(&bytes[28..30], &[0, 0]);
        assert_eq!(&bytes[30..58], b"mimetypeapplication/epub+zip");
        let archive = String::from_utf8_lossy(&bytes);
        assert!(archive.contains(r#"full-path="EPUB/package.opf""#));
        assert!(archive.contains(r#"<spine><itemref idref="text"/></spine>"#));
        assert!(archive.contains(r#"href="text.xhtml#chapter-2""#));
        assert!(archive.contains(r#"<section id="chapter-2" class="chapter-page">"#));
    }

    #[test]
    fn epub_preserves_only_xml_text_and_formats_utc_dates() {
        let mut book = manuscript();
        book.chapters[0].text = "数字\u{0}后";
        assert!(render(&book, &options(Format::Epub)).is_err());
        assert_eq!(modification_date(0).unwrap(), "1970-01-01T00:00:00Z");
        assert_eq!(
            modification_date(951_827_696).unwrap(),
            "2000-02-29T12:34:56Z"
        );
    }
}
