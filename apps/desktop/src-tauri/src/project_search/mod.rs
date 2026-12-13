//! Bounded read projections from one native SQLite snapshot. Never creates an
//! index, authoritative cache, command receipt or manuscript log.
mod providers;
mod records;
mod references;
pub(crate) mod runtime;
mod semantic;
#[cfg(test)]
mod tests;
mod types;
use crate::{ids, save::sql_error};
use rusqlite::{Connection, params};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
pub(crate) use types::*;

const INVALID: &str = "SEARCH_INVALID";
const MISSING: &str = "SEARCH_TARGET_UNAVAILABLE";
const STALE: &str = "SEARCH_STALE";
const CANCELLED: &str = "SEARCH_CANCELLED";
const MAX_SAFE: i64 = 9_007_199_254_740_991;
const MAX_RECORD_BYTES: usize = 8 * 1024 * 1024;
const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_ROWS: usize = 25_000;
const MAX_HITS: usize = 500;
const PAGE: usize = 50;
fn digest(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
#[derive(Clone)]
pub(crate) struct Captured {
    pub cancelled: std::sync::Arc<AtomicBool>,
    pub query: Query,
    pub token: String,
    pub catalog: Catalog,
    pub origin: Key,
    pub hits: Vec<Hit>,
    pub limited: bool,
    pub skipped: usize,
}
impl Captured {
    pub(crate) fn page(&self, offset: usize) -> Result<Page, String> {
        check(&self.cancelled)?;
        if offset > self.hits.len() || !offset.is_multiple_of(PAGE) {
            return Err(INVALID.into());
        }
        let end = (offset + PAGE).min(self.hits.len());
        Ok(Page {
            snapshot_id: self.token.clone(),
            request_id: self.query.request_id.clone(),
            hits: self.hits[offset..end].to_vec(),
            offset,
            next_offset: (end < self.hits.len()).then_some(end),
            captured_count: self.hits.len(),
            limited: self.limited,
            skipped: self.skipped,
            catalog: self.catalog.clone(),
        })
    }
    pub(super) fn hit(&self, id: &str) -> Result<&Hit, String> {
        if !ids::valid_id(id) {
            return Err(INVALID.into());
        }
        self.hits
            .iter()
            .find(|h| h.id == id)
            .ok_or_else(|| MISSING.into())
    }
}
fn check(flag: &AtomicBool) -> Result<(), String> {
    if flag.load(Ordering::Acquire) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}
fn valid_scope(scope: &Scope) -> Result<(), String> {
    if [&scope.project_id, &scope.work_id, &scope.document_id]
        .iter()
        .any(|id| !ids::valid_id(id))
    {
        Err(INVALID.into())
    } else {
        Ok(())
    }
}
impl Query {
    fn scope(&self) -> Scope {
        Scope {
            project_id: self.project_id.clone(),
            document_id: self.document_id.clone(),
            work_id: self.work_id.clone(),
        }
    }
}
pub(crate) fn catalog(db: &Connection, scope: &Scope) -> Result<Catalog, String> {
    valid_scope(scope)?;
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let data = providers::catalog(&tx, scope)?;
    tx.commit().map_err(sql_error)?;
    Ok(data)
}
pub(crate) fn capture(
    db: &Connection,
    mut query: Query,
    flag: &AtomicBool,
) -> Result<Captured, String> {
    valid_scope(&query.scope())?;
    query.text = records::view(&query.text).into_owned();
    if !ids::valid_id(&query.request_id)
        || query.text.trim().is_empty()
        || query.text.encode_utf16().count() > 256
        || query.kinds.len() > Kind::ALL.len()
        || query
            .filter_work_id
            .as_deref()
            .is_some_and(|id| !ids::valid_id(id))
        || query
            .world_id
            .as_deref()
            .is_some_and(|id| !ids::valid_id(id))
    {
        return Err(INVALID.into());
    }
    check(flag)?;
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    let catalog = providers::catalog(&tx, &query.scope())?;
    if query
        .filter_work_id
        .as_ref()
        .is_some_and(|id| !catalog.works.iter().any(|w| w.id == *id))
        || query
            .world_id
            .as_ref()
            .is_some_and(|id| !catalog.worlds.iter().any(|w| w.id == *id))
    {
        return Err(MISSING.into());
    }
    let started = Instant::now();
    let mut scanned = 0;
    let mut bytes = 0;
    let mut hits = vec![];
    let mut skipped = 0;
    let mut limited = false;
    let mut specs = providers::specs(providers::comments(&tx)?)
        .iter()
        .collect::<Vec<_>>();
    if query.mode == Mode::Semantic {
        specs.sort_by_key(|spec| semantic::priority(spec.kind));
    }
    'scan: for spec in specs {
        if query.mode == Mode::Literal
            && !query.kinds.is_empty()
            && !query.kinds.contains(&spec.kind)
        {
            continue;
        }
        let mut statement = tx.prepare_cached(&spec.sql).map_err(sql_error)?;
        let mut rows = statement
            .query(params![
                query.project_id,
                query.filter_work_id,
                query.world_id,
                Option::<String>::None,
                Option::<String>::None
            ])
            .map_err(sql_error)?;
        while let Some(row) = rows.next().map_err(|e| {
            if flag.load(Ordering::Acquire) {
                CANCELLED.into()
            } else {
                sql_error(e)
            }
        })? {
            check(flag)?;
            if scanned >= MAX_ROWS
                || bytes >= MAX_BYTES
                || started.elapsed() > Duration::from_secs(3)
            {
                limited = true;
                break 'scan;
            }
            scanned += 1;
            let size = [0, 1]
                .into_iter()
                .map(|index| {
                    row.get_ref(index)
                        .map(|v| match v {
                            rusqlite::types::ValueRef::Text(bytes) => bytes.len(),
                            _ => 0,
                        })
                        .map_err(sql_error)
                })
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .sum::<usize>();
            if size > MAX_RECORD_BYTES {
                skipped += 1;
                continue;
            }
            if bytes + size > MAX_BYTES {
                limited = true;
                break 'scan;
            }
            bytes += size;
            let record = match records::decode(row, spec.payload) {
                Ok(r) => r,
                Err(e)
                    if matches!(
                        e.as_str(),
                        "SEARCH_RECORD_LIMIT" | "SEARCH_UNSUPPORTED_BLOCK"
                    ) =>
                {
                    skipped += 1;
                    continue;
                }
                Err(e) => return Err(e),
            };
            let mut base_target = None;
            for (field, text) in &record.fields {
                check(flag)?;
                if started.elapsed() > Duration::from_secs(3) {
                    limited = true;
                    break 'scan;
                }
                let Some(at) = text.find(&query.text) else {
                    continue;
                };
                let end = at + query.text.len();
                let before = text[..at]
                    .chars()
                    .rev()
                    .take(80)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                let after = text[end..].chars().take(80).collect();
                let start = text[..at].encode_utf16().count();
                if base_target.is_none() {
                    base_target = Some(records::target(&query.project_id, spec.kind, &record)?);
                }
                let mut target = base_target.as_ref().ok_or(INVALID)?.clone();
                target.selection = Some(Selection {
                    field: field.clone(),
                    start,
                    end: start + query.text.encode_utf16().count(),
                    text: query.text.clone(),
                });
                hits.push(Hit {
                    evidence: None,
                    id: ids::new_id()?,
                    target,
                    title: record.title.clone(),
                    field: field.clone(),
                    before,
                    matched: query.text.clone(),
                    after,
                });
                if hits.len() == MAX_HITS {
                    limited = true;
                    break 'scan;
                }
            }
        }
    }
    if query.mode == Mode::Semantic {
        let expanded = semantic::expand(&tx, &query, hits, flag, started)?;
        hits = expanded.0;
        limited |= expanded.1;
    }
    check(flag)?;
    tx.commit().map_err(sql_error)?;
    let origin = Key {
        kind: Kind::Document,
        id: query.document_id.clone(),
        occurrence: None,
    };
    Ok(Captured {
        cancelled: std::sync::Arc::new(AtomicBool::new(false)),
        query,
        token: ids::new_id()?,
        catalog,
        origin,
        hits,
        limited,
        skipped,
    })
}
fn validate_filters(catalog: &Catalog, query: &Query) -> Result<(), String> {
    if query
        .filter_work_id
        .as_ref()
        .is_some_and(|id| !catalog.works.iter().any(|w| w.id == *id))
        || query
            .world_id
            .as_ref()
            .is_some_and(|id| !catalog.worlds.iter().any(|w| w.id == *id))
    {
        return Err(MISSING.into());
    }
    Ok(())
}
fn literal(db: &Connection, query: &Query, target: &Target) -> Result<Record, String> {
    let record = records::filtered(
        db,
        &query.project_id,
        &Key {
            kind: target.kind,
            id: target.id.clone(),
            occurrence: target.occurrence.clone(),
        },
        query.filter_work_id.as_deref(),
        query.world_id.as_deref(),
    )?;
    if record.revision != target.revision || records::hash(&record)? != target.sha256 {
        return Err(STALE.into());
    }
    let selection = target.selection.as_ref().ok_or(INVALID)?;
    let text = record.fields.get(&selection.field).ok_or(STALE)?;
    let at = text.find(&query.text).ok_or(STALE)?;
    if text[..at].encode_utf16().count() != selection.start
        || selection.text != query.text
        || selection.end != selection.start + query.text.encode_utf16().count()
    {
        return Err(STALE.into());
    }
    Ok(record)
}
fn verified(db: &Connection, snapshot: &Captured, hit: &Hit) -> Result<Record, String> {
    if let Some(evidence) = &hit.evidence {
        if snapshot.query.mode != Mode::Semantic {
            return Err(INVALID.into());
        }
        semantic::verify(db, &snapshot.query, hit, evidence, &snapshot.cancelled)
    } else {
        literal(db, &snapshot.query, &hit.target)
    }
}
pub(crate) fn resolve(
    db: &Connection,
    snapshot: &Captured,
    id: &str,
) -> Result<Resolution, String> {
    let hit = snapshot.hit(id)?;
    check(&snapshot.cancelled)?;
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    validate_filters(
        &providers::catalog(&tx, &snapshot.query.scope())?,
        &snapshot.query,
    )?;
    verified(&tx, snapshot, hit)?;
    let (mut references, references_limited) = references::read(
        &tx,
        &snapshot.query.project_id,
        &Key {
            kind: hit.target.kind,
            id: hit.target.id.clone(),
            occurrence: hit.target.occurrence.clone(),
        },
    )?;
    if snapshot.query.mode == Mode::Semantic {
        references = semantic::filter_references(&tx, &snapshot.query, references)?;
    }
    check(&snapshot.cancelled)?;
    tx.commit().map_err(sql_error)?;
    Ok(Resolution {
        hit: hit.clone(),
        references,
        references_limited,
    })
}
pub(crate) fn follow(
    db: &Connection,
    snapshot: &Captured,
    hit_id: &str,
    reference_id: &str,
) -> Result<Target, String> {
    if reference_id.len() != 64
        || !reference_id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(INVALID.into());
    }
    let hit = snapshot.hit(hit_id)?;
    check(&snapshot.cancelled)?;
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    validate_filters(
        &providers::catalog(&tx, &snapshot.query.scope())?,
        &snapshot.query,
    )?;
    verified(&tx, snapshot, hit)?;
    let (references, _) = references::read(
        &tx,
        &snapshot.query.project_id,
        &Key {
            kind: hit.target.kind,
            id: hit.target.id.clone(),
            occurrence: hit.target.occurrence.clone(),
        },
    )?;
    let references = if snapshot.query.mode == Mode::Semantic {
        semantic::filter_references(&tx, &snapshot.query, references)?
    } else {
        references
    };
    let target = references
        .into_iter()
        .find(|r| r.id == reference_id)
        .ok_or(MISSING)?
        .target;
    check(&snapshot.cancelled)?;
    tx.commit().map_err(sql_error)?;
    Ok(target)
}
pub(crate) fn origin(db: &Connection, snapshot: &Captured) -> Result<Target, String> {
    check(&snapshot.cancelled)?;
    let tx = db.unchecked_transaction().map_err(sql_error)?;
    validate_filters(
        &providers::catalog(&tx, &snapshot.query.scope())?,
        &snapshot.query,
    )?;
    let record = records::get(&tx, &snapshot.query.project_id, &snapshot.origin)?;
    let target = records::target(&snapshot.query.project_id, Kind::Document, &record)?;
    check(&snapshot.cancelled)?;
    tx.commit().map_err(sql_error)?;
    Ok(target)
}
