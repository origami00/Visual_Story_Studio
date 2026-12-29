//! A reviewed manuscript creates one work. Chapter creation, the single
//! operation and its receipt all belong to the same immediate transaction.
use super::{Command, ImportManuscript, SQL_FAILED, create_once};
use crate::{
    chapter_store, ids,
    manuscripts::{self, Work},
};
use rusqlite::Connection;
use serde_json::json;
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

const MAX_BYTES: usize = 8 * 1024 * 1024;

fn valid_title(value: &str) -> bool {
    ids::title(value).is_ok()
        && !value.contains(['\u{fffe}', '\u{ffff}'])
        && value.chars().any(|c| !c.is_whitespace() && c != '\u{feff}')
}

impl ImportManuscript {
    fn validate(&self) -> Result<(), String> {
        if !(1..=2000).contains(&self.chapters.len()) {
            return Err("IMPORT_INVALID_CHAPTER_COUNT".into());
        }
        if !valid_title(&self.name) {
            return Err("IMPORT_INVALID_NAME".into());
        }
        let mut remaining = MAX_BYTES;
        let mut has_text = false;
        for chapter in &self.chapters {
            if !valid_title(&chapter.title) {
                return Err("IMPORT_INVALID_CHAPTER_TITLE".into());
            }
            remaining = remaining
                .checked_sub(chapter.text.len())
                .ok_or("IMPORT_TEXT_TOO_LARGE")?;
            for c in chapter.text.chars() {
                match c {
                    '\0' => return Err("IMPORT_TEXT_NUL".into()),
                    '\r' | '\n' | '\t' => continue,
                    '\u{fffe}' | '\u{ffff}' => return Err("IMPORT_TEXT_INVALID".into()),
                    _ if c.is_control() => return Err("IMPORT_TEXT_INVALID".into()),
                    _ => has_text |= !c.is_whitespace() && c != '\u{feff}',
                }
            }
        }
        if !has_text {
            return Err("IMPORT_TEXT_EMPTY".into());
        }
        Ok(())
    }
}

pub fn import_manuscript(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: &ImportManuscript,
) -> Result<Work, String> {
    request.validate()?;
    // Hash the exact ordered input, including empty chapters and line endings.
    // No source path or body is copied to the receipt or operation log.
    let command = Command::new(
        project,
        actor,
        &request.command_id,
        "work.import",
        json!({"name": request.name, "chapters": request.chapters}),
    )?;
    create_once(db, command, |tx, now| {
        let document = manuscripts::create_document(tx, project, &request.name, now)?;
        let mut initial_blocks = BTreeMap::new();
        for (order, chapter) in request.chapters.iter().enumerate() {
            let (item, block) = chapter_store::insert_section(
                tx,
                &document,
                order,
                chapter.title.trim(),
                &chapter.text,
                now,
            )?;
            initial_blocks.insert(item, block);
        }

        // Verify exactly what the editor will open before sealing the command.
        let work = manuscripts::get(tx, project, &document)?;
        if !work.sectioned
            || work.revision != 1
            || work.title != request.name.trim()
            || work.chapters.len() != request.chapters.len()
            || !work.chapters.iter().zip(&request.chapters).all(|(c, src)| {
                !c.archived
                    && initial_blocks.get(&c.id) == Some(&c.block_id)
                    && c.title == src.title.trim()
                    && c.text == src.text
            })
        {
            return Err(SQL_FAILED.into());
        }
        let forward = json!({"document_id": document, "initial_blocks": initial_blocks});
        Ok((work, forward))
    })
}
