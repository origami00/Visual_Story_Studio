use super::{CONFLICT, sql};
use crate::{chapters::placement_state, ids, manuscripts::Work};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Placement {
    pub item_id: String,
    pub section_id: Option<String>,
    pub block_id: String,
    pub block_revision: i64,
    pub sort_order: usize,
    pub title: String,
    pub archived: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub(crate) struct State {
    pub document_id: String,
    pub revision: i64,
    pub chapters: Vec<Placement>,
}

impl State {
    pub fn parse(value: &Value) -> Result<Self, String> {
        if !value.is_object()
            || !value["chapters"]
                .as_array()
                .is_some_and(|chapters| chapters.iter().all(Value::is_object))
        {
            return Err(CONFLICT.into());
        }
        let state: Self = serde_json::from_value(value.clone()).map_err(|_| CONFLICT)?;
        if !ids::valid_id(&state.document_id)
            || !(1..=serde_jcs::MAX_SAFE_INTEGER as i64).contains(&state.revision)
            || state.chapters.is_empty()
            || state.chapters.iter().all(|c| c.archived)
        {
            return Err(CONFLICT.into());
        }
        let mut items = BTreeSet::new();
        let mut blocks = BTreeSet::new();
        let mut sections = BTreeSet::new();
        for (index, chapter) in state.chapters.iter().enumerate() {
            if chapter.sort_order != index
                || !ids::valid_id(&chapter.item_id)
                || !ids::valid_id(&chapter.block_id)
                || !(1..=state.revision).contains(&chapter.block_revision)
                || ids::title(&chapter.title).is_err()
                || !items.insert(&chapter.item_id)
                || !blocks.insert(&chapter.block_id)
            {
                return Err(CONFLICT.into());
            }
            match &chapter.section_id {
                Some(id) if ids::valid_id(id) && sections.insert(id) => (),
                None if state.chapters.len() == 1
                    && !chapter.archived
                    && chapter.block_revision == state.revision
                    && chapter.title == "第一章" =>
                {
                    ()
                }
                _ => return Err(CONFLICT.into()),
            }
        }
        Ok(state)
    }

    pub fn from_work(work: &Work) -> Result<Self, String> {
        Self::parse(&placement_state(work))
    }

    pub fn chapter(&self, id: &str) -> Result<&Placement, String> {
        self.chapters
            .iter()
            .find(|c| c.item_id == id)
            .ok_or_else(|| CONFLICT.into())
    }

    pub fn position(&self, id: &str) -> Result<usize, String> {
        self.chapters
            .iter()
            .position(|c| c.item_id == id)
            .ok_or_else(|| CONFLICT.into())
    }

    pub fn renumber(&mut self) {
        for (index, chapter) in self.chapters.iter_mut().enumerate() {
            chapter.sort_order = index;
        }
    }

    pub fn verify_blocks(&self, db: &Connection) -> Result<(), String> {
        for chapter in &self.chapters {
            text(db, &self.document_id, chapter)?;
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    text: String,
}

pub(crate) fn text(db: &Connection, document: &str, chapter: &Placement) -> Result<String, String> {
    let body: String = db
        .query_row(
            "SELECT content_json FROM content_blocks b
         WHERE b.id=?1 AND b.origin_document_id=?2 AND b.owner_document_id=?2
           AND b.origin_variant_id IS NULL AND b.owner_variant_id IS NULL
           AND b.deleted_at IS NULL AND b.block_type='vss.plain_text.v1' AND b.revision=?3
           AND NOT EXISTS(SELECT 1 FROM content_variant_items WHERE content_block_id=b.id)",
            params![chapter.block_id, document, chapter.block_revision],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql)?
        .ok_or(CONFLICT)?;
    if !body.trim_start().starts_with('{') {
        return Err(CONFLICT.into());
    }
    serde_json::from_str::<Body>(&body)
        .map(|value| value.text)
        .map_err(|_| CONFLICT.into())
}
