use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

use super::{
    INVALID,
    rules::{Calendar, Rule, RuleFields, Timeline},
};

pub(super) fn checked(condition: bool) -> Result<(), String> {
    condition.then_some(()).ok_or_else(|| INVALID.into())
}

pub(super) fn name(text: &str) -> bool {
    !text.trim().is_empty() && text.chars().count() <= 200 && !text.chars().any(char::is_control)
}

pub(super) fn note(text: &str) -> bool {
    text.len() <= 128 * 1024 && !text.contains('\0')
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum WorldType {
    Main,
    Parallel,
    Alternate,
    Pocket,
    Custom,
}

impl WorldType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Parallel => "parallel",
            Self::Alternate => "alternate",
            Self::Pocket => "pocket",
            Self::Custom => "custom",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct WorldFields {
    pub name: String,
    pub description: String,
    pub world_type: WorldType,
    pub parent_world_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Attribute {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct LoreFields {
    pub name: String,
    pub description: String,
    pub world_id: Option<String>,
    pub entity_type: String,
    pub attributes: Vec<Attribute>,
    pub sources: Vec<String>,
}

impl LoreFields {
    pub fn validate(&self) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        checked(
            name(&self.name)
                && name(&self.entity_type)
                && note(&self.description)
                && self.attributes.len() <= 100
                && self
                    .attributes
                    .iter()
                    .all(|a| name(&a.name) && note(&a.value) && seen.insert(a.name.trim()))
                && self.sources.len() <= 100
                && self.sources.iter().all(|s| note(s) && !s.trim().is_empty())
                && serde_json::to_vec(self).is_ok_and(|bytes| bytes.len() <= 512 * 1024),
        )
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum TargetType {
    Work,
    StoryNode,
    StoryEvent,
    Document,
    Character,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ReviewRequest {
    pub proposal_id: String,
    pub revision: i64,
    pub entity_id: Option<String>,
    pub base_revision: Option<i64>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Edit {
    SaveRule {
        rule_id: Option<String>,
        revision: Option<i64>,
        fields: RuleFields,
    },
    SaveWorld {
        world_id: Option<String>,
        revision: Option<i64>,
        fields: WorldFields,
    },
    Propose {
        entity_id: Option<String>,
        base_revision: Option<i64>,
        fields: LoreFields,
    },
    RequestReview(ReviewRequest),
    Confirm(ReviewRequest),
    Reject(ReviewRequest),
    Relate {
        entity_id: String,
        revision: i64,
        target_entity_id: String,
        target_revision: i64,
        relation_type: String,
        description: String,
    },
    Use {
        entity_id: String,
        revision: i64,
        target_type: TargetType,
        target_id: String,
        usage_role: String,
        alias: String,
        context_note: String,
    },
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub project_id: String,
    pub(super) snapshot: String,
    pub(super) command_id: String,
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
pub(crate) struct CommitResult {
    pub(super) receipt: Receipt,
    pub(super) data: Data,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Record {
    pub id: String,
    pub project_id: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Version {
    #[serde(flatten)]
    pub record: Record,
    pub revision: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct World {
    #[serde(flatten)]
    pub version: Version,
    #[serde(flatten)]
    pub fields: WorldFields,
    pub archived: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Lore {
    #[serde(flatten)]
    pub version: Version,
    #[serde(flatten)]
    pub fields: LoreFields,
    pub archived: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Relation {
    #[serde(flatten)]
    pub record: Record,
    pub source_entity_id: String,
    pub target_entity_id: String,
    pub relation_type: String,
    pub description: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct UsageTarget {
    #[serde(flatten)]
    pub record: Record,
    #[serde(rename = "type")]
    pub target_type: TargetType,
    pub name: String,
    pub work_id: Option<String>,
    pub world_id: Option<String>,
    pub archived: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Usage {
    #[serde(flatten)]
    pub record: Record,
    pub lore_entity_id: String,
    pub target_type: TargetType,
    pub target_id: String,
    pub usage_role: String,
    pub alias: String,
    pub context_note: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Proposal {
    #[serde(flatten)]
    pub version: Version,
    pub entity_id: Option<String>,
    pub base_revision: Option<i64>,
    pub stage: String,
    pub fields: LoreFields,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct History {
    #[serde(flatten)]
    pub version: Version,
    pub entity_id: String,
    pub reason: String,
    pub fields: LoreFields,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Data {
    pub(super) project_id: String,
    pub(super) snapshot: String,
    pub(super) worlds: Vec<World>,
    pub(super) calendars: Vec<Calendar>,
    pub(super) timelines: Vec<Timeline>,
    pub(super) entities: Vec<Lore>,
    pub(super) relations: Vec<Relation>,
    pub(super) targets: Vec<UsageTarget>,
    pub(super) usages: Vec<Usage>,
    pub(super) rules: Vec<Rule>,
    pub(super) proposals: Vec<Proposal>,
    pub(super) history: Vec<History>,
}
