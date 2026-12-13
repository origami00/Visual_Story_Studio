use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const INVALID: &str = "COMMAND_INVALID";

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Trait {
    Identity,
    Appearance,
    Costume,
    Personality,
    Habits,
    Motive,
    Desire,
    Goal,
    Background,
    Ability,
    Limit,
}

pub(super) type Profile = BTreeMap<Trait, String>;

fn name(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
}

fn text(value: &str) -> bool {
    value.len() <= 128 * 1024 && !value.contains('\0')
}

fn profile(value: &Profile) -> bool {
    value.values().all(|value| text(value))
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CharacterFields {
    pub name: String,
    pub character_type: String,
    pub description: String,
    pub aliases: Vec<String>,
    pub profile: Profile,
}

impl CharacterFields {
    pub fn validate(&self) -> Result<(), String> {
        let valid = name(&self.name)
            && name(&self.character_type)
            && text(&self.description)
            && profile(&self.profile)
            && self.aliases.len() <= 100
            && self.aliases.iter().all(|alias| name(alias))
            && self
                .aliases
                .iter()
                .map(|alias| alias.trim())
                .collect::<BTreeSet<_>>()
                .len()
                == self.aliases.len();
        valid.then_some(()).ok_or_else(|| INVALID.into())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct WorkFields {
    pub display_name: Option<String>,
    pub usage_role: String,
    pub role_description: String,
    pub local_profile: Profile,
}

impl WorkFields {
    pub fn validate(&self) -> Result<(), String> {
        let valid = self.display_name.as_deref().is_none_or(name)
            && name(&self.usage_role)
            && text(&self.role_description)
            && profile(&self.local_profile);
        valid.then_some(()).ok_or_else(|| INVALID.into())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct RelationFields {
    pub source_character_id: String,
    pub target_character_id: String,
    pub relation_type: String,
    pub description: String,
    pub valid_from_event_id: Option<String>,
}

impl RelationFields {
    pub fn validate(&self) -> Result<(), String> {
        let valid = self.source_character_id != self.target_character_id
            && name(&self.relation_type)
            && text(&self.description);
        valid.then_some(()).ok_or_else(|| INVALID.into())
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Edit {
    SaveCharacter {
        character_id: Option<String>,
        fields: CharacterFields,
    },
    AssignWork {
        character_id: String,
        work_id: String,
        fields: WorkFields,
    },
    LeaveWork {
        character_id: String,
        link_id: String,
    },
    AddRelation {
        fields: RelationFields,
    },
    EndRelation {
        relation_id: String,
        valid_to_event_id: String,
    },
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Revision {
    pub character_id: String,
    pub revision: i64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub project_id: String,
    pub(super) expected_snapshot: String,
    pub(super) command_id: String,
    pub(super) revisions: Vec<Revision>,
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
pub(super) struct Character {
    pub id: String,
    pub project_id: String,
    pub revision: i64,
    pub archived: bool,
    #[serde(flatten)]
    pub fields: CharacterFields,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct WorkLink {
    pub id: String,
    pub project_id: String,
    pub character_id: String,
    pub work_id: String,
    pub active: bool,
    pub revision: i64,
    #[serde(flatten)]
    pub fields: WorkFields,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Relation {
    pub id: String,
    pub project_id: String,
    pub valid_to_event_id: Option<String>,
    pub ended: bool,
    #[serde(flatten)]
    pub fields: RelationFields,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct NamedRecord {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub archived: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Reference {
    pub id: String,
    pub project_id: String,
    pub character_id: String,
    #[serde(rename = "type")]
    pub reference_type: &'static str,
    pub target_id: String,
    pub work_id: Option<String>,
    pub label: String,
    pub context: String,
    pub archived: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Data {
    pub(super) project_id: String,
    pub(super) snapshot: String,
    pub(super) characters: Vec<Character>,
    pub(super) works: Vec<NamedRecord>,
    pub(super) links: Vec<WorkLink>,
    pub(super) relations: Vec<Relation>,
    pub(super) events: Vec<NamedRecord>,
    pub(super) references: Vec<Reference>,
    // Kept in the historical directory digest. The per-person state/time ledger
    // is read on demand from characters::context in its own SQLite snapshot.
    pub(super) changes: [(); 0],
}
