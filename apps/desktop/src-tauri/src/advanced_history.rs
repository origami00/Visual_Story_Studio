//! Trusted merge inputs and append-only application over existing D03/D10.
//! Preview plans are recomputed from the database; they are not another store.
use crate::{
    ids,
    manuscripts::{self, Work},
    merge_engine::{self, Choice, Merge},
    save::{Command, Effect, sql_error},
    snapshots::{self, Capture},
    variants::{self, Variant},
};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
const INVALID: &str = "MERGE_INVALID";
const CONFLICT: &str = "REVISION_CONFLICT";
const PAGE: usize = 64;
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
        chapter_id: String,
        expected_revision: i64,
    },
    Variant {
        work_id: String,
        node_id: String,
        variant_id: String,
        expected_revision: i64,
        expected_block_revision: i64,
        copy_on_write: bool,
    },
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Source {
    Novel {
        document_id: String,
        chapter_id: String,
        history_id: String,
    },
    Variant {
        variant_id: String,
        history_id: String,
    },
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Selection {
    pub project_id: String,
    pub target: Target,
    pub base: Source,
    pub incoming: Source,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SourceOption {
    pub reference: Source,
    pub label: String,
    pub number: i64,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VariantOption {
    pub id: String,
    pub name: String,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Sources {
    pub options: Vec<SourceOption>,
    pub variants: Vec<VariantOption>,
    pub next_before: Option<i64>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SourceRequest {
    pub project_id: String,
    pub target: Target,
    pub source_variant_id: Option<String>,
    pub before_number: Option<i64>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Info {
    pub label: String,
    pub sha256: String,
    pub bytes: usize,
    pub utf16_units: usize,
    pub number: Option<i64>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Core {
    pub schema: String,
    pub selection: Selection,
    pub current: Info,
    pub base: Info,
    pub incoming: Info,
    pub merge: Merge,
    pub lineage_note: String,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Plan {
    #[serde(flatten)]
    pub core: Core,
    pub plan_hash: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReviewRequest {
    pub selection: Selection,
    pub plan_hash: String,
    pub choices: Vec<Choice>,
    pub confirmed_lineage: bool,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Review {
    pub plan_hash: String,
    pub result_hash: String,
    pub review_hash: String,
    pub text: String,
    pub bytes: usize,
    pub utf16_units: usize,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Commit {
    pub review: ReviewRequest,
    pub review_hash: String,
    pub command_id: String,
    pub confirmed_preview: bool,
}
#[derive(Clone, Debug, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Outcome {
    Novel { work: Work, chapter_id: String },
    Variant { variant: Variant },
}
enum Current {
    Novel(Work, String),
    Variant(Variant),
}
impl Target {
    fn work(&self) -> &str {
        match self {
            Self::Novel { work_id, .. } | Self::Variant { work_id, .. } => work_id,
        }
    }
    fn id(&self) -> (&str, &str) {
        match self {
            Self::Novel { document_id, .. } => ("document", document_id),
            Self::Variant { variant_id, .. } => ("content_variant", variant_id),
        }
    }
    fn expected(&self) -> i64 {
        match self {
            Self::Novel {
                expected_revision, ..
            }
            | Self::Variant {
                expected_revision, ..
            } => *expected_revision,
        }
    }
    fn current(&self, db: &Connection, project: &str, check: bool) -> Result<Current, String> {
        if !ids::valid_id(self.work())
            || !ids::valid_id(self.id().1)
            || !(1..serde_jcs::MAX_SAFE_INTEGER as i64).contains(&self.expected())
        {
            return Err(INVALID.into());
        }
        match self {
            Self::Novel {
                work_id,
                document_id,
                chapter_id,
                expected_revision,
            } => {
                let active:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM documents WHERE id=?1 AND deleted_at IS NULL AND status<>'archived' AND editor_type='novel' AND format='prose' AND document_type IN('notes','novel'))",[document_id],|r|r.get(0)).map_err(sql_error)?;
                if !active {
                    return Err("TARGET_NOT_FOUND".into());
                }
                let work = manuscripts::get(db, project, document_id)?;
                if &work.id != work_id {
                    return Err("COMMAND_PERMISSION_DENIED".into());
                }
                crate::save::selected(&work, Some(chapter_id))?;
                if check && work.revision != *expected_revision {
                    return Err(CONFLICT.into());
                }
                Ok(Current::Novel(work, chapter_id.clone()))
            }
            Self::Variant {
                work_id,
                node_id,
                variant_id,
                expected_revision,
                expected_block_revision,
                ..
            } => {
                let v = variants::get(db, project, work_id, variant_id)?;
                if &v.node_id != node_id {
                    return Err("COMMAND_PERMISSION_DENIED".into());
                }
                if check
                    && (v.revision != *expected_revision
                        || v.block_revision != *expected_block_revision)
                {
                    return Err(CONFLICT.into());
                }
                Ok(Current::Variant(v))
            }
        }
    }
}
impl Current {
    fn text(&self) -> Result<&str, String> {
        match self {
            Self::Novel(work, chapter) => Ok(&crate::save::selected(work, Some(chapter))?.text),
            Self::Variant(v) => Ok(&v.text),
        }
    }
    fn label(&self) -> Result<String, String> {
        match self {
            Self::Novel(w, c) => Ok(format!(
                "{} · {} · 修订 {}",
                w.title,
                crate::save::selected(w, Some(c))?.title,
                w.revision
            )),
            Self::Variant(v) => Ok(format!("{} · 修订 {}", v.name, v.revision)),
        }
    }
    fn revision(&self) -> i64 {
        match self {
            Self::Novel(w, _) => w.revision,
            Self::Variant(v) => v.revision,
        }
    }
    fn outcome(self) -> Outcome {
        match self {
            Self::Novel(work, chapter_id) => Outcome::Novel { work, chapter_id },
            Self::Variant(variant) => Outcome::Variant { variant },
        }
    }
}
fn digest(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
fn seal(value: &impl Serialize) -> Result<String, String> {
    serde_jcs::to_vec(value)
        .map(|bytes| format!("{:x}", Sha256::digest(bytes)))
        .map_err(|_| INVALID.into())
}
fn info(text: &str, label: String, number: Option<i64>) -> Info {
    Info {
        label,
        sha256: digest(text),
        bytes: text.len(),
        utf16_units: text.encode_utf16().count(),
        number,
    }
}
fn related(db: &Connection, base: &str, target: &str) -> Result<bool, String> {
    db.query_row("WITH RECURSIVE lineage(id) AS(SELECT ?1 UNION SELECT r.target_variant_id FROM variant_relations r JOIN lineage l ON l.id=r.source_variant_id WHERE r.relation_type IN('derived_from','copied_from','translated_from')) SELECT EXISTS(SELECT 1 FROM lineage WHERE id=?2)",params![base,target],|r|r.get(0)).map_err(sql_error)
}
fn source(
    db: &Connection,
    project: &str,
    target: &Target,
    current: &Current,
    reference: &Source,
) -> Result<(String, Info), String> {
    match (target, current, reference) {
        (
            Target::Novel {
                document_id,
                chapter_id,
                ..
            },
            Current::Novel(work, _),
            Source::Novel {
                document_id: doc,
                chapter_id: chapter,
                history_id,
            },
        ) => {
            if doc != document_id || chapter != chapter_id {
                return Err("COMMAND_PERMISSION_DENIED".into());
            }
            let text = snapshots::preview(db, project, work, chapter, history_id)?;
            let (number,name,document_revision):(i64,String,i64)=db.query_row("SELECT revision_number,json_extract(operation_summary,'$.name'),json_extract(operation_summary,'$.documentRevision') FROM revisions WHERE id=?1",[history_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(sql_error)?;
            if document_revision > work.revision {
                return Err("HISTORY_INVALID".into());
            }
            let metadata = info(
                &text,
                format!("{} · 第 {} 次记录", name, number),
                Some(number),
            );
            Ok((text, metadata))
        }
        (
            Target::Variant { work_id, .. },
            Current::Variant(_),
            Source::Variant {
                variant_id,
                history_id,
            },
        ) => {
            let version = variants::history_version(db, project, work_id, variant_id, history_id)?;
            if version.snapshot.revision > variants::get(db, project, work_id, variant_id)?.revision
            {
                return Err("HISTORY_INVALID".into());
            }
            let text = version.snapshot.text;
            let metadata = info(
                &text,
                format!("{} · 第 {} 次记录", version.snapshot.name, version.number),
                Some(version.number),
            );
            Ok((text, metadata))
        }
        _ => Err("COMMAND_PERMISSION_DENIED".into()),
    }
}
pub(crate) fn sources(
    db: &Connection,
    project: &str,
    request: &SourceRequest,
) -> Result<Sources, String> {
    if request.project_id != project {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    let _ = request.target.current(db, project, true)?;
    let (subject, subject_id, chapter) = match &request.target {
        Target::Novel {
            document_id,
            chapter_id,
            ..
        } => {
            if request.source_variant_id.is_some() {
                return Err(INVALID.into());
            }
            ("document", document_id.as_str(), Some(chapter_id.as_str()))
        }
        Target::Variant {
            variant_id,
            work_id,
            ..
        } => {
            let id = request.source_variant_id.as_deref().unwrap_or(variant_id);
            variants::get(db, project, work_id, id)?;
            ("content_variant", id, None)
        }
    };
    if request.before_number.is_some_and(|n| n < 1) {
        return Err(INVALID.into());
    }
    let mut query=db.prepare("SELECT id,revision_number,operation_summary FROM revisions WHERE environment_id='development' AND project_id=?1 AND subject_type=?2 AND subject_id=?3 AND (?4 IS NULL OR revision_number<?4) AND (?5 IS NULL OR CASE WHEN json_valid(operation_summary) THEN json_extract(operation_summary,'$.chapterId') END=?5) ORDER BY revision_number DESC LIMIT 65").map_err(sql_error)?;
    let records = query
        .query_map(
            params![project, subject, subject_id, request.before_number, chapter],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            },
        )
        .map_err(sql_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_error)?;
    let has_more = records.len() > PAGE;
    let mut options = vec![];
    for (id, number, summary) in records.into_iter().take(PAGE) {
        if !ids::valid_id(&id) {
            return Err("HISTORY_INVALID".into());
        }
        let name = summary
            .as_deref()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .and_then(|v| v["name"].as_str().map(str::to_owned))
            .unwrap_or_else(|| "正文记录".into());
        let reference = if let Some(chapter) = chapter {
            Source::Novel {
                document_id: subject_id.into(),
                chapter_id: chapter.into(),
                history_id: id,
            }
        } else {
            Source::Variant {
                variant_id: subject_id.into(),
                history_id: id,
            }
        };
        options.push(SourceOption {
            reference,
            label: format!("{name} · 第 {number} 次记录"),
            number,
        });
    }
    let mut variants = vec![];
    if let Target::Variant { work_id, .. } = &request.target {
        let mut query=db.prepare("SELECT v.id,v.name FROM content_variants v JOIN story_nodes n ON n.id=v.node_id WHERE n.work_id=?1 AND n.deleted_at IS NULL AND v.deleted_at IS NULL AND v.status IN('active','draft') AND v.editor_type='novel' ORDER BY v.created_at,v.id").map_err(sql_error)?;
        variants = query
            .query_map([work_id], |r| {
                Ok(VariantOption {
                    id: r.get(0)?,
                    name: r.get(1)?,
                })
            })
            .map_err(sql_error)?
            .collect::<Result<_, _>>()
            .map_err(sql_error)?;
    }
    let next_before = has_more.then(|| options.last().unwrap().number);
    Ok(Sources {
        options,
        variants,
        next_before,
    })
}
fn compute(
    db: &Connection,
    project: &str,
    selection: &Selection,
) -> Result<(Plan, Current), String> {
    if selection.project_id != project {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    let current = selection.target.current(db, project, true)?;
    let (base, base_info) = source(db, project, &selection.target, &current, &selection.base)?;
    let (incoming, incoming_info) = source(
        db,
        project,
        &selection.target,
        &current,
        &selection.incoming,
    )?;
    match (&selection.target, &selection.base, &selection.incoming) {
        (
            Target::Variant { variant_id, .. },
            Source::Variant {
                variant_id: base_id,
                ..
            },
            Source::Variant {
                variant_id: incoming_id,
                ..
            },
        ) => {
            if !related(db, base_id, variant_id)? || !related(db, base_id, incoming_id)? {
                return Err("MERGE_LINEAGE_UNCONFIRMED".into());
            }
            if base_id == incoming_id && base_info.number > incoming_info.number {
                return Err("MERGE_LINEAGE_UNCONFIRMED".into());
            }
        }
        (Target::Novel { .. }, Source::Novel { .. }, Source::Novel { .. }) => {
            if base_info.number > incoming_info.number {
                return Err("MERGE_LINEAGE_UNCONFIRMED".into());
            }
        }
        _ => return Err(INVALID.into()),
    }
    let merged = merge_engine::merge(&base, current.text()?, &incoming)?;
    let current_info = info(current.text()?, current.label()?, None);
    let core = Core {
        schema: "vss.three-way-plan.v1".into(),
        selection: selection.clone(),
        current: current_info,
        base: base_info,
        incoming: incoming_info,
        merge: merged,
        lineage_note:
            "系统核验同作品、历史完整性与已记录派生关系；所选共同基线版本仍须由作者明确确认。"
                .into(),
    };
    let plan_hash = seal(&core)?;
    Ok((Plan { core, plan_hash }, current))
}
pub(crate) fn preview(
    db: &Connection,
    project: &str,
    selection: &Selection,
) -> Result<Plan, String> {
    compute(db, project, selection).map(|p| p.0)
}
fn review_plan(plan: &Plan, request: &ReviewRequest) -> Result<Review, String> {
    if !request.confirmed_lineage {
        return Err("MERGE_LINEAGE_UNCONFIRMED".into());
    }
    if request.plan_hash != plan.plan_hash {
        return Err(CONFLICT.into());
    }
    let text = merge_engine::resolve(&plan.core.merge, &request.choices)?;
    let result_hash = digest(&text);
    let review_hash = seal(
        &json!({"schema":"vss.merge-review.v1","plan_hash":plan.plan_hash,"result_hash":result_hash,"choices":request.choices,"confirmed_lineage":true}),
    )?;
    Ok(Review {
        plan_hash: plan.plan_hash.clone(),
        result_hash,
        review_hash,
        bytes: text.len(),
        utf16_units: text.encode_utf16().count(),
        text,
    })
}
pub(crate) fn review(
    db: &Connection,
    project: &str,
    request: &ReviewRequest,
) -> Result<Review, String> {
    let (plan, _) = compute(db, project, &request.selection)?;
    review_plan(&plan, request)
}
pub(crate) fn current(db: &Connection, project: &str, target: &Target) -> Result<Outcome, String> {
    target.current(db, project, false).map(Current::outcome)
}
pub(crate) fn commit(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: &Commit,
) -> Result<Outcome, String> {
    let target = &request.review.selection.target;
    if request.review.selection.project_id != project {
        return Err("COMMAND_PERMISSION_DENIED".into());
    }
    let kind = if matches!(target, Target::Novel { .. }) {
        "history.merge"
    } else {
        "variant.merge"
    };
    let (t, id) = target.id();
    let command = Command::new(
        project,
        actor,
        &request.command_id,
        kind,
        json!({"document_id":(t=="document").then_some(id),"variant_id":(t=="content_variant").then_some(id),"request":request}),
    )?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    if let Some(reply) = command.replay(&tx)? {
        let current = target.current(&tx, project, false)?;
        if reply["target_id"].as_str() != Some(id)
            || reply["revision"].as_i64() != Some(target.expected() + 1)
            || current.revision() != target.expected() + 1
            || reply["sha256"].as_str() != Some(digest(current.text()?).as_str())
            || reply["review_hash"].as_str() != Some(request.review_hash.as_str())
        {
            return Err(CONFLICT.into());
        }
        tx.commit().map_err(sql_error)?;
        return Ok(current.outcome());
    }
    if !request.confirmed_preview {
        return Err("MERGE_PREVIEW_REQUIRED".into());
    }
    let (plan, before) = compute(&tx, project, &request.review.selection)?;
    match &before {
        Current::Novel(work, chapter) => {
            if crate::checkpoints::pending(&tx, project, actor, work)?
                .iter()
                .any(|draft| &draft.chapter_id == chapter)
            {
                return Err("RECOVERY_PENDING".into());
            }
        }
        Current::Variant(variant) => {
            if crate::creative_recovery::pending(&tx, project, actor)?
                .iter()
                .any(|draft| {
                    draft.entity_type == "content_variant" && draft.target_id == variant.id
                })
            {
                return Err("RECOVERY_PENDING".into());
            }
        }
    }

    let reviewed = review_plan(&plan, &request.review)?;
    if reviewed.review_hash != request.review_hash {
        return Err("MERGE_PREVIEW_REQUIRED".into());
    }
    let now = ids::now_ms();
    let group = ids::new_id()?;
    let lineage = json!({"schema":"vss.merge-lineage.v1","base":request.review.selection.base,"incoming":request.review.selection.incoming,"base_sha256":plan.core.base.sha256,"current_sha256":plan.core.current.sha256,"incoming_sha256":plan.core.incoming.sha256,"confirmed_by_author":true,"preview_confirmed_by_author":true,"algorithm":"vss.three-way-plan.v1","plan_hash":plan.plan_hash,"review_hash":reviewed.review_hash,"choices_sha256":seal(&request.review.choices)?});
    match (before, target) {
        (Current::Novel(work, chapter), Target::Novel { .. }) => {
            let selected = crate::save::selected(&work, Some(&chapter))?;
            let pre = snapshots::append(
                &tx,
                project,
                &work,
                command.transaction(),
                now,
                Capture {
                    chapter: &chapter,
                    kind: "manual",
                    category: "manual",
                    name: "三方合并前",
                    note: "保留合并前正文",
                    origin: None,
                },
            )?;
            let (mut forward, inverse) = crate::save::changes(selected, &reviewed.text);
            manuscripts::set_text(&tx, &work, selected, &reviewed.text, now)?;
            crate::checkpoints::retire(&tx, project, actor, &work, &chapter, now)?;
            let after = manuscripts::get(&tx, project, &work.document_id)?;
            let post = snapshots::append(
                &tx,
                project,
                &after,
                command.transaction(),
                now,
                Capture {
                    chapter: &chapter,
                    kind: "manual",
                    category: "manual",
                    name: "三方合并",
                    note: "作者已确认谱系并预览完整结果",
                    origin: None,
                },
            )?;
            forward["merge_lineage"] = lineage;
            forward["pre_merge"] = json!(pre);
            forward["post_merge"] = json!(post);
            command.commit(tx,&after,now,Effect{result:json!({"document_id":after.document_id,"chapter_id":chapter,"target_id":id,"revision":after.revision,"sha256":reviewed.result_hash,"review_hash":reviewed.review_hash}),forward,inverse,group})?;
            Ok(Outcome::Novel {
                work: after,
                chapter_id: chapter,
            })
        }
        (Current::Variant(before), Target::Variant { copy_on_write, .. }) => {
            variants::capture(&tx, &before, command.transaction(), "manual", now)?;
            let after = variants::apply(&tx, &before, &reviewed.text, *copy_on_write, &group, now)?;
            crate::creative_recovery::retire(
                &tx,
                project,
                actor,
                &crate::creative_recovery::Current::Variant(before.clone()),
                now,
            )?;
            variants::capture(&tx, &after, command.transaction(), "manual", now)?;
            command.commit_variant(tx,&after.id,now,Effect{result:json!({"variant_id":after.id,"target_id":id,"revision":after.revision,"sha256":reviewed.result_hash,"review_hash":reviewed.review_hash}),forward:json!({"snapshot":after,"merge_lineage":lineage}),inverse:json!({"snapshot":before}),group})?;
            Ok(Outcome::Variant { variant: after })
        }
        _ => Err(INVALID.into()),
    }
}
#[cfg(test)]
#[path = "advanced_history_tests.rs"]
mod tests;
