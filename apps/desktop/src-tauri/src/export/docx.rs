use super::{
    Manuscript, Options, Separation, archive,
    text::{lines, prose},
};

const XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const WORD_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const CONTENT_TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>"#;
const PACKAGE_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
const DOCUMENT_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
const A4: &str = r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>"#;
const RULE: &str = r#"<w:p><w:pPr><w:pBdr><w:bottom w:val="single" w:sz="4" w:space="1" w:color="auto"/></w:pBdr></w:pPr></w:p>"#;
const STYLES: &str = r#"
<w:docDefaults><w:rPrDefault><w:rPr>
  <w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="宋体" w:cs="Calibri"/>
  <w:sz w:val="24"/><w:szCs w:val="24"/><w:lang w:val="zh-CN" w:eastAsia="zh-CN"/>
</w:rPr></w:rPrDefault><w:pPrDefault><w:pPr>
  <w:spacing w:after="0" w:line="360" w:lineRule="auto"/>
</w:pPr></w:pPrDefault></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>
<w:style w:type="paragraph" w:styleId="Heading1">
  <w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/>
  <w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before="240" w:after="160"/><w:outlineLvl w:val="0"/></w:pPr>
  <w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="黑体"/><w:b/><w:sz w:val="40"/><w:szCs w:val="40"/></w:rPr>
</w:style>
<w:style w:type="paragraph" w:styleId="Heading2">
  <w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/>
  <w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before="160" w:after="120"/><w:outlineLvl w:val="1"/></w:pPr>
  <w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="黑体"/><w:b/><w:sz w:val="32"/><w:szCs w:val="32"/></w:rPr>
</w:style>"#;

pub(crate) fn render(book: &Manuscript<'_>, options: &Options) -> Result<Vec<u8>, String> {
    let document = document_xml(book, options)?;
    archive::pack(vec![
        ("[Content_Types].xml", xml_part(CONTENT_TYPES)),
        ("_rels/.rels", xml_part(PACKAGE_RELS)),
        ("word/document.xml", document.into_bytes()),
        (
            "word/styles.xml",
            format!(r#"{XML}<w:styles xmlns:w="{WORD_NS}">{STYLES}</w:styles>"#).into_bytes(),
        ),
        ("word/_rels/document.xml.rels", xml_part(DOCUMENT_RELS)),
    ])
}

fn xml_part(content: &str) -> Vec<u8> {
    format!("{XML}{content}").into_bytes()
}

fn document_xml(book: &Manuscript<'_>, options: &Options) -> Result<String, String> {
    options.validate()?;
    let mut xml = format!(r#"{XML}<w:document xmlns:w="{WORD_NS}"><w:body>"#);
    if options.include_work {
        paragraph(&mut xml, book.title, Some("Heading1"), false)?;
    }
    for (index, chapter) in book.chapters.iter().enumerate() {
        let page_break = index > 0 && options.separation == Separation::Page;
        if index > 0 {
            match options.separation {
                Separation::Blank => xml.push_str("<w:p/>"),
                Separation::Rule => xml.push_str(RULE),
                Separation::None | Separation::Page | Separation::Verbatim => {}
            }
        }
        let show_title = options.include_chapter && !chapter.title.is_empty();
        if show_title {
            let style = if options.include_work {
                "Heading2"
            } else {
                "Heading1"
            };
            paragraph(&mut xml, chapter.title, Some(style), page_break)?;
        }
        let body = prose(chapter.text, options);
        for (line_index, line) in lines(&body).into_iter().enumerate() {
            paragraph(
                &mut xml,
                line,
                None,
                page_break && !show_title && line_index == 0,
            )?;
        }
    }
    xml.push_str(A4);
    xml.push_str("</w:body></w:document>");
    Ok(xml)
}

fn paragraph(
    xml: &mut String,
    text: &str,
    style: Option<&str>,
    page_break: bool,
) -> Result<(), String> {
    xml.push_str("<w:p>");
    if style.is_some() || page_break {
        xml.push_str("<w:pPr>");
        if let Some(style) = style {
            xml.push_str(r#"<w:pStyle w:val=""#);
            xml.push_str(style);
            xml.push_str(r#""/>"#);
        }
        if page_break {
            xml.push_str("<w:pageBreakBefore/>");
        }
        xml.push_str("</w:pPr>");
    }
    if !text.is_empty() {
        xml.push_str("<w:r>");
        for (line_index, line) in lines(text).into_iter().enumerate() {
            if line_index > 0 {
                xml.push_str("<w:br/>");
            }
            for (tab_index, segment) in line.split('\t').enumerate() {
                if tab_index > 0 {
                    xml.push_str("<w:tab/>");
                }
                if !segment.is_empty() {
                    xml.push_str(r#"<w:t xml:space="preserve">"#);
                    escape_xml(xml, segment)?;
                    xml.push_str("</w:t>");
                }
            }
        }
        xml.push_str("</w:r>");
    }
    xml.push_str("</w:p>");
    Ok(())
}

fn escape_xml(xml: &mut String, text: &str) -> Result<(), String> {
    for character in text.chars() {
        match character {
            '&' => xml.push_str("&amp;"),
            '<' => xml.push_str("&lt;"),
            '>' => xml.push_str("&gt;"),
            '\u{0}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {
                return Err("作品包含 DOCX 无法保存的字符。".into());
            }
            _ => xml.push(character),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{Format, LineEnding, Section};

    fn options() -> Options {
        Options {
            format: Format::Docx,
            split: false,
            include_work: true,
            include_chapter: true,
            separation: Separation::None,
            indent: false,
            line_ending: LineEnding::Original,
            bom: false,
            file_stem: String::new(),
        }
    }

    #[test]
    fn packages_a4_with_utf8_text_styles_and_relationships() {
        let book = Manuscript {
            title: "作&品",
            chapters: vec![Section {
                title: "第<一>章",
                text: " 鲁迅\t😀𠮷  \r\n\r\n末行\r",
            }],
        };
        let bytes = render(&book, &options()).unwrap();
        assert_eq!(&bytes[..4], b"PK\x03\x04");
        let stored = String::from_utf8_lossy(&bytes);
        for part in [
            "[Content_Types].xml",
            "_rels/.rels",
            "word/document.xml",
            "word/styles.xml",
            "word/_rels/document.xml.rels",
        ] {
            assert!(stored.contains(part), "{part}");
        }
        assert!(stored.contains(A4));
        assert!(stored.contains(r#"w:eastAsia="宋体""#));
        assert!(stored.contains(r#"w:eastAsia="黑体""#));
        assert!(stored.contains("作&amp;品"));
        assert!(stored.contains("第&lt;一&gt;章"));
        assert!(stored.contains(
            r#"<w:t xml:space="preserve"> 鲁迅</w:t><w:tab/><w:t xml:space="preserve">😀𠮷  </w:t>"#
        ));
        assert!(stored.contains(r#"</w:r></w:p><w:p></w:p><w:p><w:r><w:t xml:space="preserve">末行</w:t></w:r></w:p><w:p></w:p>"#));
    }

    #[test]
    fn preserves_title_breaks_and_attaches_pagination_to_next_chapter() {
        let book = Manuscript {
            title: "作品",
            chapters: vec![
                Section {
                    title: "一\r\n二",
                    text: "正文",
                },
                Section {
                    title: "下一章",
                    text: "\n正文",
                },
            ],
        };
        let mut settings = options();
        settings.separation = Separation::Page;
        let xml = document_xml(&book, &settings).unwrap();
        assert!(xml.contains(r#"一</w:t><w:br/><w:t xml:space="preserve">二"#));
        assert_eq!(xml.matches("<w:pageBreakBefore/>").count(), 1);
        assert!(xml.contains(r#"<w:pStyle w:val="Heading2"/><w:pageBreakBefore/>"#));

        settings.include_work = false;
        let xml = document_xml(&book, &settings).unwrap();
        assert_eq!(xml.matches(r#"<w:pStyle w:val="Heading1"/>"#).count(), 2);
        assert!(!xml.contains("作品"));

        settings.include_chapter = false;
        let xml = document_xml(&book, &settings).unwrap();
        assert!(xml.contains("<w:p><w:pPr><w:pageBreakBefore/></w:pPr></w:p>"));
        assert!(!xml.contains("下一章"));

        settings.separation = Separation::Blank;
        assert_eq!(
            document_xml(&book, &settings)
                .unwrap()
                .matches("<w:p/>")
                .count(),
            1
        );
        settings.separation = Separation::Rule;
        assert_eq!(
            document_xml(&book, &settings)
                .unwrap()
                .matches(RULE)
                .count(),
            1
        );
    }

    #[test]
    fn rejects_invalid_xml_characters_in_selected_content() {
        for text in ["\0", "\u{000c}", "\u{fffe}", "\u{ffff}"] {
            let book = Manuscript {
                title: "作品",
                chapters: vec![Section {
                    title: "章节",
                    text,
                }],
            };
            assert!(render(&book, &options()).is_err());
        }
    }
}
