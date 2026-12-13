//! Bounded, metadata-only projection for the authorized Development CLI.
use super::{INVALID, MISSING};
use crate::{ids, save};
use rusqlite::{Connection, OptionalExtension, Params, params};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

mod queries;
#[cfg(test)]
mod tests;

const PAGE: usize = 48;
const GROUP: usize = 24;
const MAX_ROW_BYTES: usize = 4096;
const MAX_RESPONSE_BYTES: usize = 96 * 1024;
const LIMIT: &str = "RESULT_LIMIT";
const CORRUPT: &str = "HISTORY_INVALID";

pub(super) fn validate_ids(
    project: &str,
    work: &str,
    node: Option<&str>,
    document: Option<&str>,
) -> Result<(), String> {
    if [Some(project), Some(work), node, document]
        .into_iter()
        .flatten()
        .any(|id| !ids::valid_id(id))
    {
        return Err(INVALID.into());
    }
    Ok(())
}

fn decode(raw: &str) -> Result<Value, String> {
    if raw.len() > MAX_ROW_BYTES {
        return Err(LIMIT.into());
    }
    serde_json::from_str(raw).map_err(|_| CORRUPT.into())
}

fn one(db: &Connection, sql: &str, args: impl Params) -> Result<Value, String> {
    let raw: String = db
        .query_row(sql, args, |row| row.get(0))
        .optional()
        .map_err(save::sql_error)?
        .ok_or(MISSING)?;
    decode(&raw)
}

#[derive(Serialize)]
struct Collection {
    items: Vec<Value>,
    truncated: bool,
}

fn collect(
    db: &Connection,
    sql: &str,
    args: impl Params,
    limit: usize,
) -> Result<Collection, String> {
    let mut query = db.prepare_cached(sql).map_err(save::sql_error)?;
    let mut rows = query.query(args).map_err(save::sql_error)?;
    let mut items = Vec::new();
    while let Some(row) = rows.next().map_err(save::sql_error)? {
        if items.len() == limit {
            return Ok(Collection {
                items,
                truncated: true,
            });
        }
        items.push(decode(
            row.get_ref(0)
                .map_err(save::sql_error)?
                .as_str()
                .map_err(|_| CORRUPT)?,
        )?);
    }
    Ok(Collection {
        items,
        truncated: false,
    })
}

fn seal(mut value: Value, operation: &str) -> Result<Value, String> {
    // Scope the digest to the emitted metadata. Keep SQLite integers exact,
    // including legacy revisions that exceed JavaScript's safe integer range.
    let payload = serde_json::to_vec(&(operation, &value)).map_err(|_| CORRUPT)?;
    if payload.len() + 128 > MAX_RESPONSE_BYTES {
        return Err(LIMIT.into());
    }
    value["fingerprint"] = json!(format!("{:x}", Sha256::digest(payload)));
    Ok(value)
}

pub(crate) fn list_nodes(
    db: &Connection,
    project: &str,
    work: &str,
    after: Option<&str>,
) -> Result<Value, String> {
    validate_ids(project, work, after, None)?;
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    let scope = one(&tx, queries::WORK, params![project, work])?;
    let result = collect(
        &tx,
        queries::NODES,
        params![project, work, after, (PAGE + 1) as i64],
        PAGE,
    )?;
    let next = if result.truncated {
        result.items.last().and_then(|row| row["id"].as_str())
    } else {
        None
    };
    let reply = seal(
        json!({
            "projectId": project, "work": scope, "afterNodeId": after,
            "nodes": result.items, "nextAfterNodeId": next, "pageSize": PAGE,
        }),
        "vss.cli.listStoryNodes.v1",
    )?;
    tx.commit().map_err(save::sql_error)?;
    Ok(reply)
}

pub(crate) fn node(
    db: &Connection,
    project: &str,
    work: &str,
    node: &str,
    document: Option<&str>,
) -> Result<Value, String> {
    validate_ids(project, work, Some(node), document)?;
    let tx = db.unchecked_transaction().map_err(save::sql_error)?;
    let scope = one(&tx, queries::WORK, params![project, work])?;
    let target = one(&tx, queries::NODE, params![project, work, node])?;
    let document_scope = document
        .map(|id| one(&tx, queries::DOCUMENT, params![project, work, id]))
        .transpose()?;
    let revisions = one(&tx, queries::REVISIONS, [project])?;
    let mut evidence = serde_json::Map::new();
    for (name, query) in queries::GROUPS {
        let collection = collect(
            &tx,
            &format!("{}{query}", queries::SCOPE),
            params![project, work, node, document, (GROUP + 1) as i64],
            GROUP,
        )?;
        evidence.insert(
            (*name).into(),
            serde_json::to_value(collection).map_err(|_| CORRUPT)?,
        );
    }
    let reply = seal(
        json!({
            "projectId": project, "work": scope, "node": target, "document": document_scope,
            "revisions": revisions, "collections": evidence, "collectionLimit": GROUP,
        }),
        "vss.cli.inspectStoryNode.v1",
    )?;
    tx.commit().map_err(save::sql_error)?;
    Ok(reply)
}
