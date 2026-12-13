//! D03 custom documents. A link fixes a variant, not a copy of its text.
//! Every occurrence has independent native placement IDs and a stable order.
use crate::{
    ids,
    save::{Command, Effect, require_one, sql_error},
    variants,
};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

pub(crate) mod export;
pub(crate) mod history;
mod store;
#[cfg(test)]
mod tests;

const INVALID: &str = "ASSEMBLY_INVALID";
const CHANGED: &str = "REVISION_CONFLICT";
const MAX: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;
const SETTINGS: &str = r#"{"vss_assembly":1}"#;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Source {
    node_title: String,
    item_id: String,
    variant: variants::Variant,
}
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Placement {
    pub(crate) link_id: String,
    pub(crate) node_id: String,
    pub(crate) variant_id: String,
    pub(crate) source_item_id: String,
    pub(crate) title_item_id: Option<String>,
    pub(crate) body_item_id: String,
}
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Layout {
    pub(crate) project_id: String,
    pub(crate) work_id: String,
    pub(crate) document_id: String,
    pub(crate) title: String,
    pub(crate) revision: i64,
    pub(crate) placements: Vec<Placement>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Catalog {
    sources: Vec<Source>,
    source_hash: String,
    documents: Vec<Layout>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Saved {
    catalog: Catalog,
    document_id: String,
    replayed: bool,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Choice {
    link_id: Option<String>,
    variant_id: String,
    include_title: bool,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub project_id: String,
    pub work_id: String,
    pub document_id: Option<String>,
    expected_revision: i64,
    source_hash: String,
    title: String,
    choices: Vec<Choice>,
    command_id: String,
}

fn sources(db: &Connection, project: &str, work: &str) -> Result<Vec<Source>, String> {
    let nodes = variants::list(db, project, work)?.nodes;
    let mut list = Vec::new();
    let mut item = db
        .prepare_cached(
            "SELECT id FROM content_variant_items WHERE variant_id=?1 AND content_block_id=?2",
        )
        .map_err(sql_error)?;
    for node in nodes {
        for variant in node.variants {
            let item_id: String = item
                .query_row(params![variant.id, variant.block_id], |r| r.get(0))
                .map_err(sql_error)?;
            if !ids::valid_id(&item_id) || node.title.trim().is_empty() {
                return Err(INVALID.into());
            }
            list.push(Source {
                item_id,
                variant,
                node_title: node.title.clone(),
            });
        }
    }
    Ok(list)
}
fn load(db: &Connection, project: &str, work: &str) -> Result<Catalog, String> {
    let sources = sources(db, project, work)?;
    let mut digest = Sha256::new();
    serde_json::to_writer(&mut digest, &sources).map_err(|_| INVALID)?;
    let source_hash = format!("{:x}", digest.finalize());
    let mut query=db.prepare_cached("SELECT id FROM documents WHERE work_id=?1 AND editor_type='assembly' AND status<>'archived' AND deleted_at IS NULL ORDER BY created_at,id").map_err(sql_error)?;
    let mut documents = Vec::new();
    let by_variant = source_index(&sources);
    for id in query
        .query_map([work], |r| r.get::<_, String>(0))
        .map_err(sql_error)?
    {
        let doc = store::read(db, project, work, &id.map_err(sql_error)?)?;
        history::verify_head(db, &doc)?;
        for p in &doc.placements {
            let s = by_variant.get(p.variant_id.as_str()).ok_or(INVALID)?;
            if p.node_id != s.variant.node_id || p.source_item_id != s.item_id {
                return Err(INVALID.into());
            }
        }
        documents.push(doc);
    }
    Ok(Catalog {
        sources,
        source_hash,
        documents,
    })
}
fn source_index(sources: &[Source]) -> HashMap<&str, &Source> {
    sources.iter().map(|s| (s.variant.id.as_str(), s)).collect()
}
pub(crate) fn validate_catalog(
    db: &Connection,
    project: &str,
    catalog: &[crate::documents::Entry],
) -> Result<(), String> {
    let mut seen = HashSet::new();
    for d in catalog
        .iter()
        .filter(|d| !d.archived && d.kind == "assembly")
    {
        if seen.insert(&d.work_id) {
            load(db, project, &d.work_id)?;
        }
    }
    Ok(())
}
pub(crate) fn list(db: &Connection, project: &str, work: &str) -> Result<Catalog, String> {
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let result = load(&tx, project, work)?;
    tx.commit().map_err(sql_error)?;
    Ok(result)
}
fn desired(request: &Request, old: Option<&Layout>, sources: &[Source]) -> Result<Layout, String> {
    let (document_id, revision) = match old {
        Some(d) if d.revision == request.expected_revision && d.revision < MAX => {
            (d.document_id.clone(), d.revision + 1)
        }
        None if request.document_id.is_none() && request.expected_revision == 0 => {
            (ids::new_id()?, 1)
        }
        _ => return Err(CHANGED.into()),
    };
    let title = ids::title(&request.title)?;
    let by_id = source_index(sources);
    let mut existing: HashMap<_, _> = old
        .into_iter()
        .flat_map(|d| &d.placements)
        .map(|p| (p.link_id.as_str(), p))
        .collect();
    let mut placements = Vec::new();
    for choice in &request.choices {
        let src = by_id.get(choice.variant_id.as_str()).ok_or(INVALID)?;
        let mut place = if let Some(id) = &choice.link_id {
            let old = existing.remove(id.as_str()).ok_or(INVALID)?;
            // Switching a variant is an explicit new occurrence, never a silent retarget.
            if old.variant_id != choice.variant_id {
                return Err(INVALID.into());
            }
            old.clone()
        } else {
            Placement {
                link_id: ids::new_id()?,
                node_id: src.variant.node_id.clone(),
                variant_id: choice.variant_id.clone(),
                source_item_id: src.item_id.clone(),
                body_item_id: ids::new_id()?,
                title_item_id: None,
            }
        };
        if choice.include_title {
            if place.title_item_id.is_none() {
                place.title_item_id = Some(ids::new_id()?)
            }
        } else {
            place.title_item_id = None;
        }
        placements.push(place);
    }
    if old.is_some_and(|d| d.title == title && d.placements == placements) {
        return Err("NO_CHANGES".into());
    }
    Ok(Layout {
        project_id: request.project_id.clone(),
        work_id: request.work_id.clone(),
        document_id,
        title,
        revision,
        placements,
    })
}
pub(crate) fn save(
    db: &mut Connection,
    project: &str,
    actor: &str,
    request: &Request,
) -> Result<Saved, String> {
    if request.project_id != project
        || !ids::valid_id(&request.work_id)
        || request
            .document_id
            .as_ref()
            .is_some_and(|id| !ids::valid_id(id))
    {
        return Err(INVALID.into());
    }
    let kind = if request.document_id.is_some() {
        "assembly.edit"
    } else {
        "assembly.create"
    };
    let command = Command::new(project, actor, &request.command_id, kind, json!(request))?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_error)?;
    let mut catalog = load(&tx, project, &request.work_id)?;
    if let Some(sealed) = command.replay(&tx)? {
        let doc = sealed["documentId"].as_str().ok_or(INVALID)?;
        if !catalog.documents.iter().any(|d| {
            d.document_id == doc
                && sealed["revision"]
                    .as_i64()
                    .is_some_and(|n| n >= 1 && n <= d.revision)
        }) || request.document_id.as_ref().is_some_and(|id| id != doc)
        {
            return Err("HISTORY_INVALID".into());
        }
        tx.commit().map_err(sql_error)?;
        return Ok(Saved {
            document_id: doc.into(),
            catalog,
            replayed: true,
        });
    }
    if request.source_hash != catalog.source_hash {
        return Err(CHANGED.into());
    }
    let old = request
        .document_id
        .as_ref()
        .and_then(|id| catalog.documents.iter().find(|d| &d.document_id == id));
    let after = desired(request, old, &catalog.sources)?;
    let now = ids::now_ms();
    store::write(&tx, old, &after, now)?;
    let document_id = after.document_id.clone();
    if store::read(&tx, project, &request.work_id, &document_id)? != after {
        return Err(INVALID.into());
    }
    history::capture(&tx, &after, command.transaction(), now)?;
    let effect = Effect {
        result: json!({"documentId":document_id,"revision":after.revision}),
        forward: json!({"schema":"vss.assembly_edit.v1","document":after}),
        inverse: json!({"schema":"vss.assembly_edit.v1","document":old}),
        group: ids::new_id()?,
    };
    command.commit_scoped(tx, &document_id, "document", &document_id, now, effect)?;
    match catalog
        .documents
        .iter_mut()
        .find(|d| d.document_id == document_id)
    {
        Some(doc) => *doc = after,
        None => catalog.documents.push(after),
    }
    Ok(Saved {
        catalog,
        document_id,
        replayed: false,
    })
}
