//! Bounded preview for a small local media subset. These bytes go only to a
//! browser media decoder. The library continues to register other formats.
use super::{CHANGED, PREVIEW_INVALID, Physical, media, require, storage};
use crate::save;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

pub(crate) const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_MILLISECONDS: f64 = 300_000.0;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub project_id: String,
    pub(super) asset_id: String,
    pub(super) version_id: String,
    pub(super) library_revision: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Preview {
    project_id: String,
    asset_id: String,
    version_id: String,
    library_revision: i64,
    mime_type: String,
    sha256: String,
    duration_ms: u32,
    width: Option<u32>,
    height: Option<u32>,
    bytes_base64: String,
}

#[derive(Debug, PartialEq, Eq)]
struct Details {
    duration: u32,
    dimensions: Option<(u32, u32)>,
}

fn milliseconds(value: f64) -> Option<u32> {
    (value.is_finite() && (1.0..=MAX_MILLISECONDS).contains(&value)).then_some(value.ceil() as u32)
}

fn wav(bytes: &[u8]) -> Option<Details> {
    fn read_u16(bytes: &[u8]) -> Option<u16> {
        Some(u16::from_le_bytes(bytes.try_into().ok()?))
    }
    fn read_u32(bytes: &[u8]) -> Option<u32> {
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    }
    if bytes.get(..4)? != b"RIFF"
        || bytes.get(8..12)? != b"WAVE"
        || usize::try_from(read_u32(bytes.get(4..8)?)?)
            .ok()?
            .checked_add(8)?
            != bytes.len()
    {
        return None;
    }
    let mut chunks = bytes.get(12..)?;
    let mut format = None;
    let mut data = None;
    for _ in 0..32 {
        if chunks.is_empty() {
            break;
        }
        let (header, payload) = chunks.split_at_checked(8)?;
        let length = usize::try_from(read_u32(header.get(4..8)?)?).ok()?;
        let (body, rest) = payload.split_at_checked(length)?;
        chunks = rest.get(length % 2..)?;
        match header.get(..4)? {
            b"fmt " if format.is_none() && data.is_none() => {
                if !matches!(body.len(), 16 | 18)
                    || body
                        .get(16..)
                        .is_some_and(|extra| !extra.is_empty() && extra != [0, 0])
                    || read_u16(body.get(..2)?)? != 1
                    || read_u16(body.get(14..16)?)? != 16
                {
                    return None;
                }
                let channels = u32::from(read_u16(body.get(2..4)?)?);
                let samples = read_u32(body.get(4..8)?)?;
                let rate = read_u32(body.get(8..12)?)?;
                let frame = u32::from(read_u16(body.get(12..14)?)?);
                if !(1..=2).contains(&channels)
                    || !(8_000..=96_000).contains(&samples)
                    || frame != channels * 2
                    || rate != frame * samples
                {
                    return None;
                }
                format = Some((rate, frame));
            }
            b"data" if data.is_none() && format.is_some() => {
                data = Some(u32::try_from(length).ok()?)
            }
            b"LIST" if body.starts_with(b"INFO") && length <= 64 * 1024 => {}
            b"JUNK" | b"PAD " | b"bext" | b"fact" if length <= 64 * 1024 => {}
            _ => return None,
        }
    }
    let (rate, frame) = format?;
    let data = data?;
    if !chunks.is_empty() || !data.is_multiple_of(frame) {
        return None;
    }
    Some(Details {
        duration: milliseconds(f64::from(data) * 1000.0 / f64::from(rate))?,
        dimensions: None,
    })
}

fn integer(bytes: &[u8]) -> Option<u64> {
    if !(1..=8).contains(&bytes.len()) {
        return None;
    }
    Some(
        bytes
            .iter()
            .fold(0, |value, byte| (value << 8) | u64::from(*byte)),
    )
}

fn float(bytes: &[u8]) -> Option<f64> {
    match bytes.len() {
        4 => Some(f64::from(f32::from_be_bytes(bytes.try_into().ok()?))),
        8 => Some(f64::from_be_bytes(bytes.try_into().ok()?)),
        _ => None,
    }
}

fn variable(input: &mut &[u8], id: bool) -> Option<(u64, bool)> {
    let first = *input.first()?;
    let width = usize::try_from(first.leading_zeros())
        .ok()?
        .checked_add(1)?;
    if width > if id { 4 } else { 8 } {
        return None;
    }
    let (bytes, rest) = input.split_at_checked(width)?;
    *input = rest;
    let marker = 1u64 << (7 * width);
    let encoded = integer(bytes)?;
    let value = encoded & (marker - 1);
    let unknown = value == marker - 1;
    if id {
        // Element IDs retain their marker and reserve all-ones values.
        (!unknown && value != 0).then_some((encoded, false))
    } else {
        Some((value, unknown))
    }
}

fn element<'a>(input: &mut &'a [u8], segment: bool) -> Option<(u64, &'a [u8])> {
    let (id, _) = variable(input, true)?;
    let (value, unknown) = variable(input, false)?;
    let size = if unknown {
        if !segment || id != 0x1853_8067 {
            return None;
        }
        input.len()
    } else {
        usize::try_from(value).ok()?
    };
    let (element, remaining) = input.split_at_checked(size)?;
    *input = remaining;
    Some((id, element))
}

fn each(
    mut input: &[u8],
    max: usize,
    mut visit: impl FnMut(u64, &[u8]) -> Option<()>,
) -> Option<()> {
    for _ in 0..max {
        if input.is_empty() {
            return Some(());
        }
        let (id, data) = element(&mut input, false)?;
        visit(id, data)?;
    }
    input.is_empty().then_some(())
}

fn header(data: &[u8]) -> Option<()> {
    let mut webm = false;
    each(data, 16, |id, bytes| {
        match id {
            0x4282 if !webm && bytes == b"webm" => webm = true,
            0x4286 | 0x42f7 if integer(bytes)? == 1 => {}
            0x42f2 if (1..=4).contains(&integer(bytes)?) => {}
            0x42f3 if (1..=8).contains(&integer(bytes)?) => {}
            0x4287 | 0x4285 if (1..=4).contains(&integer(bytes)?) => {}
            _ => return None,
        }
        Some(())
    })?;
    webm.then_some(())
}

fn dimensions(data: &[u8]) -> Option<(u32, u32)> {
    let mut width = None;
    let mut height = None;
    each(data, 48, |id, bytes| {
        match id {
            0xb0 if width.is_none() => width = Some(u32::try_from(integer(bytes)?).ok()?),
            0xba if height.is_none() => height = Some(u32::try_from(integer(bytes)?).ok()?),
            0x54b0 | 0x54ba | 0x54b2 | 0x54b3 | 0x53b8 | 0x9a | 0x9d | 0x55b0 | 0x55b9 | 0x55ba
            | 0x55bb | 0xec | 0xbf
                if bytes.len() <= 256 => {}
            _ => return None,
        }
        Some(())
    })?;
    let (width, height) = (width?, height?);
    ((1..=1920).contains(&width) && (1..=1080).contains(&height)).then_some((width, height))
}

fn audio(data: &[u8]) -> Option<()> {
    let mut channels = None;
    let mut rate = None;
    each(data, 16, |id, bytes| {
        match id {
            0x9f if channels.is_none() => channels = Some(integer(bytes)?),
            0xb5 if rate.is_none() => rate = Some(float(bytes)?),
            0x78b5 if (8000.0..=96000.0).contains(&float(bytes)?) => {}
            0x6264 | 0xec | 0xbf if bytes.len() <= 16 => {}
            _ => return None,
        }
        Some(())
    })?;
    ((1..=2).contains(&channels.unwrap_or(1)) && (8000.0..=96000.0).contains(&rate?)).then_some(())
}

fn tracks(data: &[u8]) -> Option<(u32, u32)> {
    let mut video_track = None;
    let mut audio_track = false;
    each(data, 4, |id, row| {
        if matches!(id, 0xec | 0xbf) {
            return Some(());
        }
        if id != 0xae {
            return None;
        }
        let (mut kind, mut codec, mut picture, mut sound) = (None, None, None, false);
        each(row, 64, |field, bytes| {
            match field {
                0x83 if kind.is_none() => kind = Some(integer(bytes)?),
                0x86 if codec.is_none() => {
                    codec = Some(match bytes {
                        b"V_VP8" | b"V_VP9" => 1,
                        b"A_OPUS" | b"A_VORBIS" => 2,
                        _ => return None,
                    });
                }
                0xe0 if picture.is_none() => picture = Some(dimensions(bytes)?),
                0xe1 if !sound => {
                    audio(bytes)?;
                    sound = true;
                }
                0xd7 | 0x73c5 | 0x9c | 0x88 | 0xb9 | 0x55aa | 0x55ab | 0x55ac | 0x55ad | 0x55ae
                | 0x55af | 0x23e383 | 0x23314f | 0x56aa | 0x56bb | 0xec | 0xbf
                    if bytes.len() <= 16 => {}
                0x22b59c | 0x22b59d | 0x536e if bytes.len() <= 256 => {}
                0x63a2 if bytes.len() <= 64 * 1024 => {}
                _ => return None,
            }
            Some(())
        })?;
        match (kind?, codec?, picture, sound) {
            (1, 1, Some(size), false) if video_track.is_none() => video_track = Some(size),
            (2, 2, None, true) if !audio_track => audio_track = true,
            _ => return None,
        }
        Some(())
    })?;
    video_track
}

fn info(data: &[u8]) -> Option<u32> {
    let mut scale = None;
    let mut duration = None;
    each(data, 24, |id, bytes| {
        match id {
            0x2ad7b1 if scale.is_none() => {
                let factor = integer(bytes)?;
                if !(1..=10_000_000).contains(&factor) {
                    return None;
                }
                scale = Some(factor);
            }
            0x4489 if duration.is_none() => duration = Some(float(bytes)?),
            0x4d80 | 0x5741 | 0x73a4 | 0x4461 | 0x7ba9 | 0xec | 0xbf if bytes.len() <= 1024 => {}
            _ => return None,
        }
        Some(())
    })?;
    milliseconds(duration? * scale.unwrap_or(1_000_000) as f64 / 1_000_000.0)
}

fn webm(mut bytes: &[u8]) -> Option<Details> {
    let (header_id, header_data) = element(&mut bytes, false)?;
    if header_id != 0x1a45_dfa3 || header_data.len() > 1024 {
        return None;
    }
    header(header_data)?;
    let (segment, sequence) = element(&mut bytes, true)?;
    if segment != 0x1853_8067 || !bytes.is_empty() {
        return None;
    }
    let (mut duration, mut size, mut cluster) = (None, None, false);
    each(sequence, 8192, |id, data| {
        match id {
            0x1549_a966 if duration.is_none() && data.len() <= 16 * 1024 => {
                duration = Some(info(data)?)
            }
            0x1654_ae6b if size.is_none() && data.len() <= 192 * 1024 => size = Some(tracks(data)?),
            0x1f43_b675 if !data.is_empty() => cluster = true,
            0x114d_9b74 | 0x1c53_bb6b | 0x1254_c367 | 0xec | 0xbf if data.len() <= 256 * 1024 => {}
            _ => return None,
        }
        Some(())
    })?;
    cluster.then_some(Details {
        duration: duration?,
        dimensions: Some(size?),
    })
}

pub(super) fn preview(
    db: &Connection,
    active_project: &str,
    request: &Request,
    read: impl FnOnce(&Physical) -> Result<Vec<u8>, String>,
) -> Result<Preview, String> {
    require(active_project == request.project_id, super::SCOPE)?;
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    require(
        storage::revision(&tx, active_project)? == request.library_revision,
        "REVISION_CONFLICT",
    )?;
    let (version_id, file) = storage::resolve(
        &tx,
        active_project,
        &request.asset_id,
        Some(&request.version_id),
    )?;
    let audio = file.kind == "audio" && file.mime == "audio/wav";
    let video = file.kind == "video" && file.mime == "video/webm";
    require(
        (audio || video) && (1..=MAX_BYTES as i64).contains(&file.size),
        PREVIEW_INVALID,
    )?;
    let bytes = read(&file)?;
    require(
        bytes.len() as i64 == file.size && media::identify(&bytes).mime == file.mime,
        CHANGED,
    )?;
    let details = (if audio { wav(&bytes) } else { webm(&bytes) }).ok_or(PREVIEW_INVALID)?;
    let (width, height) = details.dimensions.unzip();
    tx.commit().map_err(save::sql_error)?;
    Ok(Preview {
        project_id: active_project.into(),
        asset_id: request.asset_id.clone(),
        version_id,
        library_revision: request.library_revision,
        mime_type: file.mime,
        sha256: file.sha256,
        duration_ms: details.duration,
        width,
        height,
        bytes_base64: media::encode(&bytes),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strictly_accepts_synthetic_pcm_and_webm_with_denormalized_input_bounds() {
        let audio = include_bytes!("../../../tests/fixtures/media-sound-1.wav");
        let video = include_bytes!("../../../tests/fixtures/media-motion.webm");
        assert_eq!(
            wav(audio),
            Some(Details {
                duration: 2000,
                dimensions: None
            })
        );
        let playback = webm(video).unwrap();
        assert!((2000..=2020).contains(&playback.duration));
        assert_eq!(playback.dimensions, Some((80, 60)));
        let mut tampered = audio.to_vec();
        tampered[20] = 3;
        assert_eq!(wav(&tampered), None);
        assert_eq!(wav(&audio[..audio.len() - 1]), None);
        let mut tampered = video.to_vec();
        let offset = tampered
            .windows(4)
            .position(|slice| slice == b"webm")
            .unwrap();
        tampered[offset..offset + 4].copy_from_slice(b"mkv ");
        assert_eq!(webm(&tampered), None);
        assert_eq!(webm(&video[..video.len() - 1]), None);
    }
}
