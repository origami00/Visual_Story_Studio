//! Read-only writing totals. No body, title, path or renderer counter is trusted.
use crate::ids;
use serde::{Deserialize, Serialize};

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ActivityQuery {
    pub project_id: String,
    pub work_id: String,
    pub document_id: String,
    pub expected_revision: i64,
    pub session_start_revision: Option<i64>,
    pub day_start: i64,
    pub day_end: i64,
}
impl ActivityQuery {
    pub(crate) fn validate(&self, project: &str) -> Result<(), String> {
        let safe = serde_jcs::MAX_SAFE_INTEGER as i64;
        if self.project_id != project
            || !ids::valid_id(&self.work_id)
            || !ids::valid_id(&self.document_id)
            || !(1..=safe).contains(&self.expected_revision)
            || self
                .session_start_revision
                .is_some_and(|r| r < 1 || r > self.expected_revision)
            || self.day_start < 0
            || self.day_end > safe
            || self.day_end <= self.day_start
            || self.day_end - self.day_start > 48 * 60 * 60 * 1000
        {
            return Err("写作统计范围无效，请重新打开统计。".into());
        }
        Ok(())
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VerifiedOperation {
    pub command_id: String,
    pub command_type: String,
    pub source: String,
    pub batch_id: Option<String>,
    pub revision: i64,
    pub completed_at: i64,
    pub inserted: usize,
    pub removed: usize,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ActivityReport {
    pub schema: u8,
    pub query: ActivityQuery,
    pub day_complete: bool,
    pub session_complete: bool,
    pub operations: Vec<VerifiedOperation>,
}

/// Resolve the manuscript and all activity against a single read snapshot.
pub(crate) fn report(
    tx: &rusqlite::Transaction<'_>,
    project: &str,
    actor: &str,
    query: ActivityQuery,
) -> Result<ActivityReport, String> {
    query.validate(project)?;
    let work = crate::manuscripts::get(tx, project, &query.document_id)?;
    if work.id != query.work_id || work.revision != query.expected_revision {
        return Err("REVISION_CONFLICT".into());
    }
    let operations = crate::history::events::activity(tx, project, actor, &work, &query)?;
    Ok(ActivityReport {
        schema: 1,
        session_complete: query.session_start_revision.is_some(),
        day_complete: true,
        query,
        operations,
    })
}

// Match ECMAScript /\s/u, including BOM and excluding U+0085. Rust's
// char::is_whitespace differs on those two values.
pub(crate) fn characters(text: &str) -> usize {
    text.chars()
        .filter(|c| {
            !matches!(c,
                '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}' |
                '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' |
                '\u{205f}' | '\u{3000}' | '\u{feff}'
            )
        })
        .count()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_unicode_scalars_with_the_frontend_whitespace_contract() {
        assert_eq!(characters("甲𠮷😀e\u{301} \r\n\t\u{feff}\u{85}"), 6);
        assert_eq!(
            characters("\u{a0}\u{1680}\u{2000}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}"),
            0
        );
    }
    #[test]
    fn rejects_foreign_scopes_and_impossible_history_ranges() {
        let project = ids::new_id().unwrap();
        let query = ActivityQuery {
            project_id: project.clone(),
            work_id: ids::new_id().unwrap(),
            document_id: ids::new_id().unwrap(),
            expected_revision: 3,
            session_start_revision: Some(1),
            day_start: 100,
            day_end: 86_400_100,
        };
        assert!(query.validate(&project).is_ok());
        assert!(query.validate(&ids::new_id().unwrap()).is_err());
        let mut bad = query.clone();
        bad.session_start_revision = Some(4);
        assert!(bad.validate(&project).is_err());
        bad = query.clone();
        bad.day_end = bad.day_start;
        assert!(bad.validate(&project).is_err());
        bad = query;
        bad.day_start = i64::MIN;
        assert!(bad.validate(&project).is_err());
    }
}

pub(crate) mod payloads;
#[cfg(test)]
#[path = "writing_activity/scale_tests.rs"]
mod scale_tests;
