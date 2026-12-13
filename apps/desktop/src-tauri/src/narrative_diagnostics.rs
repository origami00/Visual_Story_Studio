//! Read-only observations of saved facts. No automatic writing or quality grade.
mod alignment;
mod clue_sequences;
mod facts;
mod rules;
#[cfg(test)]
mod tests;
use crate::{ids, save::sql_error as sql};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
const RULESET: &str = "vss.narrative_observations.v2";
const INVALID: &str = "COMMAND_INVALID";
const MISSING: &str = "TARGET_NOT_FOUND";
const CORRUPT: &str = "已保存叙事事实的校验失败。请保留项目并核对原始记录。";
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Location {
    pub kind: String,
    pub id: String,
    pub project_id: String,
    pub work_id: String,
    pub archived: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clue_id: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Evidence {
    key: String,
    label: String,
    facts: Vec<String>,
    location: Location,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Finding {
    id: String,
    rule: String,
    domain: String,
    title: String,
    observation: String,
    question: String,
    evidence: Vec<Evidence>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Source {
    domain: String,
    status: String,
    message: String,
    records: usize,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Summary {
    label: String,
    value: usize,
    meaning: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Report {
    project_id: String,
    document_id: String,
    work_id: String,
    work_title: String,
    ruleset: String,
    snapshot: String,
    checked_at: i64,
    sources: Vec<Source>,
    summary: Vec<Summary>,
    findings: Vec<Finding>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Recheck {
    pub project_id: String,
    document_id: String,
    work_id: String,
    snapshot: String,
    finding_id: String,
    target_key: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Checked {
    report: Report,
    status: &'static str,
    location: Option<Location>,
}
struct Builder {
    project: String,
    work: String,
    findings: Vec<Finding>,
    summary: Vec<Summary>,
}
struct Rule {
    key: &'static str,
    domain: &'static str,
    title: &'static str,
    question: &'static str,
}
impl Builder {
    fn location(&self, kind: &str, id: &str) -> Location {
        Location {
            kind: kind.into(),
            id: id.into(),
            project_id: self.project.clone(),
            work_id: self.work.clone(),
            archived: false,
            node_id: None,
            event_id: None,
            character_id: None,
            series_id: None,
            clue_id: None,
        }
    }
    fn evidence(&self, label: &str, facts: Vec<String>, location: Location) -> Evidence {
        Evidence {
            key: format!(
                "{}:{}:{}",
                location.kind,
                location.id,
                location.node_id.as_deref().unwrap_or("")
            ),
            label: label.into(),
            facts,
            location,
        }
    }
    fn observe(&mut self, rule: Rule, id: &str, observation: String, evidence: Vec<Evidence>) {
        self.findings.push(Finding {
            id: format!("{}:{id}", rule.key),
            rule: rule.key.into(),
            domain: rule.domain.into(),
            title: rule.title.into(),
            observation,
            question: rule.question.into(),
            evidence,
        })
    }
    fn count(&mut self, label: &str, value: usize, meaning: &str) {
        self.summary.push(Summary {
            label: label.into(),
            value,
            meaning: meaning.into(),
        })
    }
}
fn table(db: &Connection, name: &str) -> Result<bool, String> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1)",
        [name],
        |r| r.get(0),
    )
    .map_err(sql)
}
fn context(db: &Connection, project: &str, document: &str, work: &str) -> Result<String, String> {
    if ![project, document, work].iter().all(|id| ids::valid_id(id)) {
        return Err(INVALID.into());
    }
    let has_archive: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('works') WHERE name='archived_at')",
            [],
            |r| r.get(0),
        )
        .map_err(sql)?;
    if has_archive && db.query_row("SELECT EXISTS(SELECT 1 FROM works WHERE id=?1 AND project_id=?2 AND archived_at IS NOT NULL)",params![work,project],|r|r.get::<_,bool>(0)).map_err(sql)? {return Err(MISSING.into())}
    db.query_row("SELECT w.name FROM works w JOIN projects p ON p.id=w.project_id JOIN documents d ON d.work_id=w.id WHERE p.id=?1 AND w.id=?2 AND d.id=?3 AND p.deleted_at IS NULL AND w.deleted_at IS NULL AND d.deleted_at IS NULL AND d.status<>'archived'",params![project,work,document],|r|r.get(0)).map_err(|_|MISSING.into())
}
fn source<T: Serialize>(
    domain: &str,
    available: bool,
    read: impl FnOnce() -> Result<T, String>,
    out: &mut Vec<Source>,
) -> Option<Value> {
    if !available {
        out.push(Source {
            domain: domain.into(),
            status: "unavailable".into(),
            message: "此项目格式尚未提供这一类事实，本次没有检查。".into(),
            records: 0,
        });
        return None;
    }
    match read().and_then(|v| serde_json::to_value(v).map_err(|_| CORRUPT.into())) {
        Ok(v) => {
            out.push(Source {
                domain: domain.into(),
                status: "ready".into(),
                message: "使用当前已保存的事实。".into(),
                records: 0,
            });
            Some(v)
        }
        Err(_) => {
            out.push(Source {
                domain: domain.into(),
                status: "invalid".into(),
                message: "这一类事实未通过原生校验，本次没有用空数据代替。请先核对原始模块。"
                    .into(),
                records: 0,
            });
            None
        }
    }
}
pub(crate) fn read(
    db: &Connection,
    project: &str,
    document: &str,
    work: &str,
) -> Result<Report, String> {
    let tx = db.unchecked_transaction().map_err(sql)?;
    let title = context(&tx, project, document, work)?;
    let mut sources = vec![];
    let structure = source(
        "structure",
        tx.query_row("SELECT count(*)=3 FROM pragma_table_info('works') WHERE name IN ('structure_template_id','archived_at','revision')",[],|r|r.get::<_,bool>(0)).map_err(sql)?,
        || crate::project::structure::diagnostic_view(&tx, project, document, work),
        &mut sources,
    );
    let events = source(
        "events",
        table(&tx, "event_work_links")?,
        || crate::events::diagnostic_view(&tx, project),
        &mut sources,
    );
    let arcs = source(
        "arcs",
        table(&tx, "character_arcs")?,
        || crate::character_arcs::diagnostic_view(&tx, project, work),
        &mut sources,
    );
    let curves = source(
        "curves",
        table(&tx, "curve_series")?,
        || crate::curves::diagnostic_view(&tx, project, document, work),
        &mut sources,
    );
    let usage = source(
        "alignment",
        crate::presentations::available(&tx)?,
        || crate::presentations::diagnostic_view(&tx, project, document),
        &mut sources,
    );
    let fingerprint = json!({"ruleset":RULESET,"project":project,"work":work,"document":document,"title":title,"structure":structure,"events":events,"arcs":arcs,"curves":curves,"usage":usage,"sources":sources});
    let snapshot = format!(
        "{:x}",
        Sha256::digest(serde_jcs::to_vec(&fingerprint).map_err(|_| CORRUPT)?)
    );
    let mut builder = Builder {
        project: project.into(),
        work: work.into(),
        findings: vec![],
        summary: vec![],
    };
    if let Some(v) = &structure {
        rules::structure(&mut builder, facts::decode(v)?)?;
        sources[0].records = v["nodes"].as_array().ok_or(CORRUPT)?.len()
    }
    let event_facts = events
        .as_ref()
        .map(facts::decode::<facts::Events>)
        .transpose()?;
    if let Some(v) = event_facts.as_ref() {
        rules::events(&mut builder, v)?;
        sources[1].records = v.events.len()
    }
    let arc_facts = arcs
        .as_ref()
        .map(facts::decode::<facts::Arcs>)
        .transpose()?;
    if let Some(data) = &arc_facts {
        sources[2].records = data.arcs.len() + data.changes.len();
        rules::arcs(&mut builder, data, event_facts.as_ref())?
    }
    let curve_facts = curves
        .as_ref()
        .map(facts::decode::<facts::Curves>)
        .transpose()?;
    if let Some(data) = &curve_facts {
        sources[3].records = data.series.len();
        rules::curves(&mut builder, data)?
    }
    if let Some(v) = &usage {
        let data: facts::Usage = facts::decode(v)?;
        sources[4].records = data
            .presentations
            .iter()
            .filter(|p| p.work_id == work)
            .count()
            + data
                .scene_characters
                .iter()
                .filter(|p| p.work_id == work)
                .count();
        alignment::observe(
            &mut builder,
            &data,
            arc_facts.as_ref(),
            curve_facts.as_ref(),
        )?
    }
    if builder.findings.len() > 20_000 {
        return Err("本次可核对条目超过两万项，请先在原始模块按作品整理后再检查。".into());
    }
    let mut seen = HashSet::new();
    if builder
        .findings
        .iter()
        .any(|f| !seen.insert(&f.id) || f.evidence.is_empty())
    {
        return Err(CORRUPT.into());
    }
    let report = Report {
        project_id: project.into(),
        document_id: document.into(),
        work_id: work.into(),
        work_title: title,
        ruleset: RULESET.into(),
        snapshot,
        checked_at: ids::now_ms(),
        sources,
        summary: builder.summary,
        findings: builder.findings,
    };
    tx.commit().map_err(sql)?;
    Ok(report)
}
pub(crate) fn recheck(
    db: &Connection,
    project: &str,
    request: &Recheck,
) -> Result<Checked, String> {
    if project != request.project_id
        || request.snapshot.len() != 64
        || !request
            .snapshot
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || request.finding_id.len() > 256
        || request.target_key.len() > 128
    {
        return Err(INVALID.into());
    }
    let report = read(db, project, &request.document_id, &request.work_id)?;
    let finding = report.findings.iter().find(|f| f.id == request.finding_id);
    let evidence = finding.and_then(|f| f.evidence.iter().find(|e| e.key == request.target_key));
    let (status, location) = if finding.is_none() {
        ("resolved", None)
    } else if report.snapshot != request.snapshot {
        ("changed", None)
    } else {
        ("current", Some(evidence.ok_or(INVALID)?.location.clone()))
    };
    Ok(Checked {
        report,
        status,
        location,
    })
}
