use crate::maps::geometry::{Kind, Vertex};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum FeatureType {
    Continent,
    Island,
    Shoreline,
    Lake,
    River,
    Road,
    Terrain,
    Boundary,
}
impl FeatureType {
    pub fn sql(self) -> &'static str {
        match self {
            Self::Continent => "continent",
            Self::Island => "island",
            Self::Shoreline => "shoreline",
            Self::Lake => "lake",
            Self::River => "river",
            Self::Road => "road",
            Self::Terrain => "terrain",
            Self::Boundary => "boundary",
        }
    }
    pub fn kind(self) -> Kind {
        match self {
            Self::Continent | Self::Island | Self::Lake | Self::Terrain => Kind::Area,
            _ => Kind::Line,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Continent => "大陆",
            Self::Island => "岛屿",
            Self::Shoreline => "海岸线",
            Self::Lake => "湖泊",
            Self::River => "河流",
            Self::Road => "道路",
            Self::Terrain => "地形区",
            Self::Boundary => "边界线",
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Fields {
    pub name: String,
    pub description: String,
    pub feature_type: FeatureType,
    pub vertices: Vec<Vertex>,
    pub lore_entity_id: Option<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Recipe {
    pub seed: String,
    pub prefix: String,
    pub feature_type: FeatureType,
    pub count: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contour: Option<TerrainContour>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct TerrainContour {
    pub source_feature_id: String,
    pub source_revision: i64,
    pub edge_m: i32,
    pub peak_m: i32,
    pub sea_level_c: Option<f64>,
    pub lapse_c_per_km: Option<f64>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Generation {
    pub(super) token: String,
    pub(super) candidates: Vec<Fields>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct GenerationRequest {
    pub project_id: String,
    pub(super) snapshot: String,
    pub(super) atlas_id: String,
    pub(super) recipe: Recipe,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Edit {
    CreateAtlas {
        map_id: String,
        name: String,
    },
    SaveFeature {
        atlas_id: String,
        feature_id: Option<String>,
        fields: Fields,
    },
    ArchiveFeature {
        atlas_id: String,
        feature_id: String,
        archived: bool,
    },
    RestoreVersion {
        atlas_id: String,
        feature_id: String,
        version_id: String,
    },
    ConfirmGeneration {
        atlas_id: String,
        recipe: Recipe,
        token: String,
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
pub(crate) struct Response {
    pub(super) receipt: Receipt,
    pub(super) data: Data,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Frame {
    pub id: String,
    pub name: String,
    pub world_id: Option<String>,
    pub asset_id: String,
    pub asset_version_id: String,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Atlas {
    #[serde(flatten)]
    pub frame: Frame,
    pub map_id: String,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Feature {
    pub id: String,
    pub atlas_id: String,
    pub revision: i64,
    pub archived: bool,
    pub generation_id: Option<String>,
    #[serde(flatten)]
    pub fields: Fields,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct History {
    pub id: String,
    pub feature_id: String,
    pub revision: i64,
    pub fields: Fields,
    pub reason: String,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Choice {
    pub id: String,
    pub name: String,
    pub archived: bool,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Data {
    pub(super) project_id: String,
    pub(super) snapshot: String,
    pub(super) maps: Vec<Frame>,
    pub(super) atlases: Vec<Atlas>,
    pub(super) features: Vec<Feature>,
    pub(super) history: Vec<History>,
    pub(super) lore: Vec<Choice>,
}
