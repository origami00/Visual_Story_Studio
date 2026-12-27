//! Read-only projections from a separately verified preservation copy. The
//! Windows adapter supplies native registration and full bundle proof; paths,
//! Project IDs and this reader never grant activation or business write access.
pub(crate) mod compare;
pub(crate) mod media;

use crate::{
    ids, manuscripts, save::sql_error, screenplay, screenplay_history, snapshots, variants,
};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
const INVALID: &str = "RECOVERY_COPY_INVALID";
const LIMIT: usize = 64;
const PAGE_UNITS: usize = 8192;
const MAX_TEXT: usize = 64 * 1024 * 1024;
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Target {
    Novel {
        work_id: String,
        document_id: String,
    },
    Screenplay {
        work_id: String,
        document_id: String,
    },
    Variant {
        work_id: String,
        node_id: String,
        variant_id: String,
    },
}
impl Target {
    fn subject(&self) -> (&str, &str) {
        match self {
            Self::Novel { document_id, .. } | Self::Screenplay { document_id, .. } => {
                ("document", document_id)
            }
            Self::Variant { variant_id, .. } => ("content_variant", variant_id),
        }
    }
    fn work(&self) -> &str {
        match self {
            Self::Novel { work_id, .. }
            | Self::Screenplay { work_id, .. }
            | Self::Variant { work_id, .. } => work_id,
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct State {
    pub target: Target,
    pub history_id: Option<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Selection {
    pub state: State,
    pub unit_id: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CatalogEntry {
    pub cursor: String,
    pub label: String,
    pub kind: String,
    pub archived: bool,
    pub target: Option<Target>,
    pub diagnostic: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Catalog {
    pub items: Vec<CatalogEntry>,
    pub next_after: Option<String>,
    pub retained_documents: i64,
    pub retained_variants: i64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Unit {
    pub id: String,
    pub label: String,
    pub archived: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Units {
    pub items: Vec<Unit>,
    pub next_after: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Version {
    pub id: String,
    pub number: i64,
    pub kind: String,
    pub label: String,
    pub next_unit_id: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Versions {
    pub items: Vec<Version>,
    pub next_before: Option<i64>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TextPage {
    pub title: String,
    pub text: String,
    pub sha256: String,
    pub bytes: usize,
    pub utf16_units: usize,
    pub start: usize,
    pub end: usize,
    pub next_start: Option<usize>,
}
pub(crate) struct Text {
    pub title: String,
    pub text: String,
    revision: i64,
}
pub(crate) struct Reader<'a> {
    db: &'a Connection,
    project: &'a str,
    has_archive: bool,
}
impl<'a> Reader<'a> {
    pub fn new(db: &'a Connection, project: &'a str) -> Result<Self, String> {
        let readonly = db.is_readonly(rusqlite::MAIN_DB).map_err(sql_error)?;
        let query_only: bool = db
            .pragma_query_value(None, "query_only", |r| r.get(0))
            .map_err(sql_error)?;
        let own:bool=db.query_row("SELECT (SELECT count(*) FROM projects)=1 AND EXISTS(SELECT 1 FROM projects WHERE id=?1 AND deleted_at IS NULL)",[project],|r|r.get(0)).map_err(sql_error)?;
        if !readonly || !query_only || !ids::valid_id(project) || !own {
            return Err(INVALID.into());
        }
        let has_archive: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('works') WHERE name='archived_at')",
                [],
                |r| r.get(0),
            )
            .map_err(sql_error)?;
        Ok(Self {
            db,
            project,
            has_archive,
        })
    }
    fn validate(&self, target: &Target) -> Result<(), String> {
        if !ids::valid_id(target.work()) || !ids::valid_id(target.subject().1) {
            return Err(INVALID.into());
        }
        let valid:bool=match target {
   Target::Novel{document_id,..}|Target::Screenplay{document_id,..}=>self.db.query_row("SELECT EXISTS(SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id WHERE d.id=?1 AND w.id=?2 AND w.project_id=?3 AND d.deleted_at IS NULL AND w.deleted_at IS NULL)",params![document_id,target.work(),self.project],|r|r.get(0)),
   Target::Variant{node_id,variant_id,..}=>self.db.query_row("SELECT EXISTS(SELECT 1 FROM content_variants v JOIN story_nodes n ON n.id=v.node_id JOIN works w ON w.id=n.work_id WHERE v.id=?1 AND n.id=?2 AND w.id=?3 AND w.project_id=?4 AND v.deleted_at IS NULL AND n.deleted_at IS NULL AND w.deleted_at IS NULL)",params![variant_id,node_id,target.work(),self.project],|r|r.get(0)),
  }.map_err(sql_error)?;
        if !valid {
            return Err("COMMAND_PERMISSION_DENIED".into());
        }
        Ok(())
    }
    pub fn catalog(&self, after: Option<&str>) -> Result<Catalog, String> {
        if after.is_some_and(|s| s.len() > 40) {
            return Err(INVALID.into());
        }
        let sql = "SELECT * FROM (SELECT 'd:'||d.id AS cursor,w.id,d.id,NULL AS node_id,d.title,d.editor_type,w.archived_at IS NOT NULL AS archived,(d.document_type IN('notes','novel') AND d.format='prose' AND d.editor_type='novel' AND d.assembly_mode='custom') OR (d.document_type='screenplay' AND d.format='screenplay' AND d.editor_type='screenplay' AND d.assembly_mode='custom') AS supported FROM documents d JOIN works w ON w.id=d.work_id WHERE w.project_id=?1 AND w.deleted_at IS NULL AND d.deleted_at IS NULL UNION ALL SELECT 'v:'||v.id,w.id,v.id,n.id,v.name,'variant',w.archived_at IS NOT NULL,(v.variant_type='novel' AND v.editor_type='novel' AND v.status IN('draft','active')) FROM content_variants v JOIN story_nodes n ON n.id=v.node_id JOIN works w ON w.id=n.work_id WHERE w.project_id=?1 AND w.deleted_at IS NULL AND v.deleted_at IS NULL AND n.deleted_at IS NULL) WHERE (?2 IS NULL OR cursor>?2) ORDER BY cursor LIMIT 65";
        let sql = if self.has_archive {
            sql.to_owned()
        } else {
            sql.replace("w.archived_at IS NOT NULL", "0")
        };
        let mut query = self.db.prepare(&sql).map_err(sql_error)?;
        let mut rows = query
            .query(params![self.project, after])
            .map_err(sql_error)?;
        let mut items = vec![];
        while let Some(row) = rows.next().map_err(sql_error)? {
            let cursor: String = row.get(0).map_err(sql_error)?;
            let work_id: String = row.get(1).map_err(sql_error)?;
            let id: String = row.get(2).map_err(sql_error)?;
            let node: Option<String> = row.get(3).map_err(sql_error)?;
            let label: String = row.get(4).map_err(sql_error)?;
            let kind: String = row.get(5).map_err(sql_error)?;
            let archived: bool = row.get(6).map_err(sql_error)?;
            let supported: bool = row.get(7).map_err(sql_error)?;
            if !ids::valid_id(&work_id) || !ids::valid_id(&id) {
                return Err(INVALID.into());
            }
            let diagnostic = if !supported || (!self.has_archive && kind != "novel") {
                Some("此格式尚未提供核验文本投影；保全副本内容仍完整保留。".into())
            } else if archived && kind != "novel" {
                Some("此归档格式尚未提供核验文本投影；请保留完整副本。".into())
            } else {
                None
            };
            let target = if diagnostic.is_some() {
                None
            } else {
                Some(match kind.as_str() {
                    "novel" => Target::Novel {
                        work_id,
                        document_id: id,
                    },
                    "screenplay" => Target::Screenplay {
                        work_id,
                        document_id: id,
                    },
                    "variant" => Target::Variant {
                        work_id,
                        node_id: node.filter(|n| ids::valid_id(n)).ok_or(INVALID)?,
                        variant_id: id,
                    },
                    _ => return Err(INVALID.into()),
                })
            };
            items.push(CatalogEntry {
                cursor,
                label,
                kind,
                archived,
                target,
                diagnostic,
            });
        }
        let more = items.len() > LIMIT;
        items.truncate(LIMIT);
        let next_after = more.then(|| items.last().unwrap().cursor.clone());
        let(retained_documents,retained_variants)=self.db.query_row("SELECT(SELECT count(*) FROM documents d JOIN works w ON w.id=d.work_id WHERE w.project_id=?1 AND (d.deleted_at IS NOT NULL OR w.deleted_at IS NOT NULL)),(SELECT count(*) FROM content_variants v JOIN story_nodes n ON n.id=v.node_id JOIN works w ON w.id=n.work_id WHERE w.project_id=?1 AND (v.deleted_at IS NOT NULL OR n.deleted_at IS NOT NULL OR w.deleted_at IS NOT NULL))",[self.project],|r|Ok((r.get(0)?,r.get(1)?))).map_err(sql_error)?;
        Ok(Catalog {
            items,
            next_after,
            retained_documents,
            retained_variants,
        })
    }
    fn novel(&self, work: &str, document: &str) -> Result<manuscripts::Work, String> {
        let result = manuscripts::get_preserved(self.db, self.project, document)?;
        if result.id != work {
            return Err(INVALID.into());
        }
        Ok(result)
    }
    fn script(
        &self,
        state: &State,
        work: &str,
        document: &str,
    ) -> Result<screenplay::Snapshot, String> {
        let result = if let Some(history) = &state.history_id {
            screenplay_history::history_version(self.db, self.project, work, document, history)?
                .snapshot
        } else {
            screenplay::get(self.db, self.project, document)?
        };
        if result.work_id != work {
            return Err(INVALID.into());
        }
        Ok(result)
    }
    fn variant(&self, state: &State, work: &str, id: &str) -> Result<variants::Variant, String> {
        if let Some(history) = &state.history_id {
            Ok(variants::history_version(self.db, self.project, work, id, history)?.snapshot)
        } else {
            variants::get(self.db, self.project, work, id)
        }
    }
    fn unit_key(target: &Target, key: &str) -> bool {
        if matches!(target, Target::Screenplay { .. }) {
            screenplay::valid_line_key(key)
        } else {
            ids::valid_id(key)
        }
    }
    pub fn units(&self, state: &State, after: Option<&str>) -> Result<Units, String> {
        self.validate(&state.target)?;
        if after.is_some_and(|id| !Self::unit_key(&state.target, id)) {
            return Err(INVALID.into());
        }
        let all: Vec<Unit> = match &state.target {
            Target::Novel {
                work_id,
                document_id,
            } => {
                let work = self.novel(work_id, document_id)?;
                let only = if let Some(history) = &state.history_id {
                    let chapter:String=self.db.query_row("SELECT json_extract(operation_summary,'$.chapterId') FROM revisions WHERE id=?1 AND project_id=?2 AND subject_type='document' AND subject_id=?3",params![history,self.project,document_id],|r|r.get(0)).map_err(sql_error)?;
                    snapshots::preview(self.db, self.project, &work, &chapter, history)?;
                    Some(chapter)
                } else {
                    None
                };
                work.chapters
                    .into_iter()
                    .filter(|c| only.as_ref().is_none_or(|id| id == &c.id))
                    .map(|c| Unit {
                        id: c.id,
                        label: c.title,
                        archived: c.archived,
                    })
                    .collect()
            }
            Target::Screenplay {
                work_id,
                document_id,
            } => self
                .script(state, work_id, document_id)?
                .lines
                .into_iter()
                .map(|line| Unit {
                    id: line.key,
                    label: format!(
                        "{} · {}",
                        line.kind,
                        line.text.chars().take(32).collect::<String>()
                    ),
                    archived: false,
                })
                .collect(),
            Target::Variant {
                work_id,
                variant_id,
                ..
            } => {
                let v = self.variant(state, work_id, variant_id)?;
                vec![Unit {
                    id: v.id,
                    label: v.name,
                    archived: false,
                }]
            }
        };
        let start = if let Some(after) = after {
            all.iter().position(|u| u.id == after).ok_or(INVALID)? + 1
        } else {
            0
        };
        let more = all.len().saturating_sub(start) > LIMIT;
        let items: Vec<_> = all.into_iter().skip(start).take(LIMIT).collect();
        let next_after = more.then(|| items.last().unwrap().id.clone());
        Ok(Units { items, next_after })
    }
    pub fn versions(&self, target: &Target, before: Option<i64>) -> Result<Versions, String> {
        self.validate(target)?;
        if before.is_some_and(|n| n < 1) {
            return Err(INVALID.into());
        }
        let (subject, id) = target.subject();
        let novel = matches!(target, Target::Novel { .. });
        let mut query = self.db.prepare(
            "SELECT id,revision_number,revision_kind,
                    CASE WHEN json_valid(operation_summary) THEN json_extract(operation_summary,'$.name') END,
                    CASE WHEN json_valid(operation_summary) THEN json_extract(operation_summary,'$.chapterId') END
             FROM revisions
             WHERE environment_id='development' AND project_id=?1 AND subject_type=?2 AND subject_id=?3
               AND snapshot_scope='aggregate' AND integrity_status='verified'
               AND snapshot_json IS NOT NULL AND snapshot_hash IS NOT NULL
               AND (?4 IS NULL OR revision_number<?4)
               AND (?5=0 OR CASE WHEN json_valid(operation_summary)
                                 THEN json_extract(operation_summary,'$.schema')='vss.chapter_history.v1' END)
             ORDER BY revision_number DESC LIMIT 65",
        ).map_err(sql_error)?;
        let mut items = query
            .query_map(params![self.project, subject, id, before, novel], |r| {
                Ok(Version {
                    id: r.get(0)?,
                    number: r.get(1)?,
                    kind: r.get(2)?,
                    label: r
                        .get::<_, Option<String>>(3)?
                        .unwrap_or_else(|| "正文记录".into()),
                    next_unit_id: r.get(4)?,
                })
            })
            .map_err(sql_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sql_error)?;
        if items.iter().any(|v| {
            !ids::valid_id(&v.id) || !(1..=serde_jcs::MAX_SAFE_INTEGER as i64).contains(&v.number)
        }) {
            return Err(INVALID.into());
        }
        let more = items.len() > LIMIT;
        items.truncate(LIMIT);
        let next_before = more.then(|| items.last().unwrap().number);
        Ok(Versions { items, next_before })
    }
    pub fn text(&self, selection: &Selection) -> Result<Text, String> {
        self.validate(&selection.state.target)?;
        if !Self::unit_key(&selection.state.target, &selection.unit_id) {
            return Err(INVALID.into());
        }
        let state = &selection.state;
        let text = match &state.target {
            Target::Novel {
                work_id,
                document_id,
            } => {
                let work = self.novel(work_id, document_id)?;
                let chapter = work
                    .chapters
                    .iter()
                    .find(|c| c.id == selection.unit_id)
                    .ok_or(INVALID)?;
                let text = if let Some(history) = &state.history_id {
                    snapshots::preview(self.db, self.project, &work, &chapter.id, history)?
                } else {
                    chapter.text.clone()
                };
                Text {
                    title: format!("{} · {}", work.title, chapter.title),
                    text,
                    revision: work.revision,
                }
            }
            Target::Screenplay {
                work_id,
                document_id,
            } => {
                let script = self.script(state, work_id, document_id)?;
                let line = script
                    .lines
                    .iter()
                    .find(|l| l.key == selection.unit_id)
                    .ok_or(INVALID)?;
                Text {
                    title: format!("{} · {}", script.title, line.kind),
                    text: line.text.clone(),
                    revision: script.revision,
                }
            }
            Target::Variant {
                work_id,
                node_id,
                variant_id,
            } => {
                let v = self.variant(state, work_id, variant_id)?;
                if selection.unit_id != v.id || v.node_id != *node_id {
                    return Err(INVALID.into());
                }
                Text {
                    title: v.name,
                    text: v.text,
                    revision: v.revision,
                }
            }
        };
        if text.text.len() > MAX_TEXT {
            return Err("RECOVERY_TEXT_BUDGET".into());
        }
        Ok(text)
    }
}
pub(crate) fn page(text: &Text, start: usize) -> Result<TextPage, String> {
    page_body(&text.title, &text.text, start)
}

// History packages have verified blobs rather than live document revisions.
// Paginate their borrowed text without fabricating a revision or cloning the blob.
pub(crate) fn page_body(title: &str, body: &str, start: usize) -> Result<TextPage, String> {
    let mut offset = 0;
    let mut begin = None;
    let mut end = body.len();
    let mut count = start;
    for (index, c) in body.char_indices() {
        if offset == start {
            begin = Some(index)
        }
        if offset >= start.saturating_add(PAGE_UNITS) {
            end = index;
            count = offset;
            break;
        }
        offset += c.len_utf16();
        count = offset;
    }
    if start == offset && start == body.encode_utf16().count() {
        begin = Some(body.len())
    }
    let begin = begin.ok_or(INVALID)?;
    // Never paginate in the middle of a CRLF pair; moving the end forward keeps
    // all source bytes and exposes the next valid UTF-16 offset explicitly.
    if end < body.len()
        && end > 0
        && body.as_bytes()[end - 1] == b'\r'
        && body.as_bytes()[end] == b'\n'
    {
        end += 1;
        count += 1
    }
    if begin > 0
        && begin < body.len()
        && body.as_bytes()[begin - 1] == b'\r'
        && body.as_bytes()[begin] == b'\n'
    {
        return Err(INVALID.into());
    }
    Ok(TextPage {
        title: title.to_owned(),
        text: body[begin..end].into(),
        sha256: format!("{:x}", Sha256::digest(body.as_bytes())),
        bytes: body.len(),
        utf16_units: body.encode_utf16().count(),
        start,
        end: count,
        next_start: (end < body.len()).then_some(count),
    })
}
#[cfg(test)]
#[path = "recovery_read_tests.rs"]
mod tests;
