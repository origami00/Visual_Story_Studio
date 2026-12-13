//! Synthetic, private fixtures for the stdin test adapter. The page can only
//! select these two generated PNGs. Neither paths nor file bytes are accepted.
use super::*;
#[cfg(not(windows))]
use sha2::{Digest, Sha256};
use std::path::Path;

type Fixture = (&'static str, &'static [u8]);
const IMAGES: [Fixture; 2] = [
    (
        "合成海岸.png",
        include_bytes!("../../../tests/fixtures/shoreline-1.png"),
    ),
    (
        "合成海岸.png",
        include_bytes!("../../../tests/fixtures/shoreline-2.png"),
    ),
];
const PLAYBACK: [Fixture; 4] = [
    (
        "合成水声.wav",
        include_bytes!("../../../tests/fixtures/media-sound-1.wav"),
    ),
    (
        "合成水声.wav",
        include_bytes!("../../../tests/fixtures/media-sound-2.wav"),
    ),
    (
        "合成动态.webm",
        include_bytes!("../../../tests/fixtures/media-motion.webm"),
    ),
    ("合成说明.txt", "合成天色记录。\n".as_bytes()),
];
const RESTORE: [Fixture; 4] = [IMAGES[0], IMAGES[1], IMAGES[1], IMAGES[0]];

pub(crate) struct Picker {
    files: &'static [Fixture],
    next: usize,
    selection: Option<(String, usize)>,
}

impl Default for Picker {
    fn default() -> Self {
        Self {
            files: &IMAGES,
            next: 0,
            selection: None,
        }
    }
}

impl Picker {
    pub(crate) fn playback() -> Self {
        Self {
            files: &PLAYBACK,
            next: 0,
            selection: None,
        }
    }

    pub(crate) fn for_restore() -> Self {
        Self {
            files: &RESTORE,
            ..Self::default()
        }
    }

    pub(crate) fn choose(&mut self) -> Result<Value, String> {
        let (name, bytes) = self.files.get(self.next).ok_or(INVALID)?;
        let token = ids::new_id()?;
        self.selection = Some((token.clone(), self.next));
        self.next += 1;
        Ok(json!({"token":token,"size":bytes.len(),"name":name}))
    }
    pub(crate) fn release(&mut self) {
        self.selection = None;
    }

    pub(crate) fn import(
        &self,
        db: &mut Connection,
        root: &Path,
        actor: &str,
        request: &ImportRequest,
    ) -> Result<Graph, String> {
        let (token, index) = self.selection.as_ref().ok_or(INVALID)?;
        require(token == &request.token, INVALID)?;
        let (name, bytes) = self.files[*index];
        #[cfg(windows)]
        {
            let source = tempfile::tempdir().unwrap();
            let name = source.path().join(name);
            std::fs::write(&name, bytes).unwrap();
            let guard = crate::folder::FolderGuard::open(root)?;
            import_selected(db, &guard, actor, request, &Selected::open(name)?)
        }
        #[cfg(not(windows))]
        {
            use std::io::Write;
            let media = media::identify(bytes);
            let dimensions = media::dimensions(media.mime, bytes);
            let input = Input {
                recovered: false,
                name: name.to_owned(),
                size: bytes.len() as u64,
                sha256: format!("{:x}", Sha256::digest(bytes)),
                media,
                dimensions,
            };
            import(db, actor, request, &input, |file, create| {
                if create {
                    require(
                        file.relative == format!("assets/vss-{}.{}", file.sha256, media.extension),
                        INVALID,
                    )?;
                    std::fs::create_dir_all(root.join("assets")).unwrap();
                    match std::fs::File::create_new(root.join(&file.relative)) {
                        Ok(mut out) => {
                            out.write_all(bytes).unwrap();
                            out.sync_all().unwrap();
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                        Err(_) => return Err(UNAVAILABLE.into()),
                    }
                }
                verify(root, file)
            })
        }
    }

    pub(crate) fn restore(
        &self,
        db: &mut Connection,
        root: &Path,
        actor: &str,
        request: &restore::Request,
    ) -> Result<Graph, String> {
        let (token, index) = self.selection.as_ref().ok_or(INVALID)?;
        require(token == &request.token, INVALID)?;
        #[cfg(windows)]
        {
            let (name, bytes) = self.files[*index];
            let source = tempfile::tempdir().unwrap();
            let name = source.path().join(name);
            std::fs::write(&name, bytes).unwrap();
            let guard = crate::folder::FolderGuard::open(root)?;
            restore::selected(db, &guard, actor, request, &Selected::open(name)?)
        }
        #[cfg(not(windows))]
        {
            use std::io::{ErrorKind, Write};
            let (_, bytes) = self.files[*index];
            restore::restore(db, actor, request, |file| {
                require(
                    file.size == bytes.len() as i64
                        && file.sha256 == format!("{:x}", Sha256::digest(bytes)),
                    restore::SOURCE_MISMATCH,
                )?;
                match std::fs::File::create_new(root.join(fixture_path(file)?)) {
                    Ok(mut out) => {
                        out.write_all(bytes).unwrap();
                        out.sync_all().unwrap();
                    }
                    Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                    Err(_) => return Err(UNAVAILABLE.into()),
                }
                verify(root, file).map_err(|code| {
                    if code == CHANGED {
                        restore::TARGET_OCCUPIED.into()
                    } else {
                        code
                    }
                })
            })
        }
    }
}

fn fixture_path(file: &Physical) -> Result<&str, String> {
    require(
        ids::valid_id(&file.id)
            && file.sha256.len() == 64
            && file.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            && file
                .relative
                .strip_prefix(&format!("assets/vss-{}.", file.sha256))
                .is_some_and(|ext| {
                    !ext.is_empty()
                        && ext.len() <= 8
                        && ext.bytes().all(|b| b.is_ascii_alphanumeric())
                }),
        INVALID,
    )?;
    Ok(&file.relative)
}

#[cfg(not(windows))]
fn checked(root: &Path, file: &Physical) -> Result<Vec<u8>, String> {
    let bytes = std::fs::read(root.join(fixture_path(file)?)).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            MISSING
        } else {
            UNAVAILABLE
        }
    })?;
    require(
        bytes.len() as i64 == file.size && format!("{:x}", Sha256::digest(&bytes)) == file.sha256,
        CHANGED,
    )?;
    Ok(bytes)
}

pub(crate) fn simulate_missing(
    db: &Connection,
    root: &Path,
    project: &str,
    asset: &str,
    version: &str,
) -> Result<(), String> {
    let (_, file) = storage::resolve(db, project, asset, Some(version))?;
    let path = root.join(fixture_path(&file)?);
    std::fs::remove_file(path).map_err(|_| UNAVAILABLE.into())
}

pub(crate) fn verify(root: &Path, file: &Physical) -> Result<(), String> {
    #[cfg(windows)]
    {
        verify_file(&crate::folder::FolderGuard::open(root)?, file)
    }
    #[cfg(not(windows))]
    {
        checked(root, file).map(drop)
    }
}

pub(crate) fn image(
    db: &Connection,
    root: &Path,
    project: &str,
    asset: &str,
    version: Option<&str>,
) -> Result<Preview, String> {
    #[cfg(windows)]
    {
        preview(
            db,
            &crate::folder::FolderGuard::open(root)?,
            project,
            asset,
            version,
        )
    }
    #[cfg(not(windows))]
    {
        let (version_id, file) = storage::resolve(db, project, asset, version)?;
        let data = checked(root, &file)?;
        require(media::static_image(&file.mime, &data), INVALID)?;
        let (width, height) = media::dimensions(&file.mime, &data).ok_or(INVALID)?;
        Ok(Preview {
            asset_id: asset.into(),
            version_id,
            width,
            height,
            mime_type: file.mime,
            bytes_base64: media::encode(&data),
        })
    }
}

pub(crate) fn handoff_image(
    db: &Connection,
    root: &Path,
    project: &str,
    asset: &str,
    version: &str,
) -> Result<Preview, String> {
    #[cfg(windows)]
    {
        preview_handoff(
            db,
            &crate::folder::FolderGuard::open(root)?,
            project,
            asset,
            version,
        )
    }
    #[cfg(not(windows))]
    {
        let (version_id, file) = storage::resolve(db, project, asset, Some(version))?;
        let bytes = checked(root, &file)?;
        require(media::static_image(&file.mime, &bytes), PREVIEW_INVALID)?;
        let (width, height) = media::dimensions(&file.mime, &bytes).ok_or(PREVIEW_INVALID)?;
        let shared = media::handoff::pixels(&file.mime, &bytes)?;
        Ok(Preview {
            asset_id: asset.into(),
            version_id,
            mime_type: file.mime,
            width,
            height,
            bytes_base64: media::encode(&shared),
        })
    }
}

#[cfg(windows)]
pub(crate) fn pin_image(
    db: &Connection,
    root: &Path,
    project: &str,
    asset: &str,
    version: &str,
) -> Result<AssetPin, String> {
    super::pin_image(
        db,
        &crate::folder::FolderGuard::open(root)?,
        project,
        asset,
        version,
    )
}
#[cfg(not(windows))]
pub(crate) fn pin_image(
    db: &Connection,
    root: &Path,
    project: &str,
    asset: &str,
    version: &str,
) -> Result<(), String> {
    image(db, root, project, asset, Some(version)).map(drop)
}

#[cfg(windows)]
pub(crate) fn pin_version(
    db: &Connection,
    root: &Path,
    project: &str,
    asset: &str,
    version: &str,
) -> Result<AssetPin, String> {
    super::pin_version(
        db,
        &crate::folder::FolderGuard::open(root)?,
        project,
        asset,
        version,
    )
}
#[cfg(not(windows))]
pub(crate) fn pin_version(
    db: &Connection,
    root: &Path,
    project: &str,
    asset: &str,
    version: &str,
) -> Result<(), String> {
    let (_, physical) = storage::resolve(db, project, asset, Some(version))?;
    verify(root, &physical)
}

pub(crate) fn playback(
    db: &Connection,
    root: &Path,
    project: &str,
    request: &PlaybackRequest,
) -> Result<PlaybackPreview, String> {
    #[cfg(windows)]
    {
        preview_playback(
            db,
            &crate::folder::FolderGuard::open(root)?,
            project,
            request,
        )
    }
    #[cfg(not(windows))]
    {
        super::playback::preview(db, project, request, |file| checked(root, file))
    }
}

pub(crate) fn copy_attachment(
    db: &Connection,
    root: &Path,
    project: &str,
    request: &PlaybackRequest,
    destination: &Path,
) -> Result<AttachmentReceipt, String> {
    #[cfg(windows)]
    {
        super::copy_attachment(
            db,
            &crate::folder::FolderGuard::open(root)?,
            project,
            request,
            &crate::folder::FolderGuard::open(destination)?,
        )
    }
    #[cfg(not(windows))]
    {
        use std::io::Write;
        super::retrieval::retrieve(db, project, request, |physical, name| {
            let verified = checked(root, physical)?;
            let mut copy = std::fs::File::create_new(destination.join(name)).map_err(|error| {
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    "ASSET_COPY_EXISTS"
                } else {
                    UNAVAILABLE
                }
            })?;
            copy.write_all(&verified).map_err(|_| UNAVAILABLE)?;
            copy.sync_all().map_err(|_| UNAVAILABLE.into())
        })
    }
}

pub(crate) fn inspect_edit_media(
    root: &Path,
    physical: &Physical,
    full: bool,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        super::inspect_edit_media(&crate::folder::FolderGuard::open(root)?, physical, full)
    }
    #[cfg(not(windows))]
    {
        let path = fixture_path(physical)?;
        let metadata = std::fs::symlink_metadata(root.join(path)).map_err(|reason| {
            if reason.kind() == std::io::ErrorKind::NotFound {
                MISSING
            } else {
                UNAVAILABLE
            }
        })?;
        require(
            metadata.is_file() && !metadata.file_type().is_symlink(),
            UNAVAILABLE,
        )?;
        require(
            Some(metadata.len()) == u64::try_from(physical.size).ok(),
            CHANGED,
        )?;
        if full { verify(root, physical) } else { Ok(()) }
    }
}
