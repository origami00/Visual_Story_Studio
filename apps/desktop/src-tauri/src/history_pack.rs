//! Lossless, non-authoritative copies of selected immutable history and its
//! parent/audit evidence. No SQL in a package is executed; no source is mutated.
use crate::{
    ids, manuscripts, recovery_read, save::sql_error, screenplay_history, snapshots, variants,
};
use flate2::{Compression, Decompress, FlushDecompress, Status, write::ZlibEncoder};
use rusqlite::{Connection, Row, params, types::ValueRef};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    sync::atomic::{AtomicBool, Ordering},
};
mod compat;
mod limits;
#[cfg(test)]
mod studio_tests;
use compat::{preflight_source, validate_script_snapshot};
const INVALID: &str = "HISTORY_PACK_INVALID";
const BUDGET: &str = "HISTORY_PACK_BUDGET";
pub(crate) const MAX_FILE: usize = 32 * 1024 * 1024;
const MAX_RAW: usize = 64 * 1024 * 1024;
const MAX_EXPANDED: usize = 128 * 1024 * 1024;
const MAX_ROWS: usize = 8192;
const MAGIC: &[u8; 8] = b"VSSHPK1\n";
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
    Assembly {
        work_id: String,
        document_id: String,
    },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub project_id: String,
    pub target: Target,
    #[serde(deserialize_with = "limits::vec64")]
    pub version_ids: Vec<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "camelCase",
    deny_unknown_fields
)]
enum Cell {
    Null,
    Integer(i64),
    Text(String),
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Evidence {
    table: String,
    #[serde(deserialize_with = "limits::vec64")]
    columns: Vec<String>,
    #[serde(deserialize_with = "limits::vec64")]
    cells: Vec<Cell>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Unit {
    pub id: String,
    pub title: String,
    pub text_hash: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Version {
    pub id: String,
    pub number: i64,
    pub parent: Option<String>,
    pub snapshot_hash: String,
    pub row_hash: String,
    pub selected: bool,
    #[serde(deserialize_with = "limits::units")]
    pub units: Vec<Unit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrangement: Option<crate::assembly::Layout>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Package {
    schema: String,
    environment: String,
    pub request: Request,
    #[serde(deserialize_with = "limits::versions")]
    pub versions: Vec<Version>,
    #[serde(deserialize_with = "limits::rows")]
    rows: Vec<Evidence>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[serde(deserialize_with = "limits::vec64")]
    limitations: Vec<String>,
    #[serde(deserialize_with = "limits::blobs")]
    blobs: BTreeMap<String, String>,
    #[serde(skip)]
    blob_bytes: usize,
    #[serde(skip)]
    logical_bytes: usize,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Summary {
    pub sha256: String,
    pub project_id: String,
    pub target: Target,
    pub versions: Vec<Version>,
    pub source_bytes: usize,
    pub unique_bytes: usize,
    pub json_bytes: usize,
    pub package_bytes: usize,
    pub evidence_rows: usize,
    pub read_only: bool,
    pub source_authenticated: bool,
    pub limitations: Vec<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Listed {
    pub id: String,
    pub number: i64,
    pub kind: String,
    pub label: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Listing {
    pub items: Vec<Listed>,
    pub next_before: Option<i64>,
}
pub(crate) fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn seal(value: &impl Serialize) -> Result<String, String> {
    Ok(hash(&serde_jcs::to_vec(value).map_err(|_| INVALID)?))
}
pub(crate) fn check(flag: &AtomicBool) -> Result<(), String> {
    if flag.load(Ordering::Acquire) {
        Err("HISTORY_PACK_CANCELLED".into())
    } else {
        Ok(())
    }
}
fn subject(target: &Target) -> (&str, &str, &str) {
    match target {
        Target::Novel {
            work_id,
            document_id,
        }
        | Target::Screenplay {
            work_id,
            document_id,
        }
        | Target::Assembly {
            work_id,
            document_id,
        } => ("document", document_id, work_id),
        Target::Variant {
            work_id,
            variant_id,
            ..
        } => ("content_variant", variant_id, work_id),
    }
}
fn scope(db: &Connection, project: &str, target: &Target) -> Result<(), String> {
    let (_, id, work) = subject(target);
    if !ids::valid_id(project) || !ids::valid_id(id) || !ids::valid_id(work) {
        return Err(INVALID.into());
    }
    match target {
        Target::Novel { document_id, .. } => {
            let w = manuscripts::get(db, project, document_id)?;
            if w.id != work {
                return Err(INVALID.into());
            }
        }
        Target::Screenplay { document_id, .. } => {
            let s = crate::screenplay::get(db, project, document_id)?;
            if s.work_id != work {
                return Err(INVALID.into());
            }
        }
        Target::Assembly { document_id, .. } => {
            crate::assembly::history::archive_current(db, project, work, document_id)?;
        }
        Target::Variant {
            variant_id,
            node_id,
            ..
        } => {
            let v = variants::get(db, project, work, variant_id)?;
            if &v.node_id != node_id {
                return Err(INVALID.into());
            }
        }
    };
    Ok(())
}
pub(crate) fn list(
    db: &Connection,
    project: &str,
    target: &Target,
    before: Option<i64>,
) -> Result<Listing, String> {
    preflight_source(db, project, target)?;
    scope(db, project, target)?;
    if before.is_some_and(|n| n < 1) {
        return Err(INVALID.into());
    }
    let (kind, id, _) = subject(target);
    let mut q=db.prepare("SELECT id,revision_number,revision_kind,substr(COALESCE(CASE WHEN json_valid(operation_summary) THEN json_extract(operation_summary,'$.name') ELSE operation_summary END,'历史检查点'),1,160) FROM revisions WHERE environment_id='development' AND project_id=?1 AND subject_type=?2 AND subject_id=?3 AND (?4 IS NULL OR revision_number<?4) ORDER BY revision_number DESC LIMIT 65").map_err(sql_error)?;
    let mut items = q
        .query_map(params![project, kind, id, before], |r| {
            Ok(Listed {
                id: r.get(0)?,
                number: r.get(1)?,
                kind: r.get(2)?,
                label: r.get(3)?,
            })
        })
        .map_err(sql_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_error)?;
    let more = items.len() > 64;
    items.truncate(64);
    Ok(Listing {
        next_before: more.then(|| items.last().unwrap().number),
        items,
    })
}
impl Package {
    fn blob(&mut self, text: String) -> Result<String, String> {
        self.logical_bytes = self.logical_bytes.checked_add(text.len()).ok_or(BUDGET)?;
        if self.logical_bytes > MAX_EXPANDED {
            return Err(BUDGET.into());
        }
        let key = hash(text.as_bytes());
        if text.len() > MAX_RAW {
            return Err(BUDGET.into());
        }
        if let Some(prior) = self.blobs.get(&key) {
            if prior != &text {
                return Err(INVALID.into());
            }
        } else {
            if self.blob_bytes.saturating_add(text.len()) > MAX_RAW
                || self.blobs.len() >= MAX_ROWS * 32
            {
                return Err(BUDGET.into());
            }
            self.blob_bytes += text.len();
            self.blobs.insert(key.clone(), text);
        }
        Ok(key)
    }
    fn capture(&mut self, table: &str, row: &Row<'_>) -> Result<Evidence, String> {
        let columns = row
            .as_ref()
            .column_names()
            .map(|s| s.to_string())
            .collect::<Vec<_>>();
        let mut cells = vec![];
        for i in 0..columns.len() {
            cells.push(match row.get_ref(i).map_err(sql_error)? {
                ValueRef::Null => Cell::Null,
                ValueRef::Integer(n) => {
                    if n.unsigned_abs() > serde_jcs::MAX_SAFE_INTEGER {
                        return Err(INVALID.into());
                    }
                    Cell::Integer(n)
                }
                ValueRef::Text(raw) => {
                    Cell::Text(self.blob(std::str::from_utf8(raw).map_err(|_| INVALID)?.into())?)
                }
                _ => return Err(INVALID.into()),
            });
        }
        let item = Evidence {
            table: table.into(),
            columns,
            cells,
        };
        if !self.rows.contains(&item) {
            if self.rows.len() >= MAX_ROWS {
                return Err(BUDGET.into());
            }
            self.rows.push(item.clone());
        }
        Ok(item)
    }
    fn cell<'a>(&'a self, row: &'a Evidence, name: &str) -> Result<&'a Cell, String> {
        let index = row.columns.iter().position(|s| s == name).ok_or(INVALID)?;
        row.cells.get(index).ok_or_else(|| INVALID.into())
    }
    fn text<'a>(&'a self, row: &'a Evidence, name: &str) -> Result<&'a str, String> {
        if let Cell::Text(key) = self.cell(row, name)? {
            self.blobs
                .get(key)
                .map(String::as_str)
                .ok_or_else(|| INVALID.into())
        } else {
            Err(INVALID.into())
        }
    }
    fn optional<'a>(&'a self, row: &'a Evidence, name: &str) -> Result<Option<&'a str>, String> {
        match self.cell(row, name)? {
            Cell::Null => Ok(None),
            Cell::Text(_) => self.text(row, name).map(Some),
            _ => Err(INVALID.into()),
        }
    }
    fn integer(&self, row: &Evidence, name: &str) -> Result<i64, String> {
        if let Cell::Integer(n) = self.cell(row, name)? {
            Ok(*n)
        } else {
            Err(INVALID.into())
        }
    }
    pub fn summary(&self, bytes: &[u8]) -> Result<Summary, String> {
        self.validate()?;
        let mut source_bytes = 0usize;
        for r in &self.rows {
            for c in &r.cells {
                if let Cell::Text(key) = c {
                    source_bytes = source_bytes
                        .checked_add(self.blobs[key].len())
                        .ok_or(BUDGET)?;
                }
            }
        }
        for v in &self.versions {
            for u in &v.units {
                source_bytes = source_bytes
                    .checked_add(self.blobs[&u.text_hash].len())
                    .ok_or(BUDGET)?;
            }
        }
        Ok(Summary {
            sha256: hash(bytes),
            project_id: self.request.project_id.clone(),
            target: self.request.target.clone(),
            versions: self.versions.clone(),
            source_bytes,
            unique_bytes: self.blobs.values().map(String::len).sum(),
            json_bytes: serde_jcs::to_vec(self).map_err(|_| INVALID)?.len(),
            package_bytes: bytes.len(),
            evidence_rows: self.rows.len(),
            read_only: true,
            source_authenticated: false,
            limitations: compat::scope_notes(&self.request.target),
        })
    }
    pub fn text_page(
        &self,
        version: &str,
        unit: &str,
        start: usize,
    ) -> Result<recovery_read::TextPage, String> {
        let v = self
            .versions
            .iter()
            .find(|v| v.id == version)
            .ok_or(INVALID)?;
        let u = v.units.iter().find(|u| u.id == unit).ok_or(INVALID)?;
        let text = self.blobs.get(&u.text_hash).ok_or(INVALID)?;
        recovery_read::page(
            &recovery_read::Text {
                title: u.title.clone(),
                text: text.clone(),
            },
            start,
        )
    }
    fn validate_audit(&self) -> Result<(), String> {
        let (kind, target, work) = subject(&self.request.target);
        let transactions = self
            .rows
            .iter()
            .filter(|r| r.table == "revisions")
            .map(|r| self.text(r, "transaction_id"))
            .collect::<Result<BTreeSet<_>, _>>()?;
        let mut operations = BTreeMap::new();
        let mut sessions = BTreeMap::new();
        let mut commands = BTreeSet::new();
        let mut primary_transactions = BTreeSet::new();
        for row in &self.rows {
            match row.table.as_str() {
                "edit_sessions" => {
                    let id = self.text(row, "id")?;
                    if !ids::valid_id(id)
                        || sessions.insert(id, row).is_some()
                        || self.integer(row, "closed_at")? < 0
                    {
                        return Err(INVALID.into());
                    }
                    let editor = match self.request.target {
                        Target::Screenplay { .. } => "screenplay",
                        Target::Assembly { .. } => "assembly",
                        _ => "novel",
                    };
                    if self.text(row, "editor_type")? != editor
                        || if kind == "document" {
                            self.optional(row, "document_id")? != Some(target)
                                || self.optional(row, "variant_id")?.is_some()
                        } else {
                            self.optional(row, "variant_id")? != Some(target)
                                || self.optional(row, "document_id")?.is_some()
                        }
                    {
                        return Err(INVALID.into());
                    }
                }
                "edit_operations" => {
                    let id = self.text(row, "id")?;
                    if !ids::valid_id(id)
                        || operations.insert(id, row).is_some()
                        || !transactions.contains(self.text(row, "transaction_id")?)
                    {
                        return Err(INVALID.into());
                    }
                    let _: serde_json::Value =
                        limits::value(self.text(row, "operation_data_json")?)?;
                    if let Some(raw) = self.optional(row, "inverse_data_json")? {
                        let _: serde_json::Value = limits::value(raw)?;
                    }
                    if self.text(row, "target_type")? == "comment" {
                        crate::annotations::validate_archive_operation(
                            self.text(row, "operation_type")?,
                            self.text(row, "target_id")?,
                            self.text(row, "operation_data_json")?,
                            self.text(row, "inverse_data_json")?,
                        )?;
                    }
                }
                "variant_relations" if !compat::allowed_relation(self, row)? => {
                    return Err(INVALID.into());
                }
                _ => {}
            }
        }
        for row in &self.rows {
            if row.table == "edit_operations"
                && !sessions.contains_key(self.text(row, "session_id")?)
            {
                return Err(INVALID.into());
            }
            if row.table != "command_receipts" {
                continue;
            }
            let command = self.text(row, "command_id")?;
            if !ids::valid_id(command)
                || !commands.insert(command)
                || !transactions.contains(self.text(row, "transaction_id")?)
            {
                return Err(INVALID.into());
            }
            let op = operations
                .get(self.text(row, "operation_id")?)
                .ok_or(INVALID)?;
            for field in [
                "session_id",
                "transaction_id",
                "operation_group_id",
                "command_id",
            ] {
                if self.text(op, field)? != self.text(row, field)? {
                    return Err(INVALID.into());
                }
            }
            if self.text(op, "operation_type")? != self.text(row, "command_type")?
                || self.integer(row, "result_schema_version")? != 1
            {
                return Err(INVALID.into());
            }
            let _: serde_json::Value = limits::value(self.text(row, "result_json")?)?;
            let digest = self.text(row, "request_hash")?;
            if digest.len() != 64
                || !digest
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(INVALID.into());
            }
            if (self.text(op, "target_type")? == kind && self.text(op, "target_id")? == target)
                || (matches!(self.request.target, Target::Novel { .. })
                    && self.text(op, "target_type")? == "work"
                    && self.text(op, "target_id")? == work)
            {
                primary_transactions.insert(self.text(row, "transaction_id")?);
            }
        }
        for v in self.versions.iter().filter(|v| v.selected) {
            let row = self
                .rows
                .iter()
                .find(|r| r.table == "revisions" && self.text(r, "id").ok() == Some(v.id.as_str()))
                .ok_or(INVALID)?;
            if !primary_transactions.contains(self.text(row, "transaction_id")?) {
                return Err(INVALID.into());
            }
        }
        Ok(())
    }
    fn validate(&self) -> Result<(), String> {
        self.validate_with_budget(&limits::Budget::new(None))
    }
    fn validate_with_budget(&self, budget: &limits::Budget<'_>) -> Result<(), String> {
        budget.check()?;
        if self.versions.iter().map(|v| v.units.len()).sum::<usize>() > 20_000 {
            return Err(BUDGET.into());
        }
        if self.schema == "vss.history-pack.v2"
            && self.limitations != compat::scope_notes(&self.request.target)
        {
            return Err(INVALID.into());
        }
        if !["vss.history-pack.v1", "vss.history-pack.v2"].contains(&self.schema.as_str())
            || self.environment != "development"
            || !ids::valid_id(&self.request.project_id)
            || self.request.version_ids.is_empty()
            || self.request.version_ids.len() > 64
            || self.versions.len() > 256
            || self.rows.len() > MAX_ROWS
            || self.blobs.len() > MAX_ROWS * 32
            || self.blobs.values().map(String::len).sum::<usize>() > MAX_RAW
        {
            return Err(INVALID.into());
        }
        if self.schema == "vss.history-pack.v1"
            && (!self.limitations.is_empty()
                || matches!(self.request.target, Target::Assembly { .. })
                || self.versions.iter().any(|v| v.arrangement.is_some()))
        {
            return Err(INVALID.into());
        }
        let mut expanded = 0usize;
        for key in self
            .rows
            .iter()
            .flat_map(|r| r.cells.iter())
            .filter_map(|c| {
                if let Cell::Text(key) = c {
                    Some(key)
                } else {
                    None
                }
            })
            .chain(
                self.versions
                    .iter()
                    .flat_map(|v| v.units.iter().map(|u| &u.text_hash)),
            )
        {
            expanded = expanded
                .checked_add(self.blobs.get(key).ok_or(INVALID)?.len())
                .ok_or(BUDGET)?;
            if expanded > MAX_EXPANDED {
                return Err(BUDGET.into());
            }
        }
        let (kind, target, work) = subject(&self.request.target);
        if !ids::valid_id(target) || !ids::valid_id(work) {
            return Err(INVALID.into());
        }
        if let Target::Variant { node_id, .. } = &self.request.target
            && !ids::valid_id(node_id)
        {
            return Err(INVALID.into());
        }
        let selected = self
            .request
            .version_ids
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>();
        if selected.len() != self.request.version_ids.len() {
            return Err(INVALID.into());
        }
        let mut used = BTreeSet::new();
        let mut unique_rows = BTreeSet::new();
        let mut revisions = BTreeMap::new();
        for row in &self.rows {
            budget.check()?;
            if ![
                "revisions",
                "edit_operations",
                "command_receipts",
                "edit_sessions",
                "variant_relations",
            ]
            .contains(&row.table.as_str())
                || row.columns.is_empty()
                || row.columns.len() != row.cells.len()
                || row.columns.len() > 64
                || row.columns.iter().collect::<BTreeSet<_>>().len() != row.columns.len()
                || !unique_rows.insert(seal(row)?)
            {
                return Err(INVALID.into());
            }
            for cell in &row.cells {
                if let Cell::Text(key) = cell {
                    if !self.blobs.contains_key(key) {
                        return Err(INVALID.into());
                    }
                    used.insert(key.clone());
                }
            }
            if row.table != "variant_relations"
                && (self.text(row, "project_id")? != self.request.project_id
                    || self.text(row, "environment_id")? != "development")
            {
                return Err(INVALID.into());
            }
            if row.table == "revisions" {
                let id = self.text(row, "id")?;
                let raw = self.text(row, "snapshot_json")?;
                let _: serde_json::Value = limits::value(raw)?;
                if self.text(row, "subject_type")? != kind
                    || self.text(row, "subject_id")? != target
                    || self.optional(row, "snapshot_ref")?.is_some()
                    || self.text(row, "integrity_status")? != "verified"
                    || hash(raw.as_bytes()) != self.text(row, "snapshot_hash")?
                    || !ids::valid_id(id)
                    || revisions.insert(id, row).is_some()
                {
                    return Err(INVALID.into());
                }
            }
            if row.table == "edit_sessions"
                && (self.text(row, "status")? != "closed"
                    || self.optional(row, "lease_token")?.is_some()
                    || self.optional(row, "lease_expires_at")?.is_some())
            {
                return Err(INVALID.into());
            }
        }
        self.validate_audit()?;
        let mut numbers = BTreeSet::new();
        let mut seen = BTreeSet::new();
        for v in &self.versions {
            budget.check()?;
            if !v.selected && v.arrangement.is_some() {
                return Err(INVALID.into());
            }
            if !seen.insert(v.id.clone())
                || !ids::valid_id(&v.id)
                || v.number < 1
                || !numbers.insert(v.number)
                || v.units.len() > 20_000
                || v.selected != selected.contains(&v.id)
            {
                return Err(INVALID.into());
            }
            let row = revisions.get(v.id.as_str()).ok_or(INVALID)?;
            if self.integer(row, "revision_number")? != v.number
                || self.optional(row, "parent_revision_id")? != v.parent.as_deref()
                || self.text(row, "snapshot_hash")? != v.snapshot_hash
                || seal(row)? != v.row_hash
            {
                return Err(INVALID.into());
            }
            if let Some(parent) = &v.parent {
                let p = self
                    .versions
                    .iter()
                    .find(|x| &x.id == parent)
                    .ok_or(INVALID)?;
                if p.number >= v.number {
                    return Err(INVALID.into());
                }
            }
            let mut units = BTreeSet::new();
            for u in &v.units {
                if !(if matches!(self.request.target, Target::Screenplay { .. }) {
                    crate::screenplay::valid_line_key(&u.id)
                } else {
                    ids::valid_id(&u.id)
                }) || !units.insert(&u.id)
                    || !self.blobs.contains_key(&u.text_hash)
                {
                    return Err(INVALID.into());
                }
                used.insert(u.text_hash.clone());
            }
            if v.selected {
                if v.units.is_empty() && !matches!(self.request.target, Target::Assembly { .. }) {
                    return Err(INVALID.into());
                }
                if matches!(self.request.target, Target::Assembly { .. }) {
                    if self.schema == "vss.history-pack.v1" || !v.units.is_empty() {
                        return Err(INVALID.into());
                    }
                    let layout = v.arrangement.as_ref().ok_or(INVALID)?;
                    let raw = limits::value(self.text(row, "snapshot_json")?)?;
                    if raw["schema"] != "vss.assembly_snapshot.v1"
                        || raw["sections"] != serde_json::json!([])
                        || raw["standaloneItems"] != serde_json::json!([])
                        || raw["document"] != serde_json::to_value(layout).map_err(|_| INVALID)?
                        || layout.project_id != self.request.project_id
                        || layout.document_id != target
                        || layout.work_id != work
                        || layout.revision != v.number
                    {
                        return Err(INVALID.into());
                    }
                    crate::assembly::history::validate_archive_layout(layout)?;
                    continue;
                }
                if v.arrangement.is_some() {
                    return Err(INVALID.into());
                }
                let snapshot: serde_json::Value = limits::value(self.text(row, "snapshot_json")?)?;
                let expected: Vec<(String, String, String)> = match &self.request.target {
                    Target::Novel { document_id, .. } => {
                        if snapshot["schema"] != "vss.chapter_snapshot.v1"
                            || snapshot["document"]["id"] != *document_id
                            || snapshot["work"]["id"] != work
                            || snapshot["projectId"] != self.request.project_id
                        {
                            return Err(INVALID.into());
                        }
                        vec![(
                            snapshot["targetBody"]["chapterId"]
                                .as_str()
                                .ok_or(INVALID)?
                                .into(),
                            snapshot["targetBody"]["text"]
                                .as_str()
                                .ok_or(INVALID)?
                                .into(),
                            snapshot["metadata"]["chapterTitle"]
                                .as_str()
                                .ok_or(INVALID)?
                                .into(),
                        )]
                    }
                    Target::Screenplay { document_id, .. } => {
                        let doc = &snapshot["document"];
                        if ![
                            "vss.screenplay_snapshot.v1",
                            "vss.node_screenplay_snapshot.v1",
                        ]
                        .iter()
                        .any(|s| snapshot["schema"] == *s)
                            || doc["documentId"] != *document_id
                            || doc["workId"] != work
                            || doc["projectId"] != self.request.project_id
                        {
                            return Err(INVALID.into());
                        }
                        validate_script_snapshot(self, row, v, &snapshot)?;
                        doc["lines"]
                            .as_array()
                            .ok_or(INVALID)?
                            .iter()
                            .map(|l| {
                                Ok((
                                    l["key"].as_str().ok_or(INVALID)?.into(),
                                    l["text"].as_str().ok_or(INVALID)?.into(),
                                    l["kind"].as_str().ok_or(INVALID)?.into(),
                                ))
                            })
                            .collect::<Result<_, String>>()?
                    }
                    Target::Assembly { .. } => return Err(INVALID.into()),
                    Target::Variant {
                        variant_id,
                        node_id,
                        ..
                    } => {
                        let v = &snapshot["variant"];
                        if snapshot["schema"] != "vss.variant_snapshot.v1"
                            || v["id"] != *variant_id
                            || v["nodeId"] != *node_id
                            || v["workId"] != work
                            || v["projectId"] != self.request.project_id
                        {
                            return Err(INVALID.into());
                        }
                        vec![(
                            variant_id.clone(),
                            v["text"].as_str().ok_or(INVALID)?.into(),
                            v["name"].as_str().ok_or(INVALID)?.into(),
                        )]
                    }
                };
                if expected.len() != v.units.len()
                    || expected.iter().zip(&v.units).any(|((id, text, title), u)| {
                        *id != u.id || hash(text.as_bytes()) != u.text_hash || *title != u.title
                    })
                {
                    return Err(INVALID.into());
                }
            }
        }
        if revisions.len() != self.versions.len()
            || !selected.is_subset(&seen)
            || used.len() != self.blobs.len()
            || self
                .blobs
                .iter()
                .any(|(key, text)| hash(text.as_bytes()) != *key)
        {
            return Err(INVALID.into());
        }
        Ok(())
    }
}
fn raw_rows(
    db: &Connection,
    p: &mut Package,
    table: &str,
    sql: &str,
    values: impl rusqlite::Params,
    flag: &AtomicBool,
) -> Result<Vec<Evidence>, String> {
    let mut q = db.prepare(sql).map_err(sql_error)?;
    let mut rows = q.query(values).map_err(sql_error)?;
    let mut out = vec![];
    while let Some(r) = rows.next().map_err(sql_error)? {
        check(flag)?;
        out.push(p.capture(table, r)?);
    }
    Ok(out)
}
pub(crate) fn build(
    db: &Connection,
    project: &str,
    request: &Request,
    flag: &AtomicBool,
) -> Result<Package, String> {
    let budget = limits::Budget::new(Some(flag));
    budget.check()?;
    if request.project_id != project
        || request.version_ids.is_empty()
        || request.version_ids.len() > 64
        || request.version_ids.iter().any(|id| !ids::valid_id(id))
    {
        return Err(INVALID.into());
    }
    preflight_source(db, project, &request.target)?;
    scope(db, project, &request.target)?;
    let mut request = request.clone();
    request.version_ids.sort();
    if request.version_ids.windows(2).any(|v| v[0] == v[1]) {
        return Err(INVALID.into());
    }
    let mut p = Package {
        schema: "vss.history-pack.v2".into(),
        environment: "development".into(),
        request,
        versions: vec![],
        rows: vec![],
        limitations: vec![],
        blobs: BTreeMap::new(),
        blob_bytes: 0,
        logical_bytes: 0,
    };
    let scope_target = p.request.target.clone();
    let (kind, target, work) = subject(&scope_target);
    let kind = kind.to_owned();
    let target = target.to_owned();
    let work = work.to_owned();
    let mut pending = p.request.version_ids.clone();
    let mut seen = BTreeSet::new();
    let mut transactions = BTreeSet::new();
    while let Some(id) = pending.pop() {
        budget.check()?;
        if !seen.insert(id.clone()) {
            continue;
        }
        if seen.len() > 256 {
            return Err(BUDGET.into());
        }
        let rows = raw_rows(
            db,
            &mut p,
            "revisions",
            "SELECT * FROM revisions WHERE id=?1 AND project_id=?2 AND environment_id='development' AND subject_type=?3 AND subject_id=?4",
            params![id, project, kind, target],
            flag,
        )?;
        let row = rows.first().ok_or(INVALID)?;
        let parent = p.optional(row, "parent_revision_id")?.map(str::to_owned);
        if let Some(parent) = &parent {
            pending.push(parent.clone())
        }
        transactions.insert(p.text(row, "transaction_id")?.to_owned());
        let selected = p.request.version_ids.contains(&id);
        let raw = limits::value(p.text(row, "snapshot_json")?)?;
        if let Some(owner) = compat::node_owner(&raw)? {
            let transaction = p.text(row, "transaction_id")?.to_owned();
            let refs = raw_rows(
                db,
                &mut p,
                "edit_operations",
                "SELECT * FROM edit_operations WHERE environment_id='development' AND project_id=?1 AND transaction_id=?2 ORDER BY id",
                params![project, transaction],
                flag,
            )?;
            for operation in refs {
                if p.text(&operation, "operation_type")? == "screenplay.variant_content" {
                    let data = limits::value(p.text(&operation, "operation_data_json")?)?;
                    let reference = data["aggregateRevisionId"]
                        .as_str()
                        .filter(|id| ids::valid_id(id))
                        .ok_or(INVALID)?;
                    pending.push(reference.into());
                }
            }
            let relation = raw_rows(
                db,
                &mut p,
                "variant_relations",
                "SELECT * FROM variant_relations WHERE source_variant_id=?1 AND target_variant_id=?2 AND relation_type=?3 ORDER BY id",
                params![
                    owner.source_variant_id,
                    owner.variant_id,
                    owner.relation_type
                ],
                flag,
            )?;
            if relation.len() != 1 {
                return Err(INVALID.into());
            }
        }
        let mut units = vec![];
        let mut arrangement = None;
        if selected {
            let raw: serde_json::Value = limits::value(p.text(row, "snapshot_json")?)?;
            let expected = match &p.request.target {
                Target::Novel { .. } => "vss.chapter_snapshot.v1",
                Target::Screenplay { .. } => "vss.screenplay_snapshot.v1",
                Target::Variant { .. } => "vss.variant_snapshot.v1",
                Target::Assembly { .. } => "vss.assembly_snapshot.v1",
            };
            if raw["schema"] != expected
                && !(matches!(p.request.target, Target::Screenplay { .. })
                    && raw["schema"] == "vss.node_screenplay_snapshot.v1")
            {
                return Err("HISTORY_PACK_UNSUPPORTED".into());
            }
            match &p.request.target.clone() {
                Target::Novel { document_id, .. } => {
                    let w = manuscripts::get(db, project, document_id)?;
                    let summary: serde_json::Value =
                        limits::value(p.text(row, "operation_summary")?)?;
                    let chapter = summary["chapterId"].as_str().ok_or(INVALID)?;
                    let text = snapshots::preview(db, project, &w, chapter, &id)?;
                    let title = summary["chapterTitle"].as_str().ok_or(INVALID)?.to_owned();
                    units.push(Unit {
                        id: chapter.into(),
                        title,
                        text_hash: p.blob(text)?,
                    });
                }
                Target::Assembly { document_id, .. } => {
                    arrangement = Some(crate::assembly::history::archive_version(
                        db,
                        project,
                        &work,
                        document_id,
                        &id,
                    )?);
                }
                Target::Screenplay { document_id, .. } => {
                    let s =
                        screenplay_history::history_version(db, project, &work, document_id, &id)?
                            .snapshot;
                    for l in s.lines {
                        units.push(Unit {
                            id: l.key,
                            title: l.kind,
                            text_hash: p.blob(l.text)?,
                        });
                    }
                }
                Target::Variant { variant_id, .. } => {
                    let v =
                        variants::history_version(db, project, &work, variant_id, &id)?.snapshot;
                    units.push(Unit {
                        id: v.id,
                        title: v.name,
                        text_hash: p.blob(v.text)?,
                    });
                }
            }
        }
        p.versions.push(Version {
            id,
            number: p.integer(row, "revision_number")?,
            parent,
            snapshot_hash: p.text(row, "snapshot_hash")?.into(),
            row_hash: seal(row)?,
            selected,
            units,
            arrangement,
        });
    }
    for transaction in transactions {
        raw_rows(
            db,
            &mut p,
            "edit_operations",
            "SELECT * FROM edit_operations WHERE project_id=?1 AND environment_id='development' AND transaction_id=?2 ORDER BY id",
            params![project, transaction],
            flag,
        )?;
        raw_rows(
            db,
            &mut p,
            "command_receipts",
            "SELECT * FROM command_receipts WHERE project_id=?1 AND environment_id='development' AND transaction_id=?2 ORDER BY command_id",
            params![project, transaction],
            flag,
        )?;
        raw_rows(
            db,
            &mut p,
            "edit_sessions",
            "SELECT * FROM edit_sessions WHERE project_id=?1 AND environment_id='development' AND id IN(SELECT session_id FROM edit_operations WHERE project_id=?1 AND environment_id='development' AND transaction_id=?2 UNION SELECT session_id FROM command_receipts WHERE project_id=?1 AND environment_id='development' AND transaction_id=?2) ORDER BY id",
            params![project, transaction],
            flag,
        )?;
    }
    if let Target::Variant { variant_id, .. } = &p.request.target.clone() {
        let wrong:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM variant_relations r JOIN content_variants a ON a.id=r.source_variant_id JOIN story_nodes na ON na.id=a.node_id JOIN content_variants b ON b.id=r.target_variant_id JOIN story_nodes nb ON nb.id=b.node_id WHERE (r.source_variant_id=?1 OR r.target_variant_id=?1) AND (na.work_id<>?2 OR nb.work_id<>?2))",params![variant_id,work],|r|r.get(0)).map_err(sql_error)?;
        if wrong {
            return Err(INVALID.into());
        }
        raw_rows(
            db,
            &mut p,
            "variant_relations",
            "SELECT * FROM variant_relations WHERE source_variant_id=?1 OR target_variant_id=?1 ORDER BY id",
            [variant_id],
            flag,
        )?;
    }
    p.limitations = compat::scope_notes(&p.request.target);
    p.rows.sort_by_cached_key(|r| seal(r).unwrap_or_default());
    p.versions.sort_by_key(|v| v.number);
    p.validate_with_budget(&budget)?;
    budget.check()?;
    Ok(p)
}
pub(crate) fn encode(p: &Package, flag: &AtomicBool) -> Result<Vec<u8>, String> {
    let budget = limits::Budget::new(Some(flag));
    budget.check()?;
    p.validate_with_budget(&budget)?;
    let raw = serde_jcs::to_vec(p).map_err(|_| INVALID)?;
    if raw.len() > MAX_RAW {
        return Err(BUDGET.into());
    }
    let mut writer = ZlibEncoder::new(Vec::new(), Compression::default());
    for chunk in raw.chunks(64 * 1024) {
        budget.check()?;
        writer.write_all(chunk).map_err(|_| INVALID)?;
    }
    let zipped = writer.finish().map_err(|_| INVALID)?;
    if zipped.len() + 48 > MAX_FILE {
        return Err(BUDGET.into());
    }
    let mut bytes = Vec::with_capacity(48 + zipped.len());
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&(raw.len() as u64).to_le_bytes());
    bytes.extend_from_slice(&Sha256::digest(&raw));
    bytes.extend_from_slice(&zipped);
    budget.check()?;
    Ok(bytes)
}
pub(crate) fn decode(bytes: &[u8], flag: &AtomicBool) -> Result<Package, String> {
    let budget = limits::Budget::new(Some(flag));
    budget.check()?;
    if bytes.len() < 49 || bytes.len() > MAX_FILE || &bytes[..8] != MAGIC {
        return Err(INVALID.into());
    }
    let len = usize::try_from(u64::from_le_bytes(
        bytes[8..16].try_into().map_err(|_| INVALID)?,
    ))
    .map_err(|_| BUDGET)?;
    if len > MAX_RAW {
        return Err(BUDGET.into());
    }
    let compressed = &bytes[48..];
    let mut decoder = Decompress::new(true);
    let mut raw = Vec::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        budget.check()?;
        let before_in = decoder.total_in();
        let before_out = decoder.total_out();
        let status = decoder
            .decompress(
                &compressed[before_in as usize..],
                &mut buffer,
                FlushDecompress::None,
            )
            .map_err(|_| INVALID)?;
        let n = (decoder.total_out() - before_out) as usize;
        if raw.len().saturating_add(n) > len {
            return Err(BUDGET.into());
        }
        raw.extend_from_slice(&buffer[..n]);
        if status == Status::StreamEnd {
            break;
        }
        if decoder.total_in() == before_in && n == 0 {
            return Err(INVALID.into());
        }
    }
    if raw.len() != len
        || decoder.total_in() as usize != compressed.len()
        || Sha256::digest(&raw)[..] != bytes[16..48]
    {
        return Err(INVALID.into());
    }
    limits::inspect(&raw, &budget)?;
    let p: Package = serde_json::from_slice(&raw).map_err(|e| {
        if e.to_string().contains(BUDGET) {
            BUDGET
        } else {
            INVALID
        }
    })?;
    if serde_jcs::to_vec(&p).map_err(|_| INVALID)? != raw {
        return Err(INVALID.into());
    }
    p.validate_with_budget(&budget)?;
    budget.check()?;
    Ok(p)
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Comparison {
    pub all_equal: bool,
    pub versions: Vec<Compared>,
    pub diagnostic: &'static str,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Compared {
    pub id: String,
    pub equal: bool,
}
pub(crate) fn compare(
    db: &Connection,
    project: &str,
    p: &Package,
    flag: &AtomicBool,
) -> Result<Comparison, String> {
    p.validate()?;
    let live = build(db, project, &p.request, flag)?;
    let versions = p
        .versions
        .iter()
        .map(|v| Compared {
            id: v.id.clone(),
            equal: live.versions.iter().any(|other| {
                other.id == v.id
                    && other.row_hash == v.row_hash
                    && other.snapshot_hash == v.snapshot_hash
                    && other.parent == v.parent
                    && other.units == v.units
                    && other.arrangement == v.arrangement
            }),
        })
        .collect::<Vec<_>>();
    let all_equal = versions.iter().all(|v| v.equal) && live.rows == p.rows;
    Ok(Comparison {
        all_equal,
        versions,
        diagnostic: if all_equal {
            "包内版本、父链及对应事务证据与当前登记项目一致。"
        } else {
            "原项目证据与归档副本不一致；保留两份数据，不进行写回。"
        },
    })
}
#[cfg(test)]
#[path = "history_pack_tests.rs"]
mod tests;
