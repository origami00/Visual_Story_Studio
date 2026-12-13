//! The receipt is append-only, while a legacy operation's JSON columns are
//! not protected by SQL. Bind each new structural operation and the bodies it
//! actually touched to the same immutable receipt. No second history store.
use super::state::{self, Placement, State};
use crate::{
    ids,
    manuscripts::Work,
    save::{Effect, sql_error},
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const INVALID: &str = "HISTORY_INVALID";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Seal {
    placement_sha256: String,
    // Keyed by block rather than the mutable title or displayed order.
    blocks: BTreeMap<String, String>,
}

fn fingerprint(forward: &Value, inverse: &Value, group: &str) -> Result<String, String> {
    let bytes = serde_jcs::to_vec(&(group, forward, inverse)).map_err(|_| INVALID)?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn relevant(
    item: &str,
    affected: &str,
    block: &str,
    archived: bool,
    prior: Option<&Placement>,
) -> bool {
    item == affected || prior.is_none_or(|p| p.block_id != block || p.archived != archived)
}

pub(crate) fn bind(db: &Connection, work: &Work, effect: &mut Effect) -> Result<(), String> {
    let before = State::parse(&effect.inverse)?;
    let affected = effect.forward["chapter_id"].as_str().ok_or(INVALID)?;
    let mut blocks = BTreeMap::new();
    for chapter in &work.chapters {
        let prior = before.chapters.iter().find(|p| p.item_id == chapter.id);
        if relevant(
            &chapter.id,
            affected,
            &chapter.block_id,
            chapter.archived,
            prior,
        ) {
            blocks.insert(chapter.block_id.clone(), digest(&chapter.text));
        }
        if let Some(p) = prior
            && p.block_id != chapter.block_id
        {
            blocks.insert(
                p.block_id.clone(),
                digest(&state::text(db, &work.document_id, p)?),
            );
        }
    }
    effect.result["structure_seal"] = json!(Seal {
        placement_sha256: fingerprint(&effect.forward, &effect.inverse, &effect.group)?,
        blocks,
    });
    Ok(())
}

pub(crate) fn cli_provenance(kind: &str, forward: &Value, receipt: &Value) -> bool {
    let trace = &receipt["cli"];
    matches!(
        kind,
        "chapter.create" | "chapter.move" | "chapter.split" | "chapter.merge"
    ) && receipt["structure_seal"].is_object()
        && trace.as_object().is_some_and(|object| object.len() == 3)
        && trace == &forward["cli"]
        && trace["origin"] == "desktop_cli"
        && trace["actor_id"].as_str().is_some_and(ids::valid_id)
        && trace["plan_fingerprint"].as_str().is_some_and(|hash| {
            hash.len() == 64
                && hash
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
}

impl Seal {
    pub(crate) fn read(
        receipt: &Value,
        forward: &Value,
        inverse: &Value,
        group: &str,
    ) -> Result<Option<Self>, String> {
        let Some(raw) = receipt.get("structure_seal") else {
            // Only the seven old structural commands can predate these seals.
            if matches!(forward["action"]["kind"].as_str(), Some("undo" | "redo")) {
                return Err(INVALID.into());
            }
            return Ok(None);
        };
        let seal: Self = Self::deserialize(raw).map_err(|_| INVALID)?;
        if !raw.is_object()
            || seal.blocks.is_empty()
            || !ids::valid_id(group)
            || fingerprint(forward, inverse, group)? != seal.placement_sha256
        {
            return Err(INVALID.into());
        }
        Ok(Some(seal))
    }

    pub(crate) fn verify_body(&self, block: &str, text: &str) -> Result<(), String> {
        if self
            .blocks
            .get(block)
            .is_none_or(|hash| *hash != digest(text))
        {
            return Err(INVALID.into());
        }
        Ok(())
    }

    pub(super) fn verify_current(
        &self,
        db: &Connection,
        before: &State,
        after: &State,
        affected: &str,
    ) -> Result<(), String> {
        for chapter in &after.chapters {
            let prior = before
                .chapters
                .iter()
                .find(|p| p.item_id == chapter.item_id);
            if relevant(
                &chapter.item_id,
                affected,
                &chapter.block_id,
                chapter.archived,
                prior,
            ) {
                self.verify_body(
                    &chapter.block_id,
                    &state::text(db, &after.document_id, chapter)?,
                )?;
            }
            if let Some(p) = prior
                && p.block_id != chapter.block_id
            {
                self.verify_body(&p.block_id, &state::text(db, &before.document_id, p)?)?;
            }
        }
        Ok(())
    }
}

// The previous structural forward state is an independent witness to the
// pre-edit layout of a #77 operation. Intervening body saves only change
// block revisions. An unsectioned manuscript has the fixed legacy shape.
pub(super) fn legacy_before(db: &Connection, project: &str, before: &State) -> Result<(), String> {
    let json:Option<String>=db.query_row(
        "SELECT e.operation_data_json FROM edit_operations e JOIN command_receipts r
         ON r.operation_id=e.id AND r.environment_id=e.environment_id AND r.project_id=e.project_id
         AND r.command_id=e.command_id AND r.transaction_id=e.transaction_id
         AND r.operation_group_id=e.operation_group_id AND r.command_type=e.operation_type
         WHERE e.environment_id='development' AND e.project_id=?1 AND e.target_type='document' AND e.target_id=?2
           AND json_extract(r.result_json,'$.selected_id') IS NOT NULL
           AND json_extract(r.result_json,'$.revision')<=?3
         ORDER BY json_extract(r.result_json,'$.revision') DESC LIMIT 1",
        params![project,before.document_id,before.revision],|row|row.get(0)
    ).optional().map_err(sql_error)?;
    let Some(raw) = json else {
        return if before.chapters.len() == 1 && before.chapters[0].section_id.is_none() {
            Ok(())
        } else {
            Err(INVALID.into())
        };
    };
    let prior = State::parse(&serde_json::from_str(&raw).map_err(|_| INVALID)?)?;
    if prior.document_id != before.document_id
        || prior.revision > before.revision
        || prior.chapters.len() != before.chapters.len()
    {
        return Err(INVALID.into());
    }
    for (a, b) in prior.chapters.iter().zip(&before.chapters) {
        if a.item_id != b.item_id
            || a.section_id != b.section_id
            || a.title != b.title
            || a.archived != b.archived
            || a.block_id != b.block_id
            || a.block_revision > b.block_revision
        {
            return Err(INVALID.into());
        }
    }
    Ok(())
}
