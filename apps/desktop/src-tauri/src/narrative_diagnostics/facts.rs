use super::*;
pub(super) fn decode<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T, String> {
    serde_json::from_value(v.clone()).map_err(|_| CORRUPT.into())
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Structure {
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub scene_available: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Node {
    pub id: String,
    pub title: String,
    pub revision: i64,
    pub archived: bool,
    pub parent_id: Option<String>,
    pub order: usize,
    pub scene: Option<Scene>,
}
#[derive(Deserialize)]
pub(super) struct Scene {
    pub goal: String,
    pub conflict: String,
    pub outcome: String,
    pub clues: Vec<Clue>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Clue {
    pub id: String,
    pub text: String,
    pub target_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Events {
    pub events: Vec<Event>,
    pub work_links: Vec<WorkEvent>,
    pub relations: Vec<Relation>,
}
#[derive(Deserialize)]
pub(super) struct Event {
    pub id: String,
    pub title: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct WorkEvent {
    pub event_id: String,
    pub work_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Relation {
    pub id: String,
    pub source_event_id: String,
    pub target_event_id: String,
    pub relation_type: String,
    pub is_canonical: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Arcs {
    pub states: Vec<State>,
    pub changes: Vec<Change>,
    pub arcs: Vec<Arc>,
    pub characters: Vec<Person>,
    pub worlds: Vec<Person>,
    pub timelines: Vec<Timeline>,
    pub event_times: Vec<EventTime>,
}
#[derive(Deserialize)]
pub(super) struct Person {
    pub id: String,
    pub name: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct State {
    pub id: String,
    pub state_name: String,
    pub character_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Change {
    pub id: String,
    pub character_id: String,
    pub state_id: String,
    pub event_id: String,
    pub before_value: Value,
    pub after_value: Value,
    pub change_description: String,
    pub effective_event_time_id: Option<String>,
    pub transfer_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Arc {
    pub id: String,
    pub character_id: String,
    pub version: i64,
    pub initial_state: String,
    pub final_state: String,
    pub core_belief: String,
    pub central_conflict: String,
    pub transformation_direction: String,
}
#[derive(Deserialize)]
pub(super) struct Curves {
    pub series: Vec<Series>,
    pub definitions: Vec<Definition>,
    pub analysis: Vec<Analysis>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Series {
    pub id: String,
    pub name: String,
    pub definition_id: String,
    pub parent_node_id: String,
    pub revision: i64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Definition {
    pub id: String,
    pub name: String,
    pub scale_min: f64,
    pub scale_max: f64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Analysis {
    pub series_id: String,
    pub samples: Vec<Sample>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Sample {
    pub node_id: String,
    pub title: String,
    pub point: Option<Point>,
    pub trusted: bool,
    pub reason: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Point {
    pub id: String,
    pub value: f64,
    pub source_type: String,
    pub locked: bool,
    pub annotation: String,
    pub is_turning_point: bool,
    pub revision: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Usage {
    pub presentations: Vec<Presentation>,
    pub scene_characters: Vec<Cast>,
    pub incident_profiles: Vec<Incident>,
    pub nodes: Vec<UsageNode>,
    pub events: Vec<EventName>,
    pub characters: Vec<Person>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Presentation {
    pub id: String,
    pub work_id: String,
    pub node_id: String,
    pub event_id: String,
    pub presentation_type: String,
    pub viewpoint_character_id: Option<String>,
    pub reveal_order: i64,
    pub is_primary: bool,
    pub description: String,
    pub archived: bool,
    pub revision: i64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Cast {
    pub id: String,
    pub character_id: String,
    pub work_id: String,
    pub node_id: String,
    pub description: String,
    pub archived: bool,
    pub revision: i64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Incident {
    pub event_id: String,
    pub protagonist_id: String,
    pub initial_equilibrium: String,
    pub disruption: String,
    pub new_desire: String,
    pub dramatic_question: String,
    pub initial_obstacle: String,
    pub life_change_description: String,
    pub archived: bool,
    pub revision: i64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct UsageNode {
    pub id: String,
    pub work_id: String,
    pub name: String,
    pub archived: bool,
}
#[derive(Deserialize)]
pub(super) struct EventName {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Timeline {
    pub id: String,
    pub world_id: String,
    pub name: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct EventTime {
    pub id: String,
    pub event_id: String,
    pub timeline_id: String,
    pub local_time_label: String,
}
pub(super) fn time_context(data: &Arcs, change: &Change) -> Result<String, String> {
    let mut context = if let Some(id) = &change.effective_event_time_id {
        let position = data
            .event_times
            .iter()
            .find(|p| &p.id == id && p.event_id == change.event_id)
            .ok_or(CORRUPT)?;
        let line = data
            .timelines
            .iter()
            .find(|t| t.id == position.timeline_id)
            .ok_or(CORRUPT)?;
        let world = data
            .worlds
            .iter()
            .find(|w| w.id == line.world_id)
            .ok_or(CORRUPT)?;
        format!(
            "生效上下文：{} / {} / {}；不跨时间线强行排序。",
            world.name, line.name, position.local_time_label
        )
    } else {
        "生效上下文：未限定单一时间位置；不根据创建时间排序。".into()
    };
    if let Some(transfer) = &change.transfer_id {
        context.push_str(&format!(" 关联迁移记录：{transfer}。"))
    }
    Ok(context)
}
