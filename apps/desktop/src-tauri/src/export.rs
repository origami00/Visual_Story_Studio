//! Render a verified snapshot. Only host::export may publish it outside the project.
mod archive;
mod difference;
pub(crate) mod disk;
mod docx;
#[cfg(test)]
mod manuscript_roundtrip;
mod pdf;
mod reading;
pub(crate) mod review;
mod text;

use crate::{copy_text::file_stem, folder::FolderGuard, manuscripts::Work};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Format {
    Txt,
    Markdown,
    Docx,
    Html,
    Epub,
    Pdf,
}

impl Format {
    fn extension(self) -> &'static str {
        match self {
            Self::Txt => "txt",
            Self::Markdown => "md",
            Self::Docx => "docx",
            Self::Html => "html",
            Self::Epub => "epub",
            Self::Pdf => "pdf",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Separation {
    Verbatim,
    None,
    Blank,
    Rule,
    Page,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum LineEnding {
    Original,
    Lf,
    Crlf,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Options {
    format: Format,
    split: bool,
    include_work: bool,
    include_chapter: bool,
    separation: Separation,
    indent: bool,
    line_ending: LineEnding,
    bom: bool,
    file_stem: String,
}

impl Options {
    fn validate(&self) -> Result<(), String> {
        if self.separation == Separation::Verbatim
            && (self.format != Format::Txt
                || self.split
                || self.include_work
                || self.include_chapter
                || self.indent
                || self.line_ending != LineEnding::Original
                || self.bom)
        {
            return Err(
                "原样拼接正文仅支持单个 UTF-8 TXT 文件，请保留原始换行并关闭标题、缩进和 BOM。"
                    .into(),
            );
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub project_id: String,
    pub work_id: String,
    pub document_id: String,
    pub revision: i64,
    pub chapter_ids: Vec<String>,
    pub assembly_source_hash: Option<String>,
    pub options: Options,
}

#[derive(Clone, Copy)]
struct Section<'a> {
    title: &'a str,
    text: &'a str,
}
struct Manuscript<'a> {
    title: &'a str,
    chapters: Vec<Section<'a>>,
}

// Unlike source_hash, this represents only the bytes of the single TXT.
// Titles, identities, and chapter boundaries must not affect a file comparison.
#[derive(Serialize)]
struct Verbatim {
    bytes: usize,
    sha256: String,
}

impl Verbatim {
    fn selected(work: &Work) -> Result<Self, String> {
        let mut bytes = 0usize;
        let mut hash = Sha256::new();
        for chapter in &work.chapters {
            bytes = bytes
                .checked_add(chapter.text.len())
                .ok_or("作品过大，请分批导出。")?;
            hash.update(chapter.text.as_bytes());
        }
        Ok(Self {
            bytes,
            sha256: format!("{:x}", hash.finalize()),
        })
    }

    // Check the actual renderer output against the saved selection before
    // staging any file. The receipt describes this buffer, not the preview.
    fn verified(work: &Work, rendered: &[u8]) -> Result<Self, String> {
        const MISMATCH: &str = "原样拼接正文与所选章节不一致，未写入文件。";
        let mut rest = rendered;
        for chapter in &work.chapters {
            rest = rest.strip_prefix(chapter.text.as_bytes()).ok_or(MISMATCH)?;
        }
        if !rest.is_empty() {
            return Err(MISMATCH.into());
        }
        Ok(Self {
            bytes: rendered.len(),
            sha256: format!("{:x}", Sha256::digest(rendered)),
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Preview {
    files: Vec<String>,
    group: Option<String>,
    sample: String,
    truncated: bool,
    pub source_hash: String,
    chapters: usize,
    items: Vec<review::Item>,
    characters: usize,
    pub existing_digest: Option<String>,
    pub conflict: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    verbatim: Option<Verbatim>,
    #[serde(skip_serializing_if = "Option::is_none")]
    difference: Option<difference::Difference>,
}

impl Preview {
    fn attach_existing(&mut self, existing: difference::Existing) -> Result<(), String> {
        let differs = self
            .verbatim
            .as_ref()
            .is_some_and(|v| v.sha256 != existing.sha256);
        if differs != existing.difference.is_some() {
            return Err("无法核对同名文件的差异，请重新预览。".into());
        }
        self.conflict = true;
        self.existing_digest = Some(existing.sha256);
        self.difference = existing.difference;
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Receipt {
    pub job_id: String,
    pub path: PathBuf,
    pub recovery_path: Option<PathBuf>,
    count: usize,
    bytes: usize,
    source_hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    verbatim: Option<Verbatim>,
}

fn manuscript(work: &Work) -> Manuscript<'_> {
    Manuscript {
        title: &work.title,
        chapters: work
            .chapters
            .iter()
            .map(|ch| Section {
                title: &ch.title,
                text: &ch.text,
            })
            .collect(),
    }
}

#[cfg(test)]
pub(crate) fn fixture_verbatim_digest(
    work: &Work,
    options: &Options,
) -> Result<(usize, String), String> {
    if options.separation != Separation::Verbatim {
        return Err("仅可核对选择了「原样拼接正文」的 TXT。".into());
    }
    let bytes = text::render(&manuscript(work), options)?;
    let result = Verbatim::verified(work, &bytes)?;
    Ok((result.bytes, result.sha256))
}

#[cfg(test)]
pub(crate) fn fixture_verbatim_compare(
    work: &Work,
    options: &Options,
    existing: &str,
) -> Result<Preview, String> {
    if options.separation != Separation::Verbatim {
        return Err("仅可核对选择了「原样拼接正文」的 TXT。".into());
    }
    let mut result = preview(work, options, None)?;
    result.attach_existing(difference::read(existing.as_bytes(), Some(work))?)?;
    Ok(result)
}

// Length-prefixed original UTF-8 bytes. The order and identity are signed too,
// so equal titles and differently chunked text cannot alias a preview.
fn source_hash(work: &Work) -> String {
    let mut hash = Sha256::new();
    let mut field = |value: &str| {
        hash.update((value.len() as u64).to_le_bytes());
        hash.update(value.as_bytes());
    };
    field(&work.id);
    field(&work.title);
    field(&work.document_id);
    field(&work.revision.to_string());
    for ch in &work.chapters {
        field(&ch.id);
        field(&ch.title);
        field(&ch.text);
    }
    format!("{:x}", hash.finalize())
}

fn filenames(book: &Manuscript<'_>, options: &Options) -> (Option<String>, Vec<String>) {
    let ext = options.format.extension();
    let stem = if options.file_stem.trim().is_empty() {
        if book.chapters.len() == 1 && !options.split && !book.chapters[0].title.is_empty() {
            file_stem(&format!("{} - {}", book.title, book.chapters[0].title))
        } else {
            file_stem(book.title)
        }
    } else {
        file_stem(&options.file_stem)
    };
    if !options.split {
        return (None, vec![format!("{stem}.{ext}")]);
    }
    let width = book.chapters.len().to_string().len().max(3);
    let names = book
        .chapters
        .iter()
        .enumerate()
        .map(|(index, ch)| format!("{:0width$}-{}.{ext}", index + 1, file_stem(ch.title)))
        .collect();
    (Some(stem), names)
}

// Bound both IPC and formatting work. Always preview complete Unicode scalar
// values. A split export previews the first file, never the combined artifact.
fn sample(book: &Manuscript<'_>, options: &Options) -> Result<(String, bool), String> {
    let mut remaining = 4096;
    // Verbatim has no headings, separators or generated page breaks. Count only
    // emitted scalars, including literal form feeds, even after empty chapters.
    if options.separation == Separation::Verbatim {
        let mut body = book.chapters.iter().flat_map(|ch| ch.text.chars());
        let value = body.by_ref().take(remaining).collect();
        return Ok((value, body.next().is_some()));
    }
    let mut truncated = false;
    let mut excerpts = Vec::new();
    for ch in &book.chapters {
        if remaining == 0 || (options.split && !excerpts.is_empty()) {
            truncated = true;
            break;
        }
        let mut end = 0;
        for c in ch.text.chars().take(remaining) {
            end += c.len_utf8();
            remaining -= 1;
        }
        truncated |= end < ch.text.len();
        excerpts.push(Section {
            title: ch.title,
            text: &ch.text[..end],
        });
        remaining = remaining.saturating_sub(ch.title.chars().count() + 4);
    }
    let excerpt = Manuscript {
        title: book.title,
        chapters: excerpts,
    };
    let mut display = options.clone();
    display.bom = false;
    if display.format != Format::Markdown {
        display.format = Format::Txt;
    }
    let value =
        String::from_utf8(text::render(&excerpt, &display)?).map_err(|_| "无法生成正文预览。")?;
    Ok((value.replace('\u{c}', "—— 分页 ——"), truncated))
}

pub(crate) fn preview(
    work: &Work,
    options: &Options,
    folder: Option<&FolderGuard>,
) -> Result<Preview, String> {
    options.validate()?;
    let book = manuscript(work);
    let (group, files) = filenames(&book, options);
    let (sample, truncated) = sample(&book, options)?;
    let mut existing = None;
    let mut conflict = false;
    if let Some(folder) = folder {
        folder.verify()?;
        let target = folder.path().join(group.as_ref().unwrap_or(&files[0]));
        if target.to_str().is_none() {
            return Err("导出目录含无法显示的字符，请重选文件夹。".into());
        }
        match fs::symlink_metadata(target) {
            Ok(meta) => {
                conflict = true;
                if group.is_none() && meta.is_file() && !meta.is_symlink() {
                    existing = disk::existing_content(
                        folder,
                        &files[0],
                        (options.separation == Separation::Verbatim).then_some(work),
                    )?;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err("无法核对同名文件，请检查文件夹权限或路径长度。".into()),
        }
    }
    let items: Vec<_> = work.chapters.iter().map(review::Item::from).collect();
    let mut result = Preview {
        files,
        group,
        sample,
        truncated,
        existing_digest: None,
        difference: None,
        conflict,
        source_hash: source_hash(work),
        chapters: book.chapters.len(),
        characters: items.iter().map(|item| item.characters).sum(),
        items,
        verbatim: (options.separation == Separation::Verbatim)
            .then(|| Verbatim::selected(work))
            .transpose()?,
    };
    if let Some(existing) = existing {
        result.attach_existing(existing)?;
    }
    Ok(result)
}

#[cfg(windows)]
pub(crate) struct Publication<'a> {
    pub window: &'a tauri::Window,
    pub job_id: &'a str,
    pub folder: &'a FolderGuard,
    pub cancelled: &'a std::sync::Arc<AtomicBool>,
    pub expected: &'a str,
    pub replace_digest: Option<&'a str>,
}

#[cfg(windows)]
impl Publication<'_> {
    fn check(&self) -> Result<(), String> {
        if self.cancelled.load(Ordering::Acquire) {
            Err("导出已取消，原稿保持不变。".into())
        } else {
            Ok(())
        }
    }
    fn render(
        &self,
        book: &Manuscript<'_>,
        options: &Options,
        notify: impl Fn(&str),
    ) -> Result<Vec<u8>, String> {
        match options.format {
            Format::Txt | Format::Markdown => text::render(book, options),
            Format::Docx => docx::render(book, options),
            Format::Html | Format::Epub => reading::render(book, options),
            Format::Pdf => pdf::render(self.window, book, options, self.cancelled, notify),
        }
    }

    pub fn write(
        &self,
        work: &Work,
        options: &Options,
        progress: impl Fn(usize, usize, &str),
    ) -> Result<Receipt, String> {
        options.validate()?;
        self.check()?;
        let source_hash = source_hash(work);
        if source_hash != self.expected {
            return Err("预览后正文发生了变化，请重新核对。".into());
        }
        let book = manuscript(work);
        let (group, names) = filenames(&book, options);
        let total = names.len() + 2;
        let mut bytes = 0usize;
        let mut verbatim = None;
        progress(1, total, "正在排版");
        // A split book holds just one rendered chapter at a time, including
        // PDF and ZIP-backed formats. A late failure abandons the entire group.
        let published = disk::publish_rendered(
            self.folder,
            &names,
            group.as_deref(),
            self.replace_digest,
            self.cancelled,
            |index| {
                self.check()?;
                let notify = |msg: &str| progress(index + 1, total, msg);
                let rendered = if options.split {
                    let part = Manuscript {
                        title: book.title,
                        chapters: vec![book.chapters[index]],
                    };
                    self.render(&part, options, notify)?
                } else {
                    self.render(&book, options, notify)?
                };
                self.check()?;
                if options.separation == Separation::Verbatim {
                    verbatim = Some(Verbatim::verified(work, &rendered)?);
                    self.check()?;
                }
                bytes = bytes
                    .checked_add(rendered.len())
                    .ok_or("作品过大，请分批导出。")?;
                if index + 1 == names.len() {
                    progress(total - 1, total, "正在写入并校验文件");
                } else if index.is_multiple_of(8) || options.format == Format::Pdf {
                    progress(index + 1, total, "正在逐章写入和校验");
                }
                Ok(rendered)
            },
        )?;
        progress(total, total, "导出完成");
        Ok(Receipt {
            job_id: self.job_id.to_owned(),
            path: published.path,
            recovery_path: published.recovery_path,
            count: names.len(),
            bytes,
            source_hash,
            verbatim,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn verbatim_options() -> Options {
        serde_json::from_value(serde_json::json!({
            "format":"txt", "split":false, "includeWork":false, "includeChapter":false,
            "separation":"verbatim", "indent":false, "lineEnding":"original", "bom":false,
            "fileStem":"合成稿"
        }))
        .unwrap()
    }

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

    #[test]
    fn duplicate_titles_devices_and_emoji_are_distinct_components() {
        let title = "🛶".repeat(110);
        let sections = ["NUL.txt", "A/B", "A\\B", "A/B", &title]
            .map(|title| Section { title, text: "" })
            .to_vec();
        let book = Manuscript {
            title: "../CON",
            chapters: sections,
        };
        let mut o = options();
        o.split = true;
        let (group, names) = filenames(&book, &o);
        assert_eq!(group.as_deref(), Some("_CON"));
        assert_eq!(names[0], "001-_NUL.txt.txt");
        assert_eq!(names[1], "002-A_B.txt");
        assert_eq!(names[2], "003-A_B.txt");
        assert_eq!(names[3], "004-A_B.txt");
        assert!(names[4].encode_utf16().count() <= 240);
        assert!(names.iter().all(|p| !p.contains(['\\', '/'])));
    }

    #[test]
    fn excerpt_bounds_unicode_without_overwriting_source_line_endings() {
        let s = "👩🏽‍💻\r\n行\n\n".repeat(1200);
        let book = Manuscript {
            title: "文",
            chapters: vec![Section {
                title: "章",
                text: &s,
            }],
        };
        let (value, cut) = sample(&book, &options()).unwrap();
        assert!(cut && s.starts_with(&value));
        assert_eq!(value.chars().count(), 4096);
    }
}
