pub(super) const MAX_PREVIEW: usize = 8 * 1024 * 1024;
pub(super) const PREFIX_LIMIT: usize = 128 * 1024;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) struct Media {
    pub kind: &'static str,
    pub mime: &'static str,
    pub extension: &'static str,
}

pub(super) fn identify(bytes: &[u8]) -> Media {
    let (kind, mime, extension) = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        ("image", "image/png", "png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        ("image", "image/jpeg", "jpg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        ("image", "image/gif", "gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        ("image", "image/webp", "webp")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") {
        ("audio", "audio/wav", "wav")
    } else if bytes.starts_with(b"ID3")
        || bytes
            .get(..2)
            .is_some_and(|b| b[0] == 0xff && b[1] & 0xe6 == 0xe2)
    {
        ("audio", "audio/mpeg", "mp3")
    } else if bytes.starts_with(b"fLaC") {
        ("audio", "audio/flac", "flac")
    } else if bytes.starts_with(b"OggS")
        && bytes.windows(8).take(256).any(|part| part == b"OpusHead")
    {
        ("audio", "audio/ogg", "ogg")
    } else if bytes.get(4..8) == Some(b"ftyp") {
        if bytes.get(8..12) == Some(b"M4A ") {
            ("audio", "audio/mp4", "m4a")
        } else {
            ("video", "video/mp4", "mp4")
        }
    } else if bytes.starts_with(b"\x1a\x45\xdf\xa3")
        && bytes.windows(4).take(4096).any(|part| part == b"webm")
    {
        ("video", "video/webm", "webm")
    } else {
        ("attachment", "application/octet-stream", "bin")
    };
    Media {
        kind,
        mime,
        extension,
    }
}

pub(super) fn dimensions(mime: &str, bytes: &[u8]) -> Option<(u32, u32)> {
    let (width, height) = match mime {
        "image/png" if bytes.get(12..16) == Some(b"IHDR") => (
            u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?),
            u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?),
        ),
        "image/gif" => (
            u32::from(u16::from_le_bytes(bytes.get(6..8)?.try_into().ok()?)),
            u32::from(u16::from_le_bytes(bytes.get(8..10)?.try_into().ok()?)),
        ),
        "image/jpeg" => jpeg_dimensions(bytes)?,
        "image/webp" => webp_dimensions(bytes)?,
        _ => return None,
    };
    (width > 0 && height > 0 && width <= 8192 && height <= 8192 && width * height <= 24_000_000)
        .then_some((width, height))
}

fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut offset = 2usize;
    while bytes.get(offset) == Some(&0xff) {
        while bytes.get(offset) == Some(&0xff) {
            offset += 1;
        }
        let kind = *bytes.get(offset)?;
        offset += 1;
        if matches!(kind, 0xd9 | 0xda | 0x00) {
            return None;
        }
        if matches!(kind, 0xd0..=0xd8 | 0x01) {
            continue;
        }
        let length = usize::from(u16::from_be_bytes(
            bytes.get(offset..offset + 2)?.try_into().ok()?,
        ));
        if length < 2 {
            return None;
        }
        if matches!(kind,0xc0..=0xc3|0xc5..=0xc7|0xc9..=0xcb|0xcd..=0xcf) {
            if length < 8 {
                return None;
            }
            let height = u16::from_be_bytes(bytes.get(offset + 3..offset + 5)?.try_into().ok()?);
            let width = u16::from_be_bytes(bytes.get(offset + 5..offset + 7)?.try_into().ok()?);
            return Some((u32::from(width), u32::from(height)));
        }
        offset = offset.checked_add(length)?;
    }
    None
}

fn webp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    match bytes.get(12..16)? {
        b"VP8X" => {
            let read = |offset| {
                let b = bytes.get(offset..offset + 3)?;
                Some(1 + u32::from_le_bytes([b[0], b[1], b[2], 0]))
            };
            Some((read(24)?, read(27)?))
        }
        b"VP8L" if bytes.get(20) == Some(&0x2f) => {
            let value = u32::from_le_bytes(bytes.get(21..25)?.try_into().ok()?);
            Some(((value & 0x3fff) + 1, ((value >> 14) & 0x3fff) + 1))
        }
        b"VP8 " if bytes.get(23..26) == Some(&[0x9d, 0x01, 0x2a]) => {
            let width = u16::from_le_bytes(bytes.get(26..28)?.try_into().ok()?) & 0x3fff;
            let height = u16::from_le_bytes(bytes.get(28..30)?.try_into().ok()?) & 0x3fff;
            Some((u32::from(width), u32::from(height)))
        }
        _ => None,
    }
}

pub(super) fn encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let a = chunk[0];
        let b = chunk.get(1).copied().unwrap_or_default();
        let c = chunk.get(2).copied().unwrap_or_default();
        encoded.push(char::from(ALPHABET[(a >> 2) as usize]));
        encoded.push(char::from(ALPHABET[(((a & 3) << 4) | (b >> 4)) as usize]));
        encoded.push(if chunk.len() > 1 {
            char::from(ALPHABET[(((b & 15) << 2) | (c >> 6)) as usize])
        } else {
            '='
        });
        encoded.push(if chunk.len() > 2 {
            char::from(ALPHABET[(c & 63) as usize])
        } else {
            '='
        });
    }
    encoded
}
