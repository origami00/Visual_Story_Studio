//! No path is reopened here. Only a file handle retained by full preservation
//! verification can supply bytes for the explicitly selected asset version.
use super::{AtomicBool, Digest, Sha256, VerifiedBundle, cancelled};
use crate::{
    asset_library,
    recovery_read::media::{FileRecord, Image},
};
use std::io::{Read, Seek, SeekFrom};

pub(super) const MISSING: &str = "RECOVERY_MEDIA_MISSING";
pub(super) const MISMATCH: &str = "RECOVERY_MEDIA_MISMATCH";
const UNSUPPORTED: &str = "RECOVERY_MEDIA_UNSUPPORTED";

impl VerifiedBundle {
    pub(crate) fn media_image(
        &self,
        selected: FileRecord,
        flag: &AtomicBool,
    ) -> Result<Image, String> {
        let FileRecord { entry, relative } = selected;
        if !entry.can_preview {
            return Err(UNSUPPORTED.into());
        }
        cancelled(flag)?;
        let pos = self
            .inventory
            .files
            .binary_search_by(|(path, _)| path.cmp(&relative))
            .map_err(|_| MISSING)?;
        let mut file = &self.inventory.files[pos].1;
        file.seek(SeekFrom::Start(0)).map_err(|_| MISMATCH)?;
        let mut input = file.take(entry.size + 1);
        let mut buffer = [0; 65_536];
        let mut bytes = Vec::with_capacity(entry.size as usize);
        loop {
            cancelled(flag)?;
            let count = input.read(&mut buffer).map_err(|_| MISMATCH)?;
            if count == 0 {
                break;
            }
            bytes.extend_from_slice(&buffer[..count]);
        }
        if bytes.len() as u64 != entry.size
            || format!("{:x}", Sha256::digest(&bytes)) != entry.sha256
        {
            return Err(MISMATCH.into());
        }
        let (width, height, bytes_base64) =
            asset_library::static_raster_payload(&entry.mime_type, &bytes)
                .map_err(|_| UNSUPPORTED)?;
        Ok(Image {
            target: entry.target,
            sha256: entry.sha256,
            mime_type: entry.mime_type,
            width,
            height,
            bytes_base64,
        })
    }
}
