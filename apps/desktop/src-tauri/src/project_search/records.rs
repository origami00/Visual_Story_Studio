use super::*;
use providers::Payload;
use rusqlite::{Connection, Row, params, types::ValueRef};
use std::{borrow::Cow, collections::BTreeMap, sync::LazyLock};

// Share the labels with the editor. Keep the stored identifier searchable
// separately so its offsets are never applied to translated text.
static TIME_MODELS: LazyLock<BTreeMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../src/timelines/models.json"))
        .expect("the bundled timeline model labels must be a string map")
});

pub(super) fn view(text: &str) -> Cow<'_, str> {
    if text.contains('\r') {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(text)
    }
}
fn escaped(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}
// Limit JSON structural allocations before serde builds a Value tree. Long
// authored strings are allowed; enormous arrays/objects are explicit partials.
fn json_budget(bytes: &[u8]) -> Result<(), String> {
    let (mut quoted, mut escaped, mut tokens) = (false, false, 0usize);
    for byte in bytes {
        if quoted {
            if escaped {
                escaped = false;
            } else if *byte == b'\\' {
                escaped = true;
            } else if *byte == b'"' {
                quoted = false;
            }
        } else if *byte == b'"' {
            quoted = true;
        } else if matches!(*byte, b'{' | b'[' | b',' | b':') {
            tokens += 1;
            if tokens > 8192 {
                return Err("SEARCH_RECORD_LIMIT".into());
            }
        }
    }
    Ok(())
}
fn leaves(
    fields: &mut std::collections::BTreeMap<String, String>,
    root: &str,
    value: Value,
) -> Result<(), String> {
    let mut pending = vec![(root.to_owned(), value, 0usize)];
    let mut visited = 0;
    while let Some((path, value, depth)) = pending.pop() {
        visited += 1;
        if depth > 8
            || fields.len() > 256
            || visited > 4096
            || pending.len() > 1024
            || path.len() > 1024
        {
            return Err("SEARCH_RECORD_LIMIT".into());
        }
        match value {
            Value::String(text) => {
                if text == "vss.search.oversized" {
                    return Err("SEARCH_RECORD_LIMIT".into());
                }
                fields.insert(path, view(&text).into_owned());
            }
            Value::Object(map) => {
                if map.len() + pending.len() > 1024 {
                    return Err("SEARCH_RECORD_LIMIT".into());
                }
                for (key, value) in map {
                    if key.len() > 256 {
                        return Err("SEARCH_RECORD_LIMIT".into());
                    }
                    pending.push((format!("{path}/{}", escaped(&key)), value, depth + 1));
                }
            }
            Value::Array(values) => {
                if values.len() + pending.len() > 1024 {
                    return Err("SEARCH_RECORD_LIMIT".into());
                }
                for (i, value) in values.into_iter().enumerate() {
                    pending.push((format!("{path}/{i}"), value, depth + 1));
                }
            }
            _ => {}
        }
    }
    Ok(())
}
pub(super) fn decode(row: &Row<'_>, payload: Payload) -> Result<Record, String> {
    let total = [0, 1]
        .into_iter()
        .map(|index| {
            row.get_ref(index)
                .map(|value| match value {
                    ValueRef::Text(bytes) => bytes.len(),
                    _ => 0,
                })
                .map_err(sql_error)
        })
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .sum::<usize>();
    if total > MAX_RECORD_BYTES {
        return Err("SEARCH_RECORD_LIMIT".into());
    }
    let raw = row.get_ref(0).map_err(sql_error)?;
    let ValueRef::Text(bytes) = raw else {
        return Err(INVALID.into());
    };
    if bytes.len() > MAX_RECORD_BYTES {
        return Err("SEARCH_RECORD_LIMIT".into());
    }
    json_budget(bytes)?;
    let meta: Value = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    if meta
        .get("fields")
        .and_then(Value::as_object)
        .is_some_and(|fields| fields.values().any(Value::is_null))
        || meta.get("title").is_some_and(Value::is_null)
    {
        return Err("SEARCH_RECORD_LIMIT".into());
    }
    let mut record: Record = serde_json::from_value(meta).map_err(|_| INVALID)?;
    for text in record.fields.values_mut() {
        if text.contains('\r') {
            *text = view(text).into_owned();
        }
    }
    if let Some(raw) = record.fields.remove("functions") {
        json_budget(raw.as_bytes())?;
        let values: Vec<String> = serde_json::from_str(&raw).map_err(|_| INVALID)?;
        if values.len() > 32 {
            return Err("SEARCH_RECORD_LIMIT".into());
        }
        // One searchable field per visible tag. A match must not span two tags
        // or use a byte offset into a concatenated list.
        for (index, value) in values.into_iter().enumerate() {
            record
                .fields
                .insert(format!("functions/{index}"), view(&value).into_owned());
        }
    }
    if let Some(model) = record.fields.get("timeModel")
        && let Some(label) = TIME_MODELS.get(model)
    {
        record.fields.insert("timeModelLabel".into(), label.clone());
    }
    if !matches!(payload, Payload::None) {
        let raw = row.get_ref(1).map_err(sql_error)?;
        let ValueRef::Text(bytes) = raw else {
            return Err(INVALID.into());
        };
        if bytes.len() > MAX_RECORD_BYTES {
            return Err("SEARCH_RECORD_LIMIT".into());
        }
        json_budget(bytes)?;
        let value: Value = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
        if value == Value::String("vss.search.oversized".into()) {
            return Err("SEARCH_RECORD_LIMIT".into());
        }
        let Value::Object(mut map) = value else {
            return Err(INVALID.into());
        };
        match payload {
            Payload::Block => {
                let format = record.format.as_deref().ok_or(INVALID)?;
                if format != "vss.plain_text.v1" && !format.starts_with("vss.screenplay.") {
                    return Err("SEARCH_UNSUPPORTED_BLOCK".into());
                }
                if format.starts_with("vss.screenplay.") {
                    let kind = map.get("kind").and_then(Value::as_str).ok_or(INVALID)?;
                    if format != format!("vss.screenplay.{kind}.v1") {
                        return Err(INVALID.into());
                    }
                    // Only the native projection binds an occurrence to the editor.
                    // Missing legacy keys remain searchable without guessing a row.
                    record.context.screenplay_key = map
                        .get("key")
                        .and_then(Value::as_str)
                        .filter(|key| crate::screenplay::valid_line_key(key))
                        .map(str::to_owned);
                }
                let Value::String(text) = map.remove("text").ok_or(INVALID)? else {
                    return Err(INVALID.into());
                };
                record.evidence =
                    Some(serde_json::json!({"rawTextSha256":digest(text.as_bytes())}));
                record
                    .fields
                    .insert("text".into(), view(&text).into_owned());
                for key in ["scene", "speech"] {
                    if let Some(Value::Object(values)) = map.remove(key) {
                        // Only authored descriptive fields, never stored IDs.
                        for (name, value) in values {
                            if name != "characterId" && name != "character_id" {
                                leaves(
                                    &mut record.fields,
                                    &format!("{key}/{}", escaped(&name)),
                                    value,
                                )?;
                            }
                        }
                    }
                }
            }

            Payload::Node => {
                if let Some(value) = map.remove("attributes") {
                    leaves(&mut record.fields, "attributes", value)?;
                }
                if let Some(Value::Object(mut scene)) = map.remove("scene") {
                    for key in ["goal", "conflict", "outcome", "time", "place"] {
                        if let Some(value) = scene.remove(key) {
                            leaves(&mut record.fields, &format!("scene/{key}"), value)?;
                        }
                    }
                    if let Some(Value::Array(clues)) = scene.remove("clues") {
                        for (i, clue) in clues.into_iter().enumerate() {
                            if let Some(text) = clue.get("text") {
                                leaves(
                                    &mut record.fields,
                                    &format!("scene/clues/{i}/text"),
                                    text.clone(),
                                )?;
                            }
                        }
                    }
                }
            }
            Payload::Character => {
                for key in ["aliases", "profile"] {
                    if let Some(value) = map.remove(key) {
                        leaves(&mut record.fields, key, value)?;
                    }
                }
            }
            Payload::Lore => {
                for key in ["attributes", "sources"] {
                    if let Some(value) = map.remove(key) {
                        leaves(&mut record.fields, key, value)?;
                    }
                }
            }
            Payload::Rule => {
                if map.len() > 1024 {
                    return Err("SEARCH_RECORD_LIMIT".into());
                }
                for (key, value) in map {
                    if key.len() > 256 {
                        return Err("SEARCH_RECORD_LIMIT".into());
                    }
                    leaves(&mut record.fields, &key, value)?;
                }
            }
            Payload::None => {}
        }
    }
    valid(&record)?;
    Ok(record)
}
fn valid(record: &Record) -> Result<(), String> {
    if record.fields.len() > 256 || record.title.len() > 4096 {
        return Err("SEARCH_RECORD_LIMIT".into());
    }
    let c = &record.context;
    if !ids::valid_id(&record.id)
        || record
            .occurrence
            .as_deref()
            .is_some_and(|s| !ids::valid_id(s))
        || [
            c.map_id.as_deref(),
            c.layer_id.as_deref(),
            c.board_id.as_deref(),
            c.asset_id.as_deref(),
            c.asset_version_id.as_deref(),
            c.work_id.as_deref(),
            c.usage_id.as_deref(),
            c.document_id.as_deref(),
            c.chapter_id.as_deref(),
            c.node_id.as_deref(),
            c.variant_id.as_deref(),
            c.block_id.as_deref(),
            c.world_id.as_deref(),
        ]
        .into_iter()
        .flatten()
        .any(|s| !ids::valid_id(s))
        || !(1..=MAX_SAFE).contains(&record.revision)
        || [c.document_revision, c.block_revision, c.usage_revision]
            .into_iter()
            .flatten()
            .any(|n| !(1..=MAX_SAFE).contains(&n))
    {
        return Err(INVALID.into());
    }
    Ok(())
}
pub(super) fn hash(record: &Record) -> Result<String, String> {
    Ok(digest(serde_jcs::to_vec(record).map_err(|_| INVALID)?))
}
pub(super) fn target(project: &str, kind: Kind, record: &Record) -> Result<Target, String> {
    let mut uri = format!("vss://project/{project}/{}/{}", kind.name(), record.id);
    if let Some(item) = &record.occurrence {
        uri.push_str(&format!("?occurrence={item}"));
    }
    Ok(Target {
        project_id: project.into(),
        kind,
        id: record.id.clone(),
        occurrence: record.occurrence.clone(),
        context: record.context.clone(),
        revision: record.revision,
        sha256: hash(record)?,
        uri,
        selection: None,
    })
}
pub(super) fn get(db: &Connection, project: &str, key: &Key) -> Result<Record, String> {
    filtered(db, project, key, None, None)
}
pub(super) fn filtered(
    db: &Connection,
    project: &str,
    key: &Key,
    work: Option<&str>,
    world: Option<&str>,
) -> Result<Record, String> {
    if !ids::valid_id(&key.id)
        || key
            .occurrence
            .as_deref()
            .is_some_and(|id| !ids::valid_id(id))
    {
        return Err(INVALID.into());
    }
    for spec in providers::available_specs(db)?
        .into_iter()
        .filter(|s| s.kind == key.kind && s.occurrence == key.occurrence.is_some())
    {
        let mut q = db.prepare_cached(&spec.lookup).map_err(sql_error)?;
        let mut rows = q
            .query(params![project, work, world, key.id, key.occurrence])
            .map_err(sql_error)?;
        while let Some(row) = rows.next().map_err(sql_error)? {
            let record = decode(row, spec.payload)?;
            if record.occurrence == key.occurrence {
                return Ok(record);
            }
        }
    }
    Err(MISSING.into())
}

/// Scope membership only, for a target already decoded and hashed by the
/// canonical reference reader in this same SQLite transaction. SELECT 1 prunes
/// unused body/metadata projections rather than decoding them a second time.
pub(super) fn allows(db: &Connection, query: &Query, target: &Target) -> Result<bool, String> {
    for spec in providers::available_specs(db)?
        .into_iter()
        .filter(|s| s.kind == target.kind && s.occurrence == target.occurrence.is_some())
    {
        let mut statement = db.prepare_cached(&spec.membership).map_err(sql_error)?;
        let mut rows = statement
            .query(params![
                query.project_id,
                query.filter_work_id,
                query.world_id,
                target.id,
                target.occurrence
            ])
            .map_err(sql_error)?;
        if rows.next().map_err(sql_error)?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}
