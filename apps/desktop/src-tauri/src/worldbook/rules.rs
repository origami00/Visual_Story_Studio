use super::{
    BAD_HISTORY, CONFLICT, INVALID, MISSING, SQL_FAILED,
    changes::Change,
    types::{Data, Record, Version, checked, name, note},
};
use crate::{
    ids,
    save::{require_one, sql_error},
};
use rusqlite::{Connection, Row, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const MAX_SAFE: i64 = serde_jcs::MAX_SAFE_INTEGER as i64;
type Clause = BTreeMap<String, Value>;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Scope {
    Project,
    World,
    Timeline,
}

impl Scope {
    fn sql(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::World => "world",
            Self::Timeline => "timeline",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Mode {
    Inherit,
    Override,
    Extend,
    Disable,
}

impl Mode {
    fn sql(self) -> &'static str {
        match self {
            Self::Inherit => "inherit",
            Self::Override => "override",
            Self::Extend => "extend",
            Self::Disable => "disable",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct RuleFields {
    pub rule_scope: Scope,
    pub world_id: Option<String>,
    pub timeline_id: Option<String>,
    pub rule_set_id: String,
    pub name: String,
    pub description: String,
    pub condition_values: Clause,
    pub consequence_values: Clause,
    pub inheritance_mode: Mode,
    pub supersedes_rule_id: Option<String>,
    pub priority: i64,
}

impl RuleFields {
    fn validate(&self) -> Result<(), String> {
        let mode = self.inheritance_mode;
        checked(
            name(&self.name)
                && name(&self.rule_set_id)
                && self.rule_set_id.trim() == self.rule_set_id
                && note(&self.description)
                && (-MAX_SAFE..=MAX_SAFE).contains(&self.priority)
                && clause_valid(&self.condition_values)
                && clause_valid(&self.consequence_values)
                && ((mode == Mode::Inherit) == self.supersedes_rule_id.is_none())
                && (mode != Mode::Disable
                    || (self.condition_values.is_empty() && self.consequence_values.is_empty())),
        )
    }

    fn same_scope(&self, other: &Self) -> bool {
        self.rule_scope == other.rule_scope
            && self.world_id == other.world_id
            && self.timeline_id == other.timeline_id
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Rule {
    #[serde(flatten)]
    pub version: Version,
    #[serde(flatten)]
    pub fields: RuleFields,
    pub conflict_status: String,
    pub resolution_note: Option<String>,
    pub conditions: String,
    pub consequences: String,
    pub conflicts_with: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Timeline {
    #[serde(flatten)]
    pub record: Record,
    pub name: String,
    pub world_id: String,
    pub archived: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Calendar {
    #[serde(flatten)]
    pub record: Record,
    pub name: String,
    pub world_id: Option<String>,
    pub epoch: String,
    pub units: String,
    pub conversion: Option<String>,
}

fn clause_valid(values: &Clause) -> bool {
    values.len() <= 64
        && values.iter().all(|(key, value)| {
            name(key)
                && key.trim() == key
                && match value {
                    Value::Null | Value::Bool(_) => true,
                    Value::Number(number) => number
                        .as_f64()
                        .is_some_and(|value| value.abs() <= MAX_SAFE as f64),
                    Value::String(value) => value.len() <= 2000 && !value.contains('\0'),
                    _ => false,
                }
        })
}

fn equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        _ => a == b,
    }
}

fn mismatched_effects<'a>(a: &'a RuleFields, b: &RuleFields) -> Vec<&'a str> {
    if !a.same_scope(b)
        || a.priority != b.priority
        || a.rule_set_id != b.rule_set_id
        || a.inheritance_mode == Mode::Disable
        || b.inheritance_mode == Mode::Disable
        || a.condition_values.iter().any(|(key, value)| {
            b.condition_values
                .get(key)
                .is_some_and(|other| !equal(value, other))
        })
    {
        return Vec::new();
    }
    a.consequence_values
        .iter()
        .filter_map(|(key, value)| {
            b.consequence_values
                .get(key)
                .filter(|other| !equal(value, other))
                .map(|_| key.as_str())
        })
        .collect()
}

fn list<T>(
    db: &Connection,
    sql: &str,
    project: &str,
    read: impl FnMut(&Row<'_>) -> Result<T, String>,
) -> Result<Vec<T>, String> {
    let mut query = db.prepare_cached(sql).map_err(sql_error)?;
    let mut rows = query.query([project]).map_err(sql_error)?;
    let mut result = Vec::new();
    let mut read = read;
    while let Some(row) = rows.next().map_err(sql_error)? {
        result.push(read(row)?);
    }
    Ok(result)
}

fn record(row: &Row<'_>) -> rusqlite::Result<Record> {
    Ok(Record {
        id: row.get(0)?,
        project_id: row.get(1)?,
    })
}

fn display(json: &Value) -> Result<String, String> {
    if json.is_null() || *json == json!({}) || *json == json!([]) {
        return Ok(String::new());
    }
    serde_json::to_string_pretty(json).map_err(|_| SQL_FAILED.into())
}

fn read_json(value: &str) -> Result<Value, String> {
    serde_json::from_str(value).map_err(|_| BAD_HISTORY.into())
}

pub(super) fn scopes(
    db: &Connection,
    project: &str,
) -> Result<(Vec<Calendar>, Vec<Timeline>), String> {
    let timelines = list(
        db,
        "SELECT id,project_id,name,world_id,status='archived' OR deleted_at IS NOT NULL
         FROM timelines WHERE project_id=?1 ORDER BY created_at,id",
        project,
        |row| {
            Ok(Timeline {
                record: record(row).map_err(sql_error)?,
                name: row.get(2).map_err(sql_error)?,
                world_id: row.get(3).map_err(sql_error)?,
                archived: row.get(4).map_err(sql_error)?,
            })
        },
    )?;
    // A calendar can hold arbitrary authored JSON, including alternate
    // conversions and numbers that cannot be represented by the viewer.
    // Keep the established formatting for safely representable definitions.
    let keep_source = |column: &str| {
        format!("EXISTS(SELECT 1 FROM json_tree({column}) j
        WHERE j.type='real' OR (j.type='integer' AND j.atom NOT BETWEEN -9007199254740991 AND 9007199254740991))")
    };
    let sql=format!("SELECT id,project_id,name,world_id,epoch_definition_json,unit_definition_json,conversion_rules_json,
        {},{},{} FROM calendars WHERE project_id=?1 AND status='active' ORDER BY created_at,id",
        keep_source("epoch_definition_json"),keep_source("unit_definition_json"),keep_source("conversion_rules_json"));
    let calendars = list(db, &sql, project, |row| {
        let show = |index: usize| -> Result<String, String> {
            let raw: String = row.get(index).map_err(sql_error)?;
            if row.get::<_, bool>(index + 3).map_err(sql_error)? {
                Ok(raw)
            } else {
                display(&read_json(&raw)?)
            }
        };
        let conversion = show(6)?;
        Ok(Calendar {
            record: record(row).map_err(sql_error)?,
            name: row.get(2).map_err(sql_error)?,
            world_id: row.get(3).map_err(sql_error)?,
            epoch: show(4)?,
            units: show(5)?,
            conversion: (!conversion.is_empty()).then_some(conversion),
        })
    })?;
    Ok((calendars, timelines))
}

pub(super) fn load(db: &Connection, project: &str) -> Result<Vec<Rule>, String> {
    let mut open: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (a,b) in list(db,
        "SELECT c.source_rule_id,c.target_rule_id FROM rule_conflicts c
         JOIN setting_rules a ON a.id=c.source_rule_id AND a.project_id=c.project_id
         JOIN setting_rules b ON b.id=c.target_rule_id AND b.project_id=c.project_id
         WHERE c.project_id=?1 AND c.resolution_status='unresolved'
           AND a.status='active' AND a.deleted_at IS NULL AND b.status='active' AND b.deleted_at IS NULL
         ORDER BY c.source_rule_id,c.target_rule_id",project,|row| Ok((row.get::<_,String>(0).map_err(sql_error)?,row.get::<_,String>(1).map_err(sql_error)?)),
    )? {
        open.entry(a.clone()).or_default().push(b.clone());
        open.entry(b).or_default().push(a);
    }
    list(db,
        "SELECT id,project_id,revision,rule_scope,world_id,timeline_id,rule_set_id,name,description,
                conditions_json,consequences_json,inheritance_mode,supersedes_rule_id,priority,
                conflict_status,resolution_note,schema_version
         FROM setting_rules WHERE project_id=?1 AND status='active' AND deleted_at IS NULL ORDER BY created_at,id",
        project, |row| {
            let key = record(row).map_err(sql_error)?;
            let scope: String = row.get(3).map_err(sql_error)?;
            let mode: String = row.get(11).map_err(sql_error)?;
            let conditions: String = row.get(9).map_err(sql_error)?;
            let consequences: String = row.get(10).map_err(sql_error)?;
            if row.get::<_,i64>(16).map_err(sql_error)? != 1 { return Err(BAD_HISTORY.into()); }
            let fields = RuleFields {
                rule_scope: serde_json::from_value(Value::String(scope)).map_err(|_| BAD_HISTORY)?,
                world_id: row.get(4).map_err(sql_error)?,timeline_id: row.get(5).map_err(sql_error)?,
                rule_set_id: row.get(6).map_err(sql_error)?,name: row.get(7).map_err(sql_error)?,
                description: row.get(8).map_err(sql_error)?,
                condition_values: serde_json::from_str(&conditions).map_err(|_| BAD_HISTORY)?,
                consequence_values: serde_json::from_str(&consequences).map_err(|_| BAD_HISTORY)?,
                inheritance_mode: serde_json::from_value(Value::String(mode)).map_err(|_| BAD_HISTORY)?,
                supersedes_rule_id: row.get(12).map_err(sql_error)?,priority: row.get(13).map_err(sql_error)?,
            };
            fields.validate().map_err(|_| BAD_HISTORY)?;
            let conflicts_with = open.remove(&key.id).unwrap_or_default();
            Ok(Rule {
                version: Version { record: key, revision: row.get(2).map_err(sql_error)? },
                fields,
                conflict_status: row.get(14).map_err(sql_error)?, resolution_note: row.get(15).map_err(sql_error)?,
                conditions: display(&read_json(&conditions)?)?,consequences: display(&read_json(&consequences)?)?,
                conflicts_with,
            })
        },
    )
}

pub(super) fn apply(
    data: &Data,
    tx: &Transaction<'_>,
    id: Option<&str>,
    revision: Option<i64>,
    fields: &RuleFields,
    transaction: &str,
    now: i64,
) -> Result<Change, String> {
    fields.validate()?;
    let owner = match (
        fields.rule_scope,
        fields.world_id.as_deref(),
        fields.timeline_id.as_deref(),
    ) {
        (Scope::Project, None, None) => None,
        (Scope::World, Some(id), None) => {
            data.worlds
                .iter()
                .find(|world| world.version.record.id == id && !world.archived)
                .ok_or(MISSING)?;
            Some(id)
        }
        (Scope::Timeline, None, Some(id)) => {
            let timeline = data
                .timelines
                .iter()
                .find(|timeline| timeline.record.id == id && !timeline.archived)
                .ok_or(MISSING)?;
            data.worlds
                .iter()
                .find(|world| world.version.record.id == timeline.world_id && !world.archived)
                .ok_or(MISSING)?;
            Some(timeline.world_id.as_str())
        }
        _ => return Err(INVALID.into()),
    };
    if let Some(source) = fields.supersedes_rule_id.as_deref() {
        let source = data
            .rules
            .iter()
            .find(|rule| rule.version.record.id == source)
            .ok_or(MISSING)?;
        let valid = match (fields.rule_scope, source.fields.rule_scope) {
            (Scope::World | Scope::Timeline, Scope::Project) => true,
            (Scope::Timeline, Scope::World) => owner == source.fields.world_id.as_deref(),
            _ => false,
        };
        checked(valid && source.fields.rule_set_id == fields.rule_set_id)?;
    }
    let project = &data.project_id;
    let conditions = serde_json::to_string(&fields.condition_values).map_err(|_| INVALID)?;
    let consequences = serde_json::to_string(&fields.consequence_values).map_err(|_| INVALID)?;
    let (id, previous) = match (id, revision) {
        (None, None) => {
            let id = ids::new_id()?;
            require_one(tx.execute(
                "INSERT INTO setting_rules(id,project_id,rule_scope,world_id,timeline_id,rule_set_id,name,
                  description,conditions_json,consequences_json,inheritance_mode,supersedes_rule_id,priority,created_at,updated_at)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?14)",
                params![id,project,fields.rule_scope.sql(),fields.world_id,fields.timeline_id,fields.rule_set_id,
                    fields.name,fields.description,conditions,consequences,fields.inheritance_mode.sql(),
                    fields.supersedes_rule_id,fields.priority,now],
            ))?;
            (id, Value::Null)
        }
        (Some(id), Some(revision)) => {
            let prior = data
                .rules
                .iter()
                .find(|rule| rule.version.record.id == id)
                .ok_or(MISSING)?;
            if prior.version.revision != revision {
                return Err(CONFLICT.into());
            }
            checked(prior.fields.same_scope(fields))?;
            let has_dependents = data
                .rules
                .iter()
                .any(|rule| rule.fields.supersedes_rule_id.as_deref() == Some(id));
            checked(!has_dependents || prior.fields.rule_set_id == fields.rule_set_id)?;
            require_one(tx.execute(
                "UPDATE setting_rules SET rule_set_id=?3,name=?4,description=?5,conditions_json=?6,consequences_json=?7,
                  inheritance_mode=?8,supersedes_rule_id=?9,priority=?10,updated_at=max(updated_at,?11),revision=revision+1
                 WHERE id=?1 AND project_id=?2 AND revision=?12",
                params![id,project,fields.rule_set_id,fields.name,fields.description,conditions,consequences,
                    fields.inheritance_mode.sql(),fields.supersedes_rule_id,fields.priority,now,revision],
            ))?;
            (id.to_owned(), json!(prior))
        }
        _ => return Err(INVALID.into()),
    };
    conflicts(data, tx, &id, fields, transaction, now)?;
    Ok(Change {
        id,
        target: "setting_rule",
        previous,
    })
}

fn conflicts(
    data: &Data,
    tx: &Transaction<'_>,
    id: &str,
    fields: &RuleFields,
    transaction: &str,
    now: i64,
) -> Result<(), String> {
    let project = &data.project_id;
    let mut found = BTreeMap::new();
    for rule in &data.rules {
        let other = rule.version.record.id.as_str();
        if other == id {
            continue;
        }
        let keys = mismatched_effects(fields, &rule.fields);
        if !keys.is_empty() {
            found.insert(other, keys);
        }
    }
    let mut current = BTreeSet::new();
    let mut changed = BTreeSet::from([id.to_owned()]);
    let mut query = tx
        .prepare_cached(
            "SELECT id,CASE WHEN source_rule_id=?2 THEN target_rule_id ELSE source_rule_id END
         FROM rule_conflicts WHERE project_id=?1 AND (source_rule_id=?2 OR target_rule_id=?2)
           AND resolution_status='unresolved'",
        )
        .map_err(sql_error)?;
    let old = query
        .query_map((project, id), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(sql_error)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql_error)?;
    for (conflict, other) in old {
        if found.contains_key(other.as_str()) {
            current.insert(other);
        } else {
            require_one(tx.execute(
                "UPDATE rule_conflicts SET resolution_status='resolved',resolved_at=max(created_at,?3),
                   resolution_transaction_id=?4,resolution_note='规则修改后不再出现冲突。'
                 WHERE id=?1 AND project_id=?2 AND resolution_status='unresolved'",
                params![conflict,project,now,transaction],
            ))?;
            changed.insert(other);
        }
    }
    for (other, keys) in found {
        if current.contains(other) {
            continue;
        }
        let (a, b) = if id < other { (id, other) } else { (other, id) };
        require_one(tx.execute(
            "INSERT INTO rule_conflicts(id,project_id,source_rule_id,target_rule_id,conflict_type,evidence_json,
              detected_transaction_id,created_at) VALUES(?1,?2,?3,?4,'incompatible_consequences',?5,?6,?7)",
            params![ids::new_id()?,project,a,b,json!({"effectKeys":keys}).to_string(),transaction,now],
        ))?;
        changed.insert(other.to_owned());
    }
    for affected in changed {
        require_one(tx.execute(
            "UPDATE setting_rules SET conflict_status=CASE
              WHEN EXISTS(SELECT 1 FROM rule_conflicts c WHERE c.project_id=?1 AND c.resolution_status='unresolved'
                         AND (c.source_rule_id=?2 OR c.target_rule_id=?2)) THEN 'conflicted'
              WHEN conflict_status IN ('conflicted','unresolved','resolved') THEN 'resolved' ELSE 'clear' END,
              resolution_note=(SELECT c.resolution_note FROM rule_conflicts c
                WHERE c.project_id=?1 AND c.resolution_status='resolved' AND (c.source_rule_id=?2 OR c.target_rule_id=?2)
                ORDER BY c.resolved_at DESC,c.id LIMIT 1)
             WHERE id=?2 AND project_id=?1",
            params![project,affected],
        ))?;
    }
    Ok(())
}
