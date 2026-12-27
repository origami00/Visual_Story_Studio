//! Append drafts from a sealed, ordered selection of saved storyboard cards.
use super::*;
use rusqlite::Transaction;
use std::collections::HashMap;

const SOURCE_CHANGED: &str = "SHOT_ASSEMBLY_SOURCE_CHANGED";
const DUPLICATE: &str = "SHOT_ASSEMBLY_DUPLICATE";

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Card {
    card_id: String,
    source_fingerprint: String,
    shot_id: String,
    allow_duplicate: bool,
}

pub(super) fn created_ids(cards: &[Card]) -> Vec<&str> {
    cards.iter().map(|card| card.shot_id.as_str()).collect()
}

fn for_card(code: &str, card: &str) -> String {
    format!("{code}:{card}")
}

fn source_shot(graph: &Graph, source: &Source, card: &Card) -> Result<Shot, String> {
    let pin = match (&source.asset_id, &source.version_id) {
        (None, None) => None,
        (Some(asset), Some(version))
            if graph.assets.iter().any(|entry| {
                entry.asset_id == *asset
                    && entry.version_id == *version
                    && entry.availability == "available"
            }) =>
        {
            Some(Pin {
                asset_id: asset.clone(),
                version_id: version.clone(),
                usage_role: "画面参考".into(),
            })
        }
        _ => return Err(for_card("SHOT_ASSEMBLY_ASSET_UNAVAILABLE", &card.card_id)),
    };
    if source
        .node_id
        .as_ref()
        .is_some_and(|node| !graph.nodes.iter().any(|entry| &entry.id == node))
    {
        return Err(for_card("SHOT_ASSEMBLY_NODE_UNAVAILABLE", &card.card_id));
    }
    let shot = Shot {
        id: card.shot_id.clone(),
        title: source.title.clone(),
        source_type: "board".into(),
        node_id: source.node_id.clone(),
        source_board_id: Some(source.board_id.clone()),
        source_item_id: Some(source.item_id.clone()),
        duration_ms: None,
        production_status: "draft".into(),
        brief: Brief {
            shot_size: String::new(),
            camera_angle: String::new(),
            movement: String::new(),
            lens: String::new(),
            visual: source.description.clone(),
            dialogue: String::new(),
            sound: String::new(),
            notes: String::new(),
        },
        pins: pin.into_iter().collect(),
    };
    if !shot.valid() {
        return Err(for_card(SOURCE_CHANGED, &card.card_id));
    }
    Ok(shot)
}

pub(super) fn prepare(
    graph: &Graph,
    board: &str,
    board_revision: i64,
    cards: &[Card],
) -> Result<Vec<Shot>, String> {
    if !ids::valid_id(board) || !(1..=MAX).contains(&board_revision) || cards.is_empty() {
        return Err(INVALID.into());
    }
    // store::load returns sources in their saved board order.
    let sources: HashMap<_, _> = graph
        .sources
        .iter()
        .filter(|source| source.board_id == board)
        .enumerate()
        .map(|(index, source)| (source.item_id.as_str(), (index, source)))
        .collect();
    let existing: HashSet<_> = graph
        .shots
        .iter()
        .filter(|shot| shot.source_board_id.as_deref() == Some(board))
        .filter_map(|shot| shot.source_item_id.as_deref())
        .collect();
    let mut shot_ids = HashSet::new();
    let mut card_ids = HashSet::new();
    let mut previous = None;
    let mut planned = Vec::with_capacity(cards.len());
    for card in cards {
        if !ids::valid_id(&card.card_id)
            || !ids::valid_id(&card.shot_id)
            || card.source_fingerprint.len() != 64
            || !card
                .source_fingerprint
                .bytes()
                .all(|byte| matches!(byte,b'0'..=b'9'|b'a'..=b'f'))
            || !shot_ids.insert(&card.shot_id)
            || !card_ids.insert(&card.card_id)
        {
            return Err(INVALID.into());
        }
        let (index, source) = sources
            .get(card.card_id.as_str())
            .ok_or_else(|| for_card(SOURCE_CHANGED, &card.card_id))?;
        if !source.active
            || source.board_type != "storyboard"
            || source.board_revision != board_revision
            || source.fingerprint != card.source_fingerprint
            || previous.is_some_and(|last| last >= *index)
        {
            return Err(for_card(SOURCE_CHANGED, &card.card_id));
        }
        if existing.contains(card.card_id.as_str()) != card.allow_duplicate {
            return Err(for_card(DUPLICATE, &card.card_id));
        }
        planned.push(source_shot(graph, source, card)?);
        previous = Some(*index);
    }
    Ok(planned)
}

pub(super) fn append<VersionPin>(
    tx: &Transaction<'_>,
    request: &Request,
    planned: &[Shot],
    now: i64,
    pin_version: &mut impl FnMut(&Connection, &str, &str) -> Result<VersionPin, String>,
    held: &mut Vec<VersionPin>,
) -> Result<(), String> {
    let mut existing_id = tx
        .prepare("SELECT EXISTS(SELECT 1 FROM production_shots WHERE id=?1)")
        .map_err(sql_error)?;
    for shot in planned {
        if existing_id
            .query_row([&shot.id], |row| row.get::<_, bool>(0))
            .map_err(sql_error)?
        {
            return Err("SHOT_ASSEMBLY_ID_IN_USE".into());
        }
    }
    let mut verified = HashSet::new();
    for shot in planned {
        let card = shot.source_item_id.as_deref().ok_or(INVALID)?;
        for pin in &shot.pins {
            if verified.insert((&pin.asset_id, &pin.version_id)) {
                held.push(
                    pin_version(tx, &pin.asset_id, &pin.version_id)
                        .map_err(|code| for_card(&code, card))?,
                );
            }
        }
        // Shot IDs are unique across this selection and absent from SQLite
        // under the same immediate transaction, so put can only insert.
        store::put(tx, &request.project_id, &request.work_id, shot, now)?;
    }
    Ok(())
}
