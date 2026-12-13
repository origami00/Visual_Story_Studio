//! Offline semantic retrieval follows explicit canonical business relationships.
//! No inferred edges, embeddings, network service, index database or body cache.
use super::*;
use std::collections::{HashSet, VecDeque};
const ROOTS: usize = 32;
const EXPANSIONS: usize = 64;
const DEPTH: usize = 2;
pub(super) fn priority(kind: Kind) -> u8 {
    match kind {
        Kind::Character => 0,
        Kind::LoreEntity => 1,
        Kind::StoryEvent => 2,
        Kind::World => 3,
        Kind::Timeline => 4,
        Kind::StoryNode => 5,
        Kind::ContentVariant => 6,
        Kind::SettingRule => 7,
        Kind::Comment => 8,
        Kind::Work => 9,
        Kind::Document => 10,
        Kind::Chapter => 11,
        Kind::Text => 12,
        Kind::MapMarker => 13,
        Kind::AssetVersion => 14,
        Kind::BoardCard => 15,
    }
}
fn key(target: &Target) -> Key {
    Key {
        kind: target.kind,
        id: target.id.clone(),
        occurrence: target.occurrence.clone(),
    }
}
fn identity(target: &Target) -> String {
    format!(
        "{}:{}:{}",
        target.kind.name(),
        target.id,
        target.occurrence.as_deref().unwrap_or("")
    )
}
fn partial(error: &str) -> bool {
    matches!(
        error,
        MISSING | "SEARCH_RECORD_LIMIT" | "SEARCH_UNSUPPORTED_BLOCK" | "SEARCH_REFERENCE_LIMIT"
    )
}
fn filtered(db: &Connection, query: &Query, target: &Target) -> Result<Record, String> {
    records::filtered(
        db,
        &query.project_id,
        &key(target),
        query.filter_work_id.as_deref(),
        query.world_id.as_deref(),
    )
}
pub(super) fn filter_references(
    db: &Connection,
    query: &Query,
    references: Vec<Reference>,
) -> Result<Vec<Reference>, String> {
    if query.filter_work_id.is_none() && query.world_id.is_none() {
        return Ok(references);
    }
    let mut result = vec![];
    for reference in references {
        // Literal hits retain their existing document/usage navigation. An
        // explicit cross-work relationship always respects the selected scope.
        if query.mode == Mode::Literal
            && reference.work_relation.is_none()
            && !reference.media_scoped
        {
            result.push(reference);
            continue;
        }
        match records::allows(db, query, &reference.target) {
            Ok(true) => result.push(reference),
            Ok(false) => {}
            Err(e) if partial(&e) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(result)
}
pub(super) fn expand(
    db: &Connection,
    query: &Query,
    seeds: Vec<Hit>,
    flag: &AtomicBool,
    started: Instant,
) -> Result<(Vec<Hit>, bool), String> {
    let selected = |kind| query.kinds.is_empty() || query.kinds.contains(&kind);
    let mut result = seeds
        .iter()
        .filter(|h| selected(h.target.kind))
        .cloned()
        .collect::<Vec<_>>();
    let mut emitted = result
        .iter()
        .map(|h| identity(&h.target))
        .collect::<HashSet<_>>();
    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();
    let mut limited = false;
    for seed in seeds {
        if !visited.insert(identity(&seed.target)) {
            continue;
        }
        if queue.len() == ROOTS {
            limited = true;
            break;
        }
        queue.push_back((seed, Vec::<Reference>::new()));
    }
    let mut expanded = 0;
    let mut bytes = 0;
    while let Some((seed, path)) = queue.pop_front() {
        check(flag)?;
        if result.len() >= MAX_HITS
            || expanded >= EXPANSIONS
            || bytes >= MAX_BYTES
            || started.elapsed() > Duration::from_secs(6)
        {
            limited = true;
            break;
        }
        if path.len() >= DEPTH {
            continue;
        }
        expanded += 1;
        let source = path.last().map(|r| &r.target).unwrap_or(&seed.target);
        let (references, cut) =
            match references::read_budget(db, &query.project_id, &key(source), &mut bytes) {
                Ok(v) => v,
                Err(e) if partial(&e) => {
                    limited = true;
                    continue;
                }
                Err(e) => return Err(e),
            };
        limited |= cut;
        for reference in references {
            check(flag)?;
            if result.len() >= MAX_HITS || started.elapsed() > Duration::from_secs(6) {
                limited = true;
                break;
            }
            let signature = identity(&reference.target);
            if visited.contains(&signature) {
                continue;
            }
            if (query.filter_work_id.is_some() || query.world_id.is_some())
                && !records::allows(db, query, &reference.target)?
            {
                continue;
            }
            if bytes > MAX_BYTES {
                limited = true;
                break;
            }
            visited.insert(signature.clone());
            let mut steps = path.clone();
            steps.push(reference.clone());
            if selected(reference.target.kind) && emitted.insert(signature) {
                result.push(Hit {
                    id: ids::new_id()?,
                    target: reference.target.clone(),
                    title: reference.title.clone(),
                    field: "关系扩展".into(),
                    before: String::new(),
                    matched: String::new(),
                    after: String::new(),
                    evidence: Some(Box::new(Evidence {
                        seed: seed.clone(),
                        steps: steps.clone(),
                    })),
                });
            }
            if steps.len() < DEPTH {
                if queue.len() < EXPANSIONS {
                    queue.push_back((seed.clone(), steps));
                } else {
                    limited = true;
                }
            }
        }
    }
    Ok((result, limited))
}
pub(super) fn verify(
    db: &Connection,
    query: &Query,
    hit: &Hit,
    evidence: &Evidence,
    flag: &AtomicBool,
) -> Result<Record, String> {
    if evidence.steps.is_empty() || evidence.steps.len() > DEPTH || evidence.seed.evidence.is_some()
    {
        return Err(INVALID.into());
    }
    literal(db, query, &evidence.seed.target)?;
    let mut previous = &evidence.seed.target;
    let mut bytes = 0;
    let mut seen = HashSet::from([identity(previous)]);
    for expected in &evidence.steps {
        check(flag)?;
        let (references, _) =
            references::read_budget(db, &query.project_id, &key(previous), &mut bytes)?;
        let current = references
            .iter()
            .find(|r| r.id == expected.id)
            .ok_or(STALE)?;
        if current.target != expected.target
            || current.relation != expected.relation
            || current.context != expected.context
            || current.work_relation != expected.work_relation
            || !seen.insert(identity(&current.target))
        {
            return Err(STALE.into());
        }
        if !records::allows(db, query, &current.target)? {
            return Err(MISSING.into());
        }
        previous = &expected.target;
    }
    if previous != &hit.target {
        return Err(STALE.into());
    }
    filtered(db, query, &hit.target)
}
