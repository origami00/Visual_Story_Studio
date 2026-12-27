use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Kind {
    MapMarker,
    AssetVersion,
    BoardCard,
    Work,
    Document,
    Text,
    Chapter,
    StoryNode,
    StoryEvent,
    Character,
    LoreEntity,
    World,
    Timeline,
    SettingRule,
    ContentVariant,
    Comment,
}
impl Kind {
    pub fn is_media(self) -> bool {
        matches!(self, Self::MapMarker | Self::AssetVersion | Self::BoardCard)
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::MapMarker => "mapMarker",
            Self::AssetVersion => "assetVersion",
            Self::BoardCard => "boardCard",
            Self::Work => "work",
            Self::Document => "document",
            Self::Text => "text",
            Self::Chapter => "chapter",
            Self::StoryNode => "storyNode",
            Self::StoryEvent => "storyEvent",
            Self::Character => "character",
            Self::LoreEntity => "loreEntity",
            Self::World => "world",
            Self::Timeline => "timeline",
            Self::SettingRule => "settingRule",
            Self::ContentVariant => "contentVariant",
            Self::Comment => "comment",
        }
    }
    pub const ALL: [Self; 16] = [
        Self::Work,
        Self::Document,
        Self::Text,
        Self::Chapter,
        Self::StoryNode,
        Self::StoryEvent,
        Self::Character,
        Self::LoreEntity,
        Self::World,
        Self::Timeline,
        Self::SettingRule,
        Self::ContentVariant,
        Self::Comment,
        Self::MapMarker,
        Self::AssetVersion,
        Self::BoardCard,
    ];
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Key {
    pub kind: Kind,
    pub id: String,
    #[serde(default)]
    pub occurrence: Option<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Scope {
    pub project_id: String,
    pub document_id: String,
    pub work_id: String,
}
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Mode {
    #[default]
    Literal,
    Semantic,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Query {
    #[serde(default)]
    pub mode: Mode,
    pub project_id: String,
    pub document_id: String,
    pub work_id: String,
    pub request_id: String,
    pub text: String,
    #[serde(default)]
    pub filter_work_id: Option<String>,
    #[serde(default)]
    pub world_id: Option<String>,
    #[serde(default)]
    pub kinds: Vec<Kind>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PageRequest {
    pub project_id: String,
    pub snapshot_id: String,
    pub offset: usize,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ResolveRequest {
    pub project_id: String,
    pub snapshot_id: String,
    pub hit_id: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct FollowRequest {
    pub project_id: String,
    pub snapshot_id: String,
    pub hit_id: String,
    pub reference_id: String,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Named {
    pub id: String,
    pub title: String,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Catalog {
    pub works: Vec<Named>,
    pub worlds: Vec<Named>,
    pub kinds: Vec<Kind>,
}
#[derive(Clone, Debug, Deserialize, Serialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Context {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_version_id: Option<String>,
    #[serde(default)]
    pub work_id: Option<String>,
    #[serde(default)]
    pub usage_id: Option<String>,
    #[serde(default)]
    pub usage_revision: Option<i64>,
    #[serde(default)]
    pub document_id: Option<String>,
    #[serde(default)]
    pub chapter_id: Option<String>,
    /// Per-document screenplay element key. The DocumentItem remains the target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screenplay_key: Option<String>,
    /// One-based display position. Never a substitute for an element key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screenplay_paragraph: Option<usize>,
    #[serde(default)]
    pub node_id: Option<String>,
    #[serde(default)]
    pub variant_id: Option<String>,
    #[serde(default)]
    pub block_id: Option<String>,
    #[serde(default)]
    pub world_id: Option<String>,
    #[serde(default)]
    pub document_revision: Option<i64>,
    #[serde(default)]
    pub block_revision: Option<i64>,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Selection {
    pub field: String,
    pub start: usize,
    pub end: usize,
    pub text: String,
}
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Target {
    pub project_id: String,
    pub kind: Kind,
    pub id: String,
    pub occurrence: Option<String>,
    pub context: Context,
    pub revision: i64,
    pub sha256: String,
    pub uri: String,
    pub selection: Option<Selection>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Hit {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<Box<Evidence>>,
    pub id: String,
    pub target: Target,
    pub title: String,
    pub field: String,
    pub before: String,
    pub matched: String,
    pub after: String,
}
/// A bounded, explicit business path; never a similarity score or inferred link.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Evidence {
    pub seed: Hit,
    pub steps: Vec<Reference>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Page {
    pub snapshot_id: String,
    pub request_id: String,
    pub hits: Vec<Hit>,
    pub offset: usize,
    pub next_offset: Option<usize>,
    pub captured_count: usize,
    pub limited: bool,
    pub skipped: usize,
    pub catalog: Catalog,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WorkRelationEvidence {
    pub id: String,
    pub revision: i64,
    pub source_work_id: String,
    pub target_work_id: String,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Reference {
    #[serde(skip)]
    pub media_scoped: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_relation: Option<WorkRelationEvidence>,
    pub id: String,
    pub relation: String,
    pub title: String,
    pub context: String,
    pub target: Target,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Resolution {
    pub hit: Hit,
    pub references: Vec<Reference>,
    pub references_limited: bool,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Record {
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub evidence: Option<serde_json::Value>,
    pub id: String,
    pub title: String,
    pub revision: i64,
    #[serde(default)]
    pub occurrence: Option<String>,
    #[serde(default)]
    pub context: Context,
    pub fields: BTreeMap<String, String>,
}
