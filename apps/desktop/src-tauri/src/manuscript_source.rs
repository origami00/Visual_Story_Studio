//! A one-use snapshot of an author-selected plain text file. The original
//! path and handles stay on the native side. No transcoding or normalization
//! is applied to valid UTF-8 other than removal of one leading signature.
use serde::Serialize;
use std::{
    fs,
    io::{ErrorKind, Read},
    path::Path,
};

const LIMIT: usize = 8 * 1024 * 1024;
const FORMAT: &str = "请选择扩展名为 .txt、.md 或 .markdown 的本地稿件。";
const ENCODING: &str =
    "无法完整解码稿件。请在文本编辑器中将原件另存为 UTF-8 或带 BOM 的 UTF-16 后重试。";
const BINARY: &str = "稿件含有空字符、控制字符或无效文本。请检查文件内容并另存为 UTF-8 纯文本。";
const SIZE: &str = "文件或解码后的正文超过 8 MiB。请将稿件分成较小的文件后重试。";
pub(crate) const UNAVAILABLE: &str =
    "无法完整读取稿件。请确认文件仍在原位、没有被其他程序写入且有读取权限，再重新选择。";
const PROTECTED: &str = "请先把稿件另存到项目、备份和应用数据目录以外的普通文件夹，再重新选择。";

// The caller pins the source directory before these checks. Check markers
// only by metadata, without opening any project or reading any backup.
pub(crate) fn check_directory(directory: &Path, profile: &Path) -> Result<(), String> {
    let source = directory.canonicalize().map_err(|_| UNAVAILABLE)?;
    let app = profile
        .ancestors()
        .find(|p| {
            p.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(crate::APP_ID))
        })
        .unwrap_or(profile)
        .canonicalize()
        .map_err(|_| UNAVAILABLE)?;
    for folder in source.ancestors() {
        if folder.as_os_str().eq_ignore_ascii_case(app.as_os_str()) {
            return Err(PROTECTED.into());
        }
        for marker in ["project.vss-dev.json", "project.vss.json", "backup.json"] {
            match fs::symlink_metadata(folder.join(marker)) {
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                _ => return Err(PROTECTED.into()),
            }
        }
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Source {
    file_name: String,
    encoding: &'static str,
    bytes: usize,
    text: String,
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Result<String, String> {
    let (pairs, tail) = bytes.as_chunks::<2>();
    if !tail.is_empty() {
        return Err(ENCODING.into());
    }
    let mut text = String::with_capacity(bytes.len());
    for decoded in char::decode_utf16(pairs.iter().copied().map(unit)) {
        let ch = decoded.map_err(|_| ENCODING)?;
        if text.len() + ch.len_utf8() > LIMIT {
            return Err(SIZE.into());
        }
        text.push(ch);
    }
    Ok(text)
}

fn decode(bytes: Vec<u8>) -> Result<(&'static str, String), String> {
    let (encoding, text) = match bytes.as_slice() {
        // UTF-32 LE starts with the same two bytes as UTF-16 LE.
        [0xff, 0xfe, 0, 0, ..] | [0, 0, 0xfe, 0xff, ..] => return Err(ENCODING.into()),
        [0xff, 0xfe, rest @ ..] => ("UTF-16 LE", utf16(rest, u16::from_le_bytes)?),
        [0xfe, 0xff, rest @ ..] => ("UTF-16 BE", utf16(rest, u16::from_be_bytes)?),
        _ => {
            let mut text = String::from_utf8(bytes).map_err(|_| ENCODING)?;
            if text.starts_with('\u{feff}') {
                text.remove(0);
                ("UTF-8 BOM", text)
            } else {
                ("UTF-8", text)
            }
        }
    };
    if text.chars().any(|ch| {
        ch.is_control() && !matches!(ch, '\n' | '\r' | '\t')
            || matches!(ch, '\u{fffe}' | '\u{ffff}')
    }) {
        return Err(BINARY.into());
    }
    Ok((encoding, text))
}

pub(crate) fn read(path: &Path, length: u64, input: impl Read) -> Result<Source, String> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(FORMAT)?;
    let (stem, ext) = file_name.rsplit_once('.').ok_or(FORMAT)?;
    if stem.trim().is_empty()
        || file_name
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
        || !matches!(ext.to_ascii_lowercase().as_str(), "txt" | "md" | "markdown")
    {
        return Err(FORMAT.into());
    }
    if length > LIMIT as u64 {
        return Err(SIZE.into());
    }
    // Bound even a growing input. A short read must never look like a
    // successful import of just the first part of the author's manuscript.
    let mut bytes = Vec::with_capacity(length as usize + 1);
    input
        .take(length + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| UNAVAILABLE)?;
    if bytes.len() != length as usize {
        return Err(UNAVAILABLE.into());
    }
    let (encoding, text) = decode(bytes)?;
    Ok(Source {
        file_name: file_name.into(),
        encoding,
        bytes: length as usize,
        text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_profiles_projects_and_backup_bundles_are_not_manuscript_folders() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join(crate::APP_ID);
        let profile = app.join("writer-v1/exercises/test/bindings");
        fs::create_dir_all(&profile).unwrap();
        let cache = app.join("webview/cache");
        fs::create_dir_all(&cache).unwrap();
        for private in [&app, &profile, &cache] {
            assert_eq!(
                check_directory(private, &profile).err().as_deref(),
                Some(PROTECTED)
            );
        }
        for marker in ["project.vss-dev.json", "project.vss.json", "backup.json"] {
            let bundle = root.path().join(format!("合成 {marker}"));
            let child = bundle.join("子目录/文稿");
            fs::create_dir_all(&child).unwrap();
            check_directory(&child, &profile).unwrap();
            fs::write(bundle.join(marker), b"invalid").unwrap();
            assert_eq!(
                check_directory(&child, &profile).err().as_deref(),
                Some(PROTECTED)
            );
        }
        check_directory(root.path(), &profile).unwrap();
    }

    fn parse(bytes: &[u8]) -> Result<Source, String> {
        read(Path::new("试稿.txt"), bytes.len() as u64, bytes)
    }

    #[test]
    fn snapshot_is_independent_of_later_changes_and_io_errors_do_not_echo_paths() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("故事.md");
        let original = "　开场\r\n第二行  ";
        fs::write(&path, original).unwrap();
        let file = fs::File::open(&path).unwrap();
        let source = read(&path, file.metadata().unwrap().len(), file).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        fs::write(&path, "改稿").unwrap();
        assert_eq!(source.text, original);

        struct Failed;
        impl Read for Failed {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("底层错误含有不应回传的路径"))
            }
        }
        assert_eq!(read(&path, 1, Failed).err().as_deref(), Some(UNAVAILABLE));
    }

    #[test]
    fn one_signature_is_removed_without_changing_paragraphs_or_unicode() {
        let body = " \t岸边\r\n\r𠮷 e\u{301}👩‍💻  \n\u{feff}\r";
        let bom = format!("\u{feff}{body}");
        for (name, label, bytes) in [
            ("试稿.TXT", "UTF-8", body.as_bytes().to_vec()),
            ("潮汐.Md", "UTF-8 BOM", bom.as_bytes().to_vec()),
            (
                "甲.markdown",
                "UTF-16 LE",
                bom.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            ),
            (
                "乙.mArKdOwN",
                "UTF-16 BE",
                bom.encode_utf16().flat_map(u16::to_be_bytes).collect(),
            ),
        ] {
            let path = Path::new("仅本机").join(name);
            let source = read(&path, bytes.len() as u64, bytes.as_slice()).unwrap();
            assert_eq!(
                serde_json::to_value(source).unwrap(),
                serde_json::json!({"fileName":name, "bytes":bytes.len(), "encoding":label, "text":body})
            );
        }
        assert_eq!(
            parse("\u{feff}\u{feff}前".as_bytes()).unwrap().text,
            "\u{feff}前"
        );
        for empty in [b"".as_slice(), b"\xef\xbb\xbf", b"\xff\xfe", b"\xfe\xff"] {
            assert!(parse(empty).unwrap().text.is_empty());
        }
    }

    #[test]
    fn rejects_malformed_and_binary_data_without_substitution_or_content_in_errors() {
        for bytes in [
            b"\xc0\x80".as_slice(),
            b"\xe6\xb5",
            b"\xef\xbb\xbf\xff",
            b"\xff\xfe\x01",
            b"\xfe\xff\x01",
            b"\xff\xfe\x00\xd8",
            b"\xfe\xff\xdc\x00",
            b"\xff\xfe\x00\xd8\x41\x00",
            b"\x00\x00\xfe\xff\x00\x00\x00\x41",
            b"\xff\xfe\x00\x00\x41\x00\x00\x00",
        ] {
            assert_eq!(parse(bytes).err().as_deref(), Some(ENCODING));
        }
        for bytes in [
            b"PK\x03\x04file".as_slice(),
            b"secret\0body",
            b"\x1b[1m",
            b"\xc2\x80",
            b"\xfe\xff\xff\xfe",
            b"\xef\xbf\xbf",
            b"\xff\xfe\x41\x00\x00\x00",
            b"\xfe\xff\x00\x01",
        ] {
            assert_eq!(parse(bytes).err().as_deref(), Some(BINARY));
        }
    }

    #[test]
    fn validates_names_and_metadata_before_reading_and_rejects_incomplete_snapshots() {
        let mut untouched = b"secret".as_slice();
        for name in [
            "a",
            ".md",
            "  .txt",
            "a.txt.lnk",
            "a.rtf",
            "a.md:stream.txt",
            "a\nb.md",
        ] {
            assert_eq!(
                read(Path::new(name), 6, &mut untouched).err().as_deref(),
                Some(FORMAT)
            );
        }
        let path = Path::new("试稿.md");
        assert_eq!(
            read(path, u64::MAX, &mut untouched).err().as_deref(),
            Some(SIZE)
        );
        assert_eq!(untouched, b"secret");
        for n in [0, 5, 7] {
            assert_eq!(read(path, n, untouched).err().as_deref(), Some(UNAVAILABLE));
        }
    }

    #[test]
    fn checks_input_and_utf8_bytes_at_the_exact_eight_mib_boundary() {
        assert_eq!(parse(&vec![b'x'; LIMIT]).unwrap().text.len(), LIMIT);
        assert_eq!(parse(&vec![b'x'; LIMIT + 1]).err().as_deref(), Some(SIZE));
        // Chinese UTF-16 code units expand from two bytes to three in UTF-8.
        let mut encoded = vec![0xff, 0xfe];
        encoded.extend(
            "文"
                .repeat(LIMIT / 3)
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
        encoded.extend([b'x', 0, b'y', 0]);
        assert_eq!(parse(&encoded).unwrap().text.len(), LIMIT);
        encoded.extend([b'z', 0]);
        assert_eq!(parse(&encoded).err().as_deref(), Some(SIZE));
    }
}
