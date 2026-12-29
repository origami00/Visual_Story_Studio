//! Read only the saved manuscript of the project authenticated by Store::active.
use super::Project;
use crate::{
    checkpoints, ids,
    manuscripts::{self, Work},
};
use rusqlite::OptionalExtension;
use std::collections::HashMap;

const CHANGED: &str = "作品或版本已变化，请重新打开导出预览。";
const SELECTION: &str = "所选章节有重复、已归档或不属于当前作品，请重新选择。";
const UNAVAILABLE: &str = "无法读取当前项目，请确认项目可用后重试。";
const DRAFT: &str = "所选章节有未处理的草稿，请先保存或处理恢复草稿，再重新导出。";

impl Project {
    pub(crate) fn export_assembly(&self, request: &crate::export::Request) -> Result<Work, String> {
        self.verify()?;
        let result = crate::assembly::export::project(&self.db, self.id(), request)?;
        self.verify()?;
        Ok(result)
    }
    pub(crate) fn export_work(
        &self,
        work_id: &str,
        document_id: &str,
        revision: i64,
        chapter_ids: &[String],
    ) -> Result<Work, String> {
        // Resolve the work to a document on the same snapshot as the identity
        // check and the chapter bodies. Never load other novels in this project.
        let tx = self.db.unchecked_transaction().map_err(|_| UNAVAILABLE)?;
        self.verify().map_err(|_| UNAVAILABLE)?;
        Self::saved_selection(
            tx,
            self.id(),
            &self.binding.actor,
            work_id,
            document_id,
            revision,
            chapter_ids,
        )
    }

    // The SQLite fixture has no Windows binding or output-directory capability.
    // It can only exercise the saved snapshot used for a read-only preview.
    #[cfg(test)]
    pub(crate) fn fixture_export_work(
        db: &rusqlite::Connection,
        project: &str,
        actor: &str,
        req: &crate::export::Request,
    ) -> Result<Work, String> {
        if req.project_id != project || req.assembly_source_hash.is_some() {
            return Err(CHANGED.into());
        }
        let tx = db.unchecked_transaction().map_err(|_| UNAVAILABLE)?;
        Self::saved_selection(
            tx,
            project,
            actor,
            &req.work_id,
            &req.document_id,
            req.revision,
            &req.chapter_ids,
        )
    }

    fn saved_selection(
        tx: rusqlite::Transaction<'_>,
        project: &str,
        actor: &str,
        work_id: &str,
        document_id: &str,
        revision: i64,
        chapter_ids: &[String],
    ) -> Result<Work, String> {
        if !ids::valid_id(work_id) || !ids::valid_id(document_id) || revision < 1 {
            return Err(CHANGED.into());
        }
        if chapter_ids.is_empty() {
            return Err("请至少选择一个章节。".into());
        }
        let mut order = HashMap::new();
        for (index, id) in chapter_ids.iter().enumerate() {
            if !ids::valid_id(id) || order.insert(id.as_str(), index).is_some() {
                return Err(SELECTION.into());
            }
        }

        let document: String = tx
            .query_row(
                "SELECT d.id FROM works w JOIN documents d ON d.work_id=w.id
                 WHERE w.project_id=?1 AND w.id=?2 AND d.revision=?3
                   AND w.deleted_at IS NULL AND w.archived_at IS NULL AND d.id=?4 AND d.deleted_at IS NULL
                   AND d.document_type IN ('notes','novel') AND d.format='prose' AND d.editor_type='novel' AND d.assembly_mode='custom' ",
                rusqlite::params![project, work_id, revision, document_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| UNAVAILABLE)?
            .ok_or(CHANGED)?;
        let mut work = manuscripts::get(&tx, project, &document)?;
        if work.id != work_id || work.revision != revision {
            return Err(CHANGED.into());
        }
        if chapter_ids.len() > work.chapters.len() {
            return Err(SELECTION.into());
        }
        let drafts = checkpoints::pending(&tx, project, actor, &work)
            .map_err(|_| "无法核对恢复草稿，请先检查当前作品的草稿。")?;
        if drafts
            .iter()
            .any(|draft| order.contains_key(draft.chapter_id.as_str()))
        {
            return Err(DRAFT.into());
        }
        tx.commit().map_err(|_| UNAVAILABLE)?;

        // Move bodies without cloning them. A missing or archived ID leaves an
        // empty slot and rejects the entire request, never a partial export.
        let mut selected = vec![None; chapter_ids.len()];
        for chapter in work.chapters {
            if !chapter.archived
                && let Some(&index) = order.get(chapter.id.as_str())
            {
                selected[index] = Some(chapter);
            }
        }
        work.chapters = selected
            .into_iter()
            .collect::<Option<_>>()
            .ok_or(SELECTION)?;
        Ok(work)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::{chapters::ChapterAction, folder::FolderGuard, save::Edit};
    use std::{fs, slice};
    use tempfile::TempDir;

    fn command() -> String {
        ids::new_id().unwrap()
    }

    fn fixture() -> (TempDir, Project, Work) {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("bindings");
        let root = temp.path().join("试写");
        fs::create_dir(&profile).unwrap();
        fs::create_dir(&root).unwrap();
        let mut project =
            Project::create(&profile, FolderGuard::open(&root).unwrap(), "合成项目").unwrap();
        let work = project.create_work("长河", &command()).unwrap();
        (temp, project, work)
    }

    fn edit(project: &mut Project, work: &Work, id: &str, action: ChapterAction) -> Work {
        project
            .edit_chapters(&work.document_id, work.revision, id, &action, &command())
            .unwrap()
            .work
    }

    fn append(project: &mut Project, work: &Work) -> Work {
        let action = ChapterAction::Create {
            title: "第一章".into(),
        };
        edit(project, work, &work.chapters.last().unwrap().id, action)
    }

    #[test]
    fn exact_saved_text_and_reordered_namesakes_are_read_only() {
        let (_temp, mut project, work) = fixture();
        let first = &work.chapters[0].id;
        let body = "　河畔。\r\n\r\n\t e\u{301} 🛶\n  \r";
        let rev = project
            .save_text(&work.document_id, work.revision, body, &command())
            .unwrap();
        let legacy = project
            .export_work(&work.id, &work.document_id, rev, slice::from_ref(first))
            .unwrap();
        assert!(!legacy.sectioned);
        assert_eq!(legacy.chapters[0].text, body);
        let two = append(&mut project, &legacy);
        let three = append(&mut project, &two);
        let ids = [three.chapters[2].id.clone(), first.clone()];
        project.db.execute_batch("PRAGMA query_only=ON").unwrap();
        let changes = project.db.total_changes();
        let result = project
            .export_work(&three.id, &three.document_id, three.revision, &ids)
            .unwrap();
        assert_eq!(result.id, three.id);
        assert_eq!(result.document_id, three.document_id);
        assert_eq!(result.title, three.title);
        assert_eq!(result.updated_at, three.updated_at);
        assert_eq!(result.revision, three.revision);
        assert!(result.sectioned);
        assert_eq!(result.chapters.len(), 2);
        assert_eq!(result.chapters[0], three.chapters[2]);
        assert_eq!(result.chapters[1], three.chapters[0]);
        assert_eq!(result.chapters[1].text, body);
        assert_eq!(project.db.total_changes(), changes);
        assert!(project.db.is_autocommit());
    }

    #[test]
    fn invalid_or_partially_missing_selection_cannot_produce_a_partial_work() {
        let (_temp, mut project, work) = fixture();
        let other = project.create_work("另一部", &command()).unwrap();
        let two = append(&mut project, &work);
        let first = &two.chapters[0].id;
        let second = &two.chapters[1].id;
        let current = edit(&mut project, &two, second, ChapterAction::Archive);
        project.db.execute_batch("PRAGMA query_only=ON").unwrap();
        let changes = project.db.total_changes();
        let read = |ids: &[String]| {
            project.export_work(&current.id, &current.document_id, current.revision, ids)
        };
        assert!(read(&[]).is_err());
        for bad in [
            String::new(),
            first.clone(),
            second.clone(),
            other.chapters[0].id.clone(),
            command(),
        ] {
            assert_eq!(read(&[first.clone(), bad]).unwrap_err(), SELECTION);
        }
        for (id, revision) in [
            ("", current.revision),
            (current.document_id.as_str(), current.revision),
            (current.id.as_str(), two.revision),
            (current.id.as_str(), current.revision + 1),
        ] {
            assert_eq!(
                project
                    .export_work(id, &current.document_id, revision, slice::from_ref(first))
                    .unwrap_err(),
                CHANGED
            );
        }
        assert!(read(slice::from_ref(first)).is_ok());
        assert!(project.db.is_autocommit());
        project.binding.title.push('改');
        assert!(
            project
                .export_work(
                    &current.id,
                    &current.document_id,
                    current.revision,
                    slice::from_ref(first)
                )
                .is_err()
        );
        assert_eq!(project.db.total_changes(), changes);
    }

    #[test]
    fn unresolved_draft_blocks_only_its_own_selection_and_remains_recoverable() {
        let (_temp, mut project, work) = fixture();
        let other = project.create_work("另一部", &command()).unwrap();
        let two = append(&mut project, &work);
        let first = &two.chapters[0].id;
        project
            .stage_checkpoint(Edit {
                document: &two.document_id,
                chapter: Some(first),
                expected: two.revision,
                text: "待处理",
                command: &command(),
            })
            .unwrap();
        project.db.execute_batch("PRAGMA query_only=ON").unwrap();
        let read = |w: &Work, id: &String| {
            project.export_work(&w.id, &w.document_id, w.revision, slice::from_ref(id))
        };
        assert_eq!(read(&two, first).unwrap_err(), DRAFT);
        assert!(read(&two, &two.chapters[1].id).is_ok());
        assert!(read(&other, &other.chapters[0].id).is_ok());
        let drafts = project.view().unwrap().drafts;
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].text, "待处理");
        assert!(drafts[0].can_restore);
    }
}
