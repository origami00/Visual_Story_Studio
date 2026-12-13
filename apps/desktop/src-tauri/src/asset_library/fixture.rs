//! Synthetic, private fixtures for the stdin test adapter. The page can only
//! select these two generated PNGs. Neither paths nor file bytes are accepted.
use super::*;
#[cfg(not(windows))]
use sha2::{Digest, Sha256};
use std::path::Path;

const IMAGES: [&[u8]; 2] = [
    include_bytes!("../../../tests/fixtures/shoreline-1.png"),
    include_bytes!("../../../tests/fixtures/shoreline-2.png"),
];
const NAME: &str = "合成海岸.png";

#[derive(Default)]
pub(crate) struct Picker {
    next: usize,
    selection: Option<(String, usize)>,
}

impl Picker {
    pub(crate) fn choose(&mut self) -> Result<Value, String> {
        let bytes = IMAGES.get(self.next).ok_or(INVALID)?;
        let token = ids::new_id()?;
        self.selection = Some((token.clone(), self.next));
        self.next += 1;
        Ok(json!({"token":token,"size":bytes.len(),"name":NAME}))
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
        let image = IMAGES[*index];
        #[cfg(windows)]
        {
            let source = tempfile::tempdir().unwrap();
            let name = source.path().join(NAME);
            std::fs::write(&name, image).unwrap();
            let guard = crate::folder::FolderGuard::open(root)?;
            import_selected(db, &guard, actor, request, &Selected::open(name)?)
        }
        #[cfg(not(windows))]
        {
            use std::io::Write;
            let media = media::identify(image);
            let dimensions = media::dimensions(media.mime, image);
            let input = Input {
                recovered: false,
                name: NAME.to_owned(),
                size: image.len() as u64,
                sha256: format!("{:x}", Sha256::digest(image)),
                media,
                dimensions,
            };
            import(db, actor, request, &input, |file, create| {
                if create {
                    require(
                        file.relative == format!("assets/vss-{}.png", file.sha256),
                        INVALID,
                    )?;
                    std::fs::create_dir_all(root.join("assets")).unwrap();
                    match std::fs::File::create_new(root.join(&file.relative)) {
                        Ok(mut out) => {
                            out.write_all(image).unwrap();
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
}

#[cfg(not(windows))]
fn checked(root: &Path, file: &Physical) -> Result<Vec<u8>, String> {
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
    let bytes = std::fs::read(root.join(&file.relative)).map_err(|_| INVALID)?;
    require(
        bytes.len() as i64 == file.size && format!("{:x}", Sha256::digest(&bytes)) == file.sha256,
        INVALID,
    )?;
    Ok(bytes)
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
