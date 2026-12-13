//! Compare a saved production shot with its live, independently authored board card.
use super::*;
use serde_json::Value;
use sha2::{Digest, Sha256};

const SOURCE_CHANGED: &str = "SHOT_SOURCE_CHANGED";

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    title: bool,
    visual: bool,
    image: bool,
}

pub(super) struct Adoption {
    pub(super) shot: Shot,
    pub(super) image: Option<Pin>,
    pub(super) effect: Value,
}

pub(super) fn fingerprint(source: &Source) -> String {
    let mut digest = Sha256::new();
    digest.update(b"VSS production shot board source v1\0");
    digest.update([u8::from(source.active)]);
    for value in [
        Some(source.board_id.as_str()),
        Some(&source.board_title),
        Some(&source.item_id),
        Some(&source.title),
        Some(&source.description),
        source.node_id.as_deref(),
        source.asset_id.as_deref(),
        source.version_id.as_deref(),
    ] {
        digest.update([u8::from(value.is_some())]);
        if let Some(value) = value {
            digest.update((value.len() as u64).to_be_bytes());
            digest.update(value.as_bytes());
        }
    }
    format!("{:x}", digest.finalize())
}

pub(super) fn prepare(
    graph: &Graph,
    previous: &Shot,
    expected: &str,
    selection: &Selection,
) -> Result<Adoption, String> {
    if expected.len() != 64
        || !expected
            .bytes()
            .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
        || !(selection.title || selection.visual || selection.image)
    {
        return Err(INVALID.into());
    }
    let source = graph
        .sources
        .iter()
        .find(|source| {
            previous.source_type == "board"
                && previous.source_board_id.as_ref() == Some(&source.board_id)
                && previous.source_item_id.as_ref() == Some(&source.item_id)
                && source.active
                && source.fingerprint == expected
        })
        .ok_or(SOURCE_CHANGED)?;
    let mut shot = previous.clone();
    if selection.title {
        shot.title.clone_from(&source.title);
    }
    if selection.visual {
        shot.brief.visual.clone_from(&source.description);
    }
    let image = if selection.image {
        let (asset, version) = source
            .asset_id
            .as_ref()
            .zip(source.version_id.as_ref())
            .ok_or(SOURCE_CHANGED)?;
        let raster = graph.assets.iter().any(|entry| {
            &entry.asset_id == asset
                && &entry.version_id == version
                && entry.availability == "available"
                && matches!(
                    entry.mime_type.as_str(),
                    "image/png" | "image/jpeg" | "image/gif" | "image/webp"
                )
        });
        if !raster {
            return Err(SOURCE_CHANGED.into());
        }
        if previous
            .pins
            .iter()
            .any(|pin| &pin.asset_id == asset && &pin.version_id == version)
        {
            return Err(INVALID.into());
        }
        let pin = Pin {
            asset_id: asset.clone(),
            version_id: version.clone(),
            usage_role: "分镜原画".into(),
        };
        shot.pins.push(pin.clone());
        Some(pin)
    } else {
        None
    };
    if shot == *previous || !shot.valid() {
        return Err(INVALID.into());
    }
    let effect = json!({
        "boardId":source.board_id,"itemId":source.item_id,"fingerprint":source.fingerprint,
        "title":selection.title.then_some(&shot.title),
        "visual":selection.visual.then_some(&shot.brief.visual),
        "addedImage":image,
    });
    Ok(Adoption {
        shot,
        image,
        effect,
    })
}
