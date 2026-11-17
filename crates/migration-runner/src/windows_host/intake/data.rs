use rusqlite::types::{ToSqlOutput, ValueRef};
use rusqlite::{Connection, Transaction, params_from_iter};
use sha2::{Digest, Sha256};

use super::super::*;
use crate::{MigrationContext, checks, lineage, shape};

const BAD_DATA: ErrorCode = ErrorCode::MigrationIntegrityFailed;

// 001 dependency order. Tables with a self-FK have a fixed parent key.
const TABLES: [(&str, &str, Option<&str>); 15] = [
    ("projects", "id", None),
    ("works", "id", None),
    ("structure_templates", "id", None),
    ("structure_levels", "id", None),
    ("story_nodes", "id", Some("parent_id")),
    ("content_variants", "id", None),
    ("variant_relations", "id", None),
    ("content_block_types", "type_key", None),
    ("documents", "id", None),
    ("content_blocks", "id", None),
    ("content_variant_items", "id", Some("parent_item_id")),
    ("content_block_relations", "id", None),
    ("document_node_links", "id", None),
    ("document_sections", "id", Some("parent_section_id")),
    ("document_items", "id", None),
];

const EMPTY_AFTER: [&str; 4] = [
    "edit_sessions",
    "edit_operations",
    "save_checkpoints",
    "command_receipts",
];

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::windows_host) struct Reconciliation {
    baseline: Vec<TableEvidence>,
    final_revisions: TableEvidence,
    final_revision_subjects: TableEvidence,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TableEvidence {
    table: String,
    rows: u64,
    ids_sha256: String,
    fields_sha256: String,
}

impl Reconciliation {
    pub(super) fn from_source(db: &Connection, context: &MigrationContext) -> Result<Self> {
        let mapped_revisions = "
            SELECT id,?1,?2,entity_type,entity_id,revision_number,
              NULL,coalesce(transaction_id,'legacy:' || id),
              CASE checkpoint_type WHEN 'initial' THEN 'initial' WHEN 'manual' THEN 'manual'
                WHEN 'milestone' THEN 'milestone' WHEN 'pre_migration' THEN 'pre_restore'
                WHEN 'recovery' THEN 'post_restore' WHEN 'release' THEN 'milestone' ELSE 'import' END,
              operation_summary,'entity',1,snapshot_json,NULL,snapshot_json,'verified',
              coalesce(source,'migration'),created_at
            FROM revisions ORDER BY id";
        let mapped_subjects = "
            SELECT 'project' AS kind,id AS subject,NULL,CASE WHEN deleted_at IS NULL THEN 'active' ELSE 'deleted' END,created_at,updated_at FROM projects
            UNION ALL
            SELECT 'work',id,project_id,CASE WHEN deleted_at IS NULL THEN 'active' ELSE 'deleted' END,created_at,updated_at FROM works
            UNION ALL
            SELECT 'document',id,?1,CASE WHEN deleted_at IS NULL THEN 'active' ELSE 'deleted' END,created_at,updated_at FROM documents
            UNION ALL
            SELECT 'story_node',id,?1,CASE WHEN deleted_at IS NULL THEN 'active' ELSE 'deleted' END,created_at,updated_at FROM story_nodes
            UNION ALL
            SELECT 'content_variant',id,?1,CASE WHEN deleted_at IS NULL THEN 'active' ELSE 'deleted' END,created_at,updated_at FROM content_variants
            ORDER BY kind,subject";
        let baseline = baseline_tables(db)?;
        let final_revisions = digest_rows(
            db,
            "revisions",
            mapped_revisions,
            [&context.environment_id, &context.project_id],
            1,
            Some(14),
        )?;
        let final_revision_subjects = digest_rows(
            db,
            "revision_subjects",
            mapped_subjects,
            [&context.project_id],
            2,
            None,
        )?;
        Ok(Self {
            baseline,
            final_revisions,
            final_revision_subjects,
        })
    }

    pub(super) fn validate(&self) -> Result<()> {
        if !self
            .baseline
            .iter()
            .map(|table| table.table.as_str())
            .eq(TABLES.iter().map(|entry| entry.0).chain(["revisions"]))
            || self.baseline[0].rows != 1
            || self.baseline.last().expect("baseline revisions").rows != self.final_revisions.rows
            || self.final_revisions.table != "revisions"
            || self.final_revision_subjects.table != "revision_subjects"
            || self
                .baseline
                .iter()
                .chain([&self.final_revisions, &self.final_revision_subjects])
                .any(|table| {
                    !super::valid_digest(&table.ids_sha256)
                        || !super::valid_digest(&table.fields_sha256)
                })
        {
            return Err(invalid("D4 reconciliation inventory is incomplete"));
        }
        Ok(())
    }

    pub(in crate::windows_host) fn verify_baseline(&self, db: &Connection) -> Result<()> {
        self.baseline
            .iter()
            .zip(baseline_tables(db)?)
            .try_for_each(|(expected, actual)| verify_table(expected, &actual))
    }

    pub(in crate::windows_host) fn verify_final(&self, db: &Connection) -> Result<()> {
        for ((table, key, _), expected) in TABLES.iter().zip(&self.baseline) {
            verify_table(expected, &table_digest(db, table, key)?)?;
        }
        verify_table(&self.final_revisions, &table_digest(db, "revisions", "id")?)?;
        let subjects = digest_rows(
            db,
            "revision_subjects",
            "SELECT * FROM revision_subjects ORDER BY subject_type,subject_id",
            [],
            2,
            None,
        )?;
        verify_table(&self.final_revision_subjects, &subjects)?;
        for table in EMPTY_AFTER {
            if exists(db, &format!("SELECT 1 FROM {table}"))? {
                return Err(MigrationError::new(
                    BAD_DATA,
                    format!("unexpected D4 target rows in {table}"),
                ));
            }
        }
        Ok(())
    }
}

pub(super) fn source_project(db: &Connection) -> Result<(String, String)> {
    let app: i64 = db
        .pragma_query_value(None, "application_id", |row| row.get(0))
        .code(SQL)?;
    let version: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .code(SQL)?;
    let encoding: String = db
        .pragma_query_value(None, "encoding", |row| row.get(0))
        .code(SQL)?;
    if app != 0 || version != 0 || encoding != "UTF-8" {
        return Err(invalid(format!(
            "unsupported D4 source identity ({app:#x}/{version}/{encoding})"
        )));
    }
    shape::verify_fixed_intake(db)?;
    if exists(db, "SELECT 1 FROM schema_migrations")? {
        return Err(invalid("D4 source migration registration must be empty"));
    }
    let mut statement = db
        .prepare("SELECT id,name,deleted_at IS NULL FROM projects")
        .code(SQL)?;
    let mut rows = statement.query([]).code(SQL)?;
    let row = rows
        .next()
        .code(SQL)?
        .ok_or_else(|| invalid("D4 source has no Project"))?;
    let project = (
        row.get::<_, String>(0).code(SQL)?,
        row.get::<_, String>(1).code(SQL)?,
    );
    if !row.get::<_, bool>(2).code(SQL)? || rows.next().code(SQL)?.is_some() {
        return Err(invalid(
            "D4 source requires exactly one Project, and it must be active",
        ));
    }
    validate_uuid(&project.0)?;
    Ok(project)
}

pub(super) fn validate_source(db: &Connection, context: &MigrationContext) -> Result<()> {
    use rusqlite::OptionalExtension;
    let cover = db
        .query_row(
            "SELECT id FROM story_nodes WHERE cover_asset_id IS NOT NULL LIMIT 1",
            [],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .code(SQL)?;
    if let Some(id) = cover {
        return Err(invalid(format!(
            "story_nodes {id} has a cover_asset_id with no approved asset mapping"
        )));
    }
    checks::verify(db, context, 1)?;
    Ok(())
}

pub(in crate::windows_host) fn import(tx: &Transaction<'_>, source: &Connection) -> Result<()> {
    for (table, key, parent) in TABLES.into_iter().chain([("revisions", "id", None)]) {
        // Use the source's fixed-schema self-FK forest, keeping each existing
        // value as-is. Cycles/orphans cannot enter from a root and fail the
        // checked count. Cross-row guards in the genuine 001 still apply.
        let query = match parent {
            Some(parent) => format!(
                "WITH RECURSIVE tree(id, depth) AS (
                    SELECT id,0 FROM {table} WHERE {parent} IS NULL
                    UNION ALL
                    SELECT child.id,tree.depth+1 FROM {table} child JOIN tree ON child.{parent}=tree.id
                 ) SELECT source.* FROM tree JOIN {table} source ON source.id=tree.id ORDER BY tree.depth,tree.id"
            ),
            None => format!("SELECT * FROM {table} ORDER BY {key}"),
        };
        let mut read = source.prepare(&query).code(SQL)?;
        let columns = read.column_count();
        let placeholders = std::iter::repeat_n("?", columns)
            .collect::<Vec<_>>()
            .join(",");
        let mut insert = tx
            .prepare(&format!("INSERT INTO {table} VALUES({placeholders})"))
            .code(SQL)?;
        let mut rows = read.query([]).code(SQL)?;
        let mut count = 0_i64;
        while let Some(row) = rows.next().code(SQL)? {
            let mut values = Vec::with_capacity(columns);
            for index in 0..columns {
                values.push(ToSqlOutput::Borrowed(row.get_ref(index).code(SQL)?));
            }
            insert
                .execute(params_from_iter(values.iter()))
                .map_err(|error| {
                    let id = row
                        .get::<_, String>(0)
                        .unwrap_or_else(|_| "<invalid ID>".into());
                    MigrationError::new(
                        SQL,
                        format!("D4 cannot insert {table} {id} under fixed 001: {error}"),
                    )
                })?;
            count += 1;
        }
        let expected: i64 = source
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .code(SQL)?;
        if count != expected {
            return Err(MigrationError::new(
                BAD_DATA,
                format!(
                    "D4 {table} includes rows outside its parent-first forest ({count}/{expected} reachable)"
                ),
            ));
        }
    }
    Ok(())
}

fn exists(db: &Connection, query: &str) -> Result<bool> {
    db.prepare(query).code(SQL)?.exists([]).code(SQL)
}

fn baseline_tables(db: &Connection) -> Result<Vec<TableEvidence>> {
    TABLES
        .iter()
        .map(|(table, key, _)| (*table, *key))
        .chain([("revisions", "id")])
        .map(|(table, key)| table_digest(db, table, key))
        .collect()
}

fn table_digest(db: &Connection, table: &str, key: &str) -> Result<TableEvidence> {
    digest_rows(
        db,
        table,
        &format!("SELECT * FROM {table} ORDER BY {key}"),
        [],
        1,
        None,
    )
}

fn digest_rows(
    db: &Connection,
    table: &str,
    query: &str,
    params: impl rusqlite::Params,
    key_columns: usize,
    snapshot_hash_column: Option<usize>,
) -> Result<TableEvidence> {
    let mut statement = db.prepare(query).code(SQL)?;
    let columns = statement.column_count();
    let mut records = statement.query(params).code(SQL)?;
    let mut fields = Sha256::new();
    let mut ids = Sha256::new();
    let mut rows = 0_u64;
    fields.update((columns as u64).to_be_bytes());
    while let Some(row) = records.next().code(SQL)? {
        for column in 0..columns {
            let value = row.get_ref(column).code(SQL)?;
            if column < key_columns {
                if !matches!(value, ValueRef::Text(text) if std::str::from_utf8(text).is_ok()) {
                    return Err(MigrationError::new(
                        BAD_DATA,
                        format!("D4 {table} has an invalid stable ID"),
                    ));
                }
                hash_value(&mut ids, value);
            }
            if snapshot_hash_column == Some(column) {
                let raw = row.get::<_, String>(column).code(BAD_DATA)?;
                let sha256 = lineage::sha256(raw.as_bytes());
                hash_value(&mut fields, ValueRef::Text(sha256.as_bytes()));
            } else {
                hash_value(&mut fields, value);
            }
        }
        rows += 1;
    }
    Ok(TableEvidence {
        table: table.into(),
        rows,
        ids_sha256: format!("{:x}", ids.finalize()),
        fields_sha256: format!("{:x}", fields.finalize()),
    })
}

fn hash_value(digest: &mut Sha256, value: ValueRef<'_>) {
    let fixed;
    let (tag, bytes) = match value {
        ValueRef::Null => (0, &[][..]),
        ValueRef::Integer(value) => {
            fixed = value.to_be_bytes();
            (1, &fixed[..])
        }
        ValueRef::Real(value) => {
            fixed = value.to_bits().to_be_bytes();
            (2, &fixed[..])
        }
        ValueRef::Text(value) => (3, value),
        ValueRef::Blob(value) => (4, value),
    };
    digest.update([tag]);
    digest.update((bytes.len() as u64).to_be_bytes());
    digest.update(bytes);
}

fn verify_table(expected: &TableEvidence, actual: &TableEvidence) -> Result<()> {
    if expected != actual {
        return Err(MigrationError::new(
            BAD_DATA,
            format!(
                "D4 reconciliation mismatch in {} (expected {} rows, observed {} rows)",
                expected.table, expected.rows, actual.rows
            ),
        ));
    }
    Ok(())
}
