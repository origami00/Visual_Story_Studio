use super::geometry::{Calibration, Kind, Vertex};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Image {
    pub asset_id: String,
    pub asset_version_id: String,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Details {
    pub name: String,
    pub description: String,
    pub world_id: Option<String>,
    pub lore_entity_id: Option<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct MarkFields {
    pub name: String,
    pub note: String,
    pub layer_id: String,
    pub lore_entity_id: Option<String>,
    pub geometry_kind: Kind,
    pub vertices: Vec<Vertex>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Edit {
    CreateMap {
        fields: Details,
        image: Image,
    },
    #[serde(rename = "editMap")]
    UpdateMap {
        map_id: String,
        fields: Details,
    },
    SaveLayer {
        map_id: String,
        layer_id: Option<String>,
        name: String,
        visible: bool,
    },
    OrderLayers {
        map_id: String,
        layer_ids: Vec<String>,
    },
    SaveMarker {
        map_id: String,
        marker_id: Option<String>,
        fields: MarkFields,
    },
    LinkMarker {
        map_id: String,
        marker_id: String,
        target: super::links::Target,
    },
    UnlinkMarker {
        map_id: String,
        marker_id: String,
        link_id: String,
    },
    ArchiveMarker {
        map_id: String,
        marker_id: String,
        archived: bool,
    },
    ReplaceImage {
        map_id: String,
        image: Image,
        calibration: Calibration,
    },
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub project_id: String,
    pub(super) snapshot: String,
    pub(super) command_id: String,
    pub(super) work_id: String,
    pub(super) edit: Edit,
}
impl Request {
    pub(crate) fn image_version(&self) -> Option<(&str, &str)> {
        match &self.edit {
            Edit::CreateMap { image, .. } | Edit::ReplaceImage { image, .. } => {
                Some((&image.asset_id, &image.asset_version_id))
            }
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PreviewRequest {
    pub project_id: String,
    pub(super) snapshot: String,
    pub(super) map_id: String,
    pub(super) image: Image,
    pub(super) calibration: Calibration,
}

impl PreviewRequest {
    pub(crate) fn image_version(&self) -> (&str, &str) {
        (&self.image.asset_id, &self.image.asset_version_id)
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Receipt {
    pub project_id: String,
    pub command_id: String,
    pub previous_snapshot: String,
    pub snapshot: String,
    pub record_id: String,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ResultData {
    pub(super) receipt: Receipt,
    pub(super) data: Data,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Map {
    pub id: String,
    pub revision: i64,
    #[serde(flatten)]
    pub details: Details,
    #[serde(flatten)]
    pub image: Image,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Layer {
    pub id: String,
    pub map_id: String,
    pub name: String,
    pub order: i64,
    pub visible: bool,
    pub revision: i64,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Marker {
    pub(super) id: String,
    pub(super) map_id: String,
    pub(super) archived: bool,
    pub(super) revision: i64,
    #[serde(flatten)]
    pub(super) fields: MarkFields,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Choice {
    pub id: String,
    pub name: String,
    pub world_id: Option<String>,
    pub archived: bool,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Data {
    pub(super) project_id: String,
    pub(super) snapshot: String,
    pub(super) maps: Vec<Map>,
    pub(super) layers: Vec<Layer>,
    pub(super) markers: Vec<Marker>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) story_links: Vec<super::links::Link>,
    pub(super) worlds: Vec<Choice>,
    pub(super) lore: Vec<Choice>,
}
