//! Remove shareable metadata while keeping the verified raster encoding and presentation.
use super::{gif_palette, sub_blocks};

const INVALID: &str = "ASSET_PREVIEW_UNSUPPORTED";
const ORIENTATION: &str = "BOARD_HANDOFF_IMAGE_ORIENTATION";
const PROFILE: &str = "BOARD_HANDOFF_IMAGE_PROFILE";
type Raster = Result<Vec<u8>, &'static str>;

pub(in crate::asset_library) fn pixels(mime: &str, bytes: &[u8]) -> Raster {
    match mime {
        "image/png" => png(bytes),
        "image/jpeg" => jpeg(bytes),
        "image/webp" => webp(bytes),
        "image/gif" => gif(bytes),
        _ => Err(INVALID),
    }
}

fn orientation(exif: &[u8]) -> Result<(), &'static str> {
    let tiff = exif.strip_prefix(b"Exif\0\0").unwrap_or(exif);
    let little = match tiff.get(..4) {
        Some(b"II*\0") => true,
        Some(b"MM\0*") => false,
        _ => return Err(ORIENTATION),
    };
    let u16_at = |offset: usize| {
        let bytes = tiff.get(offset..offset.checked_add(2)?)?.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    };
    let u32_at = |offset: usize| {
        let bytes = tiff.get(offset..offset.checked_add(4)?)?.try_into().ok()?;
        Some(if little {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    };
    let start = u32_at(4).filter(|&start| start >= 8).ok_or(ORIENTATION)? as usize;
    let count = usize::from(u16_at(start).ok_or(ORIENTATION)?);
    let first = start.checked_add(2).ok_or(ORIENTATION)?;
    let end = first.checked_add(count * 12).ok_or(ORIENTATION)?;
    tiff.get(first..end).ok_or(ORIENTATION)?;
    for offset in (first..end).step_by(12) {
        if u16_at(offset) == Some(0x0112)
            && (u16_at(offset + 2) != Some(3)
                || u32_at(offset + 4) != Some(1)
                || u16_at(offset + 8) != Some(1))
        {
            return Err(ORIENTATION);
        }
    }
    Ok(())
}

fn xmp(bytes: &[u8]) -> Result<(), &'static str> {
    if bytes
        .windows(b"Orientation".len())
        .any(|part| part == b"Orientation")
    {
        Err(ORIENTATION)
    } else {
        Ok(())
    }
}

fn png(bytes: &[u8]) -> Raster {
    let mut image = bytes.get(..8).ok_or(INVALID)?.to_vec();
    let mut offset = 8;
    loop {
        let head = bytes.get(offset..offset + 8).ok_or(INVALID)?;
        let len = u32::from_be_bytes(head[..4].try_into().map_err(|_| INVALID)?) as usize;
        let end = (offset + 12).checked_add(len).ok_or(INVALID)?;
        let chunk = bytes.get(offset..end).ok_or(INVALID)?;
        let tag = &head[4..];
        match tag {
            b"iCCP" => return Err(PROFILE),
            b"eXIf" => orientation(&chunk[8..end - offset - 4])?,
            b"iTXt" if chunk[8..].starts_with(b"XML:com.adobe.xmp\0") => return Err(ORIENTATION),
            b"IHDR" | b"PLTE" | b"IDAT" | b"IEND" | b"tRNS" | b"gAMA" | b"cHRM" | b"sRGB"
            | b"sBIT" | b"bKGD" | b"pHYs" | b"cICP" => image.extend_from_slice(chunk),
            _ if !tag[0].is_ascii_lowercase() => return Err(INVALID),
            _ => {}
        }
        if tag == b"IEND" {
            return if end == bytes.len() {
                Ok(image)
            } else {
                Err(INVALID)
            };
        }
        offset = end;
    }
}

fn jpeg(bytes: &[u8]) -> Raster {
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return Err(INVALID);
    }
    let mut image = bytes[..2].to_vec();
    let mut offset = 2;
    loop {
        if bytes.get(offset) != Some(&0xff) {
            return Err(INVALID);
        }
        let start = offset;
        let (tag, data) = jpeg_marker(bytes, offset).ok_or(INVALID)?;
        if tag == 0xd9 {
            image.extend_from_slice(bytes.get(start..data).ok_or(INVALID)?);
            return if data == bytes.len() {
                Ok(image)
            } else {
                Err(INVALID)
            };
        }
        let len = u16::from_be_bytes(
            bytes
                .get(data..data + 2)
                .ok_or(INVALID)?
                .try_into()
                .map_err(|_| INVALID)?,
        ) as usize;
        if len < 2 {
            return Err(INVALID);
        }
        offset = data + len;
        let segment = bytes.get(start..offset).ok_or(INVALID)?;
        let payload = &bytes[data + 2..offset];
        match tag {
            0xe1 if payload.starts_with(b"Exif\0\0") => orientation(payload)?,
            0xe1 if payload.starts_with(b"http://ns.adobe.com/xap/1.0/\0") => xmp(payload)?,
            0xe1 if payload.starts_with(b"http://ns.adobe.com/xmp/extension/\0") => {
                return Err(ORIENTATION);
            }
            0xe2 if payload.starts_with(b"ICC_PROFILE\0") => return Err(PROFILE),
            0xee if len == 14 && payload.starts_with(b"Adobe") => image.extend_from_slice(segment),
            0xe0..=0xef | 0xfe => {}
            _ => image.extend_from_slice(segment),
        }
        if tag == 0xda {
            let scan = offset;
            loop {
                offset += bytes
                    .get(offset..)
                    .ok_or(INVALID)?
                    .iter()
                    .position(|byte| *byte == 0xff)
                    .ok_or(INVALID)?;
                let (next_tag, next_offset) = jpeg_marker(bytes, offset).ok_or(INVALID)?;
                if matches!(next_tag, 0 | 0xd0..=0xd7) {
                    offset = next_offset;
                } else {
                    break;
                }
            }
            image.extend_from_slice(bytes.get(scan..offset).ok_or(INVALID)?);
        }
    }
}

fn jpeg_marker(bytes: &[u8], offset: usize) -> Option<(u8, usize)> {
    let following = bytes.get(offset..)?.iter().position(|byte| *byte != 0xff)? + offset;
    Some((*bytes.get(following)?, following + 1))
}

fn webp(bytes: &[u8]) -> Raster {
    let mut image = bytes.get(..12).ok_or(INVALID)?.to_vec();
    let mut offset = 12;
    while offset < bytes.len() {
        let head = bytes.get(offset..offset + 8).ok_or(INVALID)?;
        let count = u32::from_le_bytes(head[4..].try_into().map_err(|_| INVALID)?) as usize;
        let end = (offset + 8)
            .checked_add(count)
            .and_then(|end| end.checked_add(count % 2))
            .ok_or(INVALID)?;
        let chunk = bytes.get(offset..end).ok_or(INVALID)?;
        match &head[..4] {
            b"VP8 " | b"VP8L" | b"ALPH" => image.extend_from_slice(chunk),
            b"VP8X" if count == 10 => {
                if chunk[8] & 0x20 != 0 {
                    return Err(PROFILE);
                }
                let flags = image.len() + 8;
                image.extend_from_slice(chunk);
                image[flags] &= !0x0c;
            }
            b"ICCP" => return Err(PROFILE),
            b"EXIF" => orientation(&chunk[8..8 + count])?,
            b"XMP " => xmp(&chunk[8..8 + count])?,
            b"VP8X" | b"ANIM" | b"ANMF" => return Err(INVALID),
            _ => {}
        }
        offset = end;
    }
    let count = u32::try_from(image.len() - 8).map_err(|_| INVALID)?;
    image[4..8].copy_from_slice(&count.to_le_bytes());
    Ok(image)
}

fn gif(bytes: &[u8]) -> Raster {
    let mut offset = 13 + gif_palette(*bytes.get(10).ok_or(INVALID)?);
    let mut image = bytes.get(..offset).ok_or(INVALID)?.to_vec();
    loop {
        let start = offset;
        match *bytes.get(offset).ok_or(INVALID)? {
            0x3b => {
                image.push(0x3b);
                return if offset + 1 == bytes.len() {
                    Ok(image)
                } else {
                    Err(INVALID)
                };
            }
            0x21 => {
                let kind = *bytes.get(offset + 1).ok_or(INVALID)?;
                offset = sub_blocks(bytes, offset + 2).ok_or(INVALID)?;
                let extension = bytes.get(start..offset).ok_or(INVALID)?;
                if kind == 0xff && extension.get(3..14) == Some(b"ICCRGBG1012") {
                    return Err(PROFILE);
                }
                if kind == 0x01 {
                    return Err(INVALID);
                }
                if kind == 0xf9 {
                    if offset - start != 8 {
                        return Err(INVALID);
                    }
                    image.extend_from_slice(extension);
                }
            }
            0x2c => {
                offset = sub_blocks(
                    bytes,
                    offset + 11 + gif_palette(*bytes.get(offset + 9).ok_or(INVALID)?),
                )
                .ok_or(INVALID)?;
                image.extend_from_slice(bytes.get(start..offset).ok_or(INVALID)?);
            }
            _ => return Err(INVALID),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = include_bytes!("../../../../tests/fixtures/shoreline-1.png");

    fn add_png_chunk(tag: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut chunk = Vec::from(tag.as_slice());
        chunk.extend_from_slice(payload);
        let crc = crc32fast::hash(&chunk);
        let mut input = PNG[..33].to_vec();
        input.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        input.extend_from_slice(&chunk);
        input.extend_from_slice(&crc.to_be_bytes());
        input.extend_from_slice(&PNG[33..]);
        input
    }

    #[test]
    fn strips_png_text_and_preserves_verified_pixels() {
        let input = add_png_chunk(b"tEXt", b"Software\0C:\\synthetic\\private");
        let expected = pixels("image/png", PNG).unwrap();
        assert_eq!(pixels("image/png", &input).unwrap(), expected);
        assert!(super::super::static_image("image/png", &expected));
    }

    #[test]
    fn holds_non_default_orientation_and_embedded_color_profiles() {
        let mut exif = *b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        assert_eq!(
            pixels("image/png", &add_png_chunk(b"eXIf", &exif)),
            Err(ORIENTATION)
        );
        exif[18] = 1;
        assert!(pixels("image/png", &add_png_chunk(b"eXIf", &exif)).is_ok());
        assert_eq!(
            pixels("image/png", &add_png_chunk(b"iCCP", b"synthetic-color\0")),
            Err(PROFILE)
        );
    }
}
