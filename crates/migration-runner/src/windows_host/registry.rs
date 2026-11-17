use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use super::native_files::{absent, require_no_sidecars, verify_transaction_sidecars};
use super::{
    Anchor, Binding, Evidence, Intent, Pin, REGISTRY, REGISTRY_LOCK, Result, SCHEMA, SQL,
    WindowsProjectHost, invalid, parse, preflight, serialize, unknown, validate_uuid,
};
use crate::{ErrorCode, WithCode, connect, paths};

const REGISTRY_ID: i32 = 0x5653_5247;
const REGISTRY_FORMAT: i64 = 1;
const HEADER: &str = "
CREATE TABLE registry_header (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    anchor BLOB NOT NULL
) STRICT;";
const INTENTS: &str = "
CREATE TABLE new_intents (
    operation_id TEXT PRIMARY KEY,
    environment_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    registration_id TEXT NOT NULL UNIQUE,
    final_root TEXT NOT NULL UNIQUE COLLATE NOCASE,
    expected_generation INTEGER CHECK(expected_generation IS NULL),
    target_generation INTEGER NOT NULL CHECK(target_generation=1),
    intent BLOB NOT NULL,
    evidence BLOB,
    phase TEXT NOT NULL CHECK(phase IN ('intent','prepared','committed')),
    UNIQUE(environment_id, project_id)
) STRICT;";
const ACTIVE: &str = "
CREATE TABLE active_binding (
    environment_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    registration_id TEXT NOT NULL UNIQUE,
    generation INTEGER NOT NULL CHECK(generation=1),
    root_path TEXT NOT NULL UNIQUE COLLATE NOCASE,
    operation_id TEXT NOT NULL UNIQUE REFERENCES new_intents(operation_id),
    binding BLOB NOT NULL,
    PRIMARY KEY(environment_id, project_id)
) STRICT;";
const ACTIVE_V2: &str = "
CREATE TABLE active_binding (
    environment_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    registration_id TEXT NOT NULL UNIQUE,
    generation INTEGER NOT NULL CHECK(generation>=1),
    root_path TEXT NOT NULL UNIQUE COLLATE NOCASE,
    operation_id TEXT NOT NULL UNIQUE,
    binding BLOB NOT NULL,
    PRIMARY KEY(environment_id, project_id)
) STRICT;";
const RECEIPTS: &str = "
CREATE TABLE activation_receipt (
    operation_id TEXT PRIMARY KEY REFERENCES new_intents(operation_id),
    generation INTEGER NOT NULL CHECK(generation=1),
    binding BLOB NOT NULL
) STRICT;";

pub(super) struct Registry<'a> {
    // The connection drops before the held registry lock.
    pub(super) db: Connection,
    pub host: &'a WindowsProjectHost,
    pub package_parent: std::path::PathBuf,
    pub target_parent: Pin,
    pub(super) directory: Pin,
    database: Pin,
    lock: Pin,
    anchor: Anchor,
}

pub(super) struct Record {
    pub intent: Intent,
    pub evidence: Option<Evidence>,
    pub receipt: Option<Binding>,
}

impl<'a> Registry<'a> {
    pub fn initialize(path: &std::path::Path, anchor: &Anchor) -> Result<()> {
        let mut connection = connect(path, false)?;
        configure(&connection)?;
        let tx = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .code(SQL)?;
        for table in [HEADER, INTENTS, ACTIVE, RECEIPTS] {
            tx.execute_batch(table).code(SQL)?;
        }
        tx.execute(
            "INSERT INTO registry_header VALUES (1,?1)",
            [serialize(anchor)?],
        )
        .code(SQL)?;
        tx.pragma_update(None, "application_id", REGISTRY_ID)
            .code(SQL)?;
        tx.pragma_update(None, "user_version", REGISTRY_FORMAT)
            .code(SQL)?;
        tx.commit().code(ErrorCode::MigrationCommitUnknown)?;
        connection.close().map_err(|(_, error)| error).code(SQL)
    }

    pub fn open(host: &'a WindowsProjectHost) -> Result<Self> {
        preflight(host.application, &host.release)?;
        host.revalidate_root()?;
        let anchor = host
            .ledger
            .anchor()?
            .ok_or_else(|| invalid("registry first-registration state is unconfirmed"))?;
        if anchor.setup != host.setup_identity() {
            return Err(invalid(
                "registry setup identity differs from the current user/environment",
            ));
        }
        let path = host.root.join("projects");
        let db_path = path.join(REGISTRY);
        if absent(&path)? || absent(&db_path)? || absent(&path.join(REGISTRY_LOCK))? {
            return Err(invalid(
                "previously registered database or registry lock is missing",
            ));
        }
        let directory = Pin::dir(&path, &host.owner)?;
        let lock = Pin::lock(&path.join(REGISTRY_LOCK), &host.owner)?;
        let database = Pin::file(&db_path, &host.owner)?;
        let package_parent = path.join("packages");
        let target_parent = Pin::dir(&package_parent, &host.owner)?;
        if directory.id != anchor.projects
            || database.id != anchor.registry
            || lock.id != anchor.registry_lock
            || target_parent.id != anchor.target_parent
        {
            return Err(invalid(
                "registry object differs from the Windows setup ledger",
            ));
        }
        require_no_sidecars(&db_path)?;
        paths::check_recovery_header(&db_path, REGISTRY_ID)?;
        paths::check_legacy_read_journal(&db_path)?;
        let db = connect(&db_path, false)?;
        let registry = Self {
            db,
            host,
            package_parent,
            target_parent,
            directory,
            database,
            lock,
            anchor,
        };
        registry.verify_store()?;
        configure(&registry.db)?;
        Ok(registry)
    }

    fn verify_store(&self) -> Result<()> {
        let app_id: i32 = self
            .db
            .pragma_query_value(None, "application_id", |row| row.get(0))
            .code(SQL)?;
        let format: i64 = self
            .db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .code(SQL)?;
        let integrity: String = self
            .db
            .pragma_query_value(None, "integrity_check", |row| row.get(0))
            .code(SQL)?;
        let foreign_key_violation = self
            .db
            .prepare("PRAGMA foreign_key_check")
            .code(SQL)?
            .exists([])
            .code(SQL)?;
        if app_id != REGISTRY_ID
            || !matches!(format, REGISTRY_FORMAT | 2 | 3)
            || integrity != "ok"
            || foreign_key_violation
        {
            return Err(invalid(
                "registry format, integrity or foreign keys are unconfirmed",
            ));
        }
        // SQLite stores the CREATE statement without its leading whitespace
        // and final delimiter. Match all four exact definitions, including keys.
        let mut statement = self
            .db
            .prepare("SELECT sql FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*' ORDER BY name")
            .code(SQL)?;
        let entries = statement
            .query_map([], |row| row.get::<_, String>(0))
            .code(SQL)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .code(SQL)?;
        let definitions = match format {
            REGISTRY_FORMAT => vec![RECEIPTS, ACTIVE, INTENTS, HEADER],
            2 => vec![RECEIPTS, ACTIVE_V2, super::relocate::MOVES, INTENTS, HEADER],
            _ => vec![
                RECEIPTS,
                ACTIVE_V2,
                super::restore::CAPTURES,
                super::relocate::MOVES,
                INTENTS,
                super::restore::OFFLINE,
                HEADER,
                super::restore::ACTIVATIONS,
            ],
        };
        let expected: Vec<_> = definitions
            .iter()
            .map(|sql| sql.trim().trim_end_matches(';'))
            .collect();
        if entries != expected || read_anchor(&self.db)? != self.anchor {
            return Err(invalid(
                "registry definitions or header differ from the trusted format",
            ));
        }
        Ok(())
    }

    pub(super) fn upgrade_for_move(&self) -> Result<()> {
        self.upgrade(2)
    }

    pub(super) fn upgrade_for_restore(&self) -> Result<()> {
        self.upgrade(3)
    }

    fn upgrade(&self, target: i64) -> Result<()> {
        self.verify_store()?;
        let current = super::relocate::version(&self.db)?;
        if current >= target {
            return Ok(());
        }
        let tx = self.transaction()?;
        if current == REGISTRY_FORMAT {
            tx.execute_batch(
                "CREATE TEMP TABLE saved_active AS SELECT * FROM active_binding;
             DROP TABLE active_binding;",
            )
            .code(SQL)?;
            tx.execute_batch(ACTIVE_V2).code(SQL)?;
            tx.execute_batch(super::relocate::MOVES).code(SQL)?;
            tx.execute_batch("INSERT INTO active_binding SELECT * FROM saved_active;")
                .code(SQL)?;
            let difference = tx
                .prepare("SELECT * FROM saved_active EXCEPT SELECT * FROM active_binding")
                .code(SQL)?
                .exists([])
                .code(SQL)?;
            if difference {
                return Err(invalid(
                    "registry MOVE upgrade did not preserve the v1 active bindings",
                ));
            }
            tx.execute_batch("DROP TABLE saved_active;").code(SQL)?;
        }
        if target == 3 {
            for definition in [
                super::restore::CAPTURES,
                super::restore::OFFLINE,
                super::restore::ACTIVATIONS,
            ] {
                tx.execute_batch(definition).code(SQL)?;
            }
        }
        tx.pragma_update(None, "user_version", target).code(SQL)?;
        self.verify_store()?;
        self.commit(tx)?;
        self.verify_store()
    }

    pub fn revalidate(&self) -> Result<()> {
        self.validate_pins()?;
        require_no_sidecars(&self.host.root.join("projects").join(REGISTRY))?;
        if read_anchor(&self.db)? != self.anchor {
            return Err(invalid("registry header changed"));
        }
        Ok(())
    }

    fn validate_pins(&self) -> Result<()> {
        self.host.revalidate_root()?;
        if self.host.ledger.anchor()?.as_ref() != Some(&self.anchor) {
            return Err(invalid("Windows setup ledger changed"));
        }
        self.directory.revalidate(true, &self.host.owner)?;
        self.target_parent.revalidate(true, &self.host.owner)?;
        self.lock.revalidate(false, &self.host.owner)?;
        self.database.revalidate(false, &self.host.owner)
    }

    pub(super) fn transaction(&self) -> Result<Transaction<'_>> {
        self.revalidate()?;
        // An environment lock excludes other compliant writers. The shared
        // borrow allows a live package capability to protect activation.
        Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate).code(SQL)
    }

    pub fn insert_intent(&self, intent: &Intent) -> Result<()> {
        intent.validate(self, &intent.descriptor.operation_id)?;
        let tx = self.transaction()?;
        check_unbound(&tx, intent)?;
        super::relocate::check_new_available(&tx, intent)?;
        super::restore::check_restore_conflict(
            &tx,
            &intent.descriptor.operation_id,
            &intent.final_root,
        )?;
        let d = &intent.descriptor;
        tx.execute(
            "INSERT INTO new_intents VALUES(?1,?2,?3,?4,?5,NULL,?6,?7,NULL,'intent')",
            params![
                d.operation_id,
                d.environment_id,
                d.project_id,
                d.registration_id,
                intent
                    .final_root
                    .to_str()
                    .ok_or_else(|| invalid("non-Unicode target"))?,
                d.generation,
                serialize(intent)?
            ],
        )
        .code(SQL)?;
        self.commit(tx)?;
        let found = self.operation(&d.operation_id)?;
        if &found.intent != intent || found.evidence.is_some() || found.receipt.is_some() {
            return Err(unknown("NEW intent did not read back"));
        }
        Ok(())
    }

    pub fn record_evidence(&self, intent: &Intent, evidence: &Evidence) -> Result<()> {
        let tx = self.transaction()?;
        check_unbound(&tx, intent)?;
        if tx
            .execute(
                "UPDATE new_intents SET evidence=?1, phase='prepared' WHERE operation_id=?2
             AND intent=?3 AND evidence IS NULL AND phase='intent'",
                params![
                    serialize(evidence)?,
                    intent.descriptor.operation_id,
                    serialize(intent)?
                ],
            )
            .code(SQL)?
            != 1
        {
            return Err(invalid(
                "cannot confirm NEW intent before recording evidence",
            ));
        }
        self.commit(tx)?;
        let found = self.operation(&intent.descriptor.operation_id)?;
        if &found.intent != intent
            || found.evidence.as_ref() != Some(evidence)
            || found.receipt.is_some()
        {
            return Err(unknown("NEW candidate evidence did not read back"));
        }
        Ok(())
    }

    pub fn activate(&self, intent: &Intent, evidence: &Evidence) -> Result<()> {
        let tx = self.transaction()?;
        check_unbound(&tx, intent)?;
        super::relocate::check_new_available(&tx, intent)?;
        super::restore::check_restore_conflict(
            &tx,
            &intent.descriptor.operation_id,
            &intent.final_root,
        )?;
        let descriptor = &intent.descriptor;
        let snapshot = serialize(&evidence.binding)?;
        if tx
            .execute(
                "UPDATE new_intents SET phase='committed' WHERE operation_id=?1
             AND intent=?2 AND evidence=?3 AND phase='prepared'",
                params![
                    descriptor.operation_id,
                    serialize(intent)?,
                    serialize(evidence)?
                ],
            )
            .code(SQL)?
            != 1
        {
            return Err(invalid(
                "NEW intent or prepared evidence disagrees before activation",
            ));
        }
        tx.execute(
            "INSERT INTO active_binding VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                descriptor.environment_id,
                descriptor.project_id,
                descriptor.registration_id,
                descriptor.generation,
                evidence
                    .binding
                    .root_path
                    .to_str()
                    .ok_or_else(|| invalid("non-Unicode binding path"))?,
                descriptor.operation_id,
                snapshot
            ],
        )
        .code(SQL)?;
        tx.execute(
            "INSERT INTO activation_receipt VALUES(?1,?2,?3)",
            params![descriptor.operation_id, descriptor.generation, snapshot],
        )
        .code(SQL)?;
        self.commit(tx)
    }

    pub(super) fn commit(&self, tx: Transaction<'_>) -> Result<()> {
        self.validate_pins()?;
        verify_transaction_sidecars(
            &self.host.root.join("projects").join(REGISTRY),
            &self.host.owner,
        )?;
        tx.commit().code(ErrorCode::MigrationCommitUnknown)?;
        self.revalidate()
    }

    pub fn operation(&self, operation_id: &str) -> Result<Record> {
        self.revalidate()?;
        let (intent, evidence, phase, env, project, registration, root, generation) = self.db.query_row(
            "SELECT intent,evidence,phase,environment_id,project_id,registration_id,final_root,target_generation FROM new_intents WHERE operation_id=?1",
            [operation_id],
            |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, Option<Vec<u8>>>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?, r.get::<_, i64>(7)?)),
        ).optional().code(SQL)?.ok_or_else(|| invalid("unknown NEW operation ID"))?;
        let intent: Intent = parse(&intent)?;
        intent.validate(self, operation_id)?;
        if intent.descriptor.environment_id != env
            || intent.descriptor.project_id != project
            || intent.descriptor.registration_id != registration
            || intent.descriptor.generation != generation
            || intent.final_root.to_str() != Some(&root)
        {
            return Err(invalid(
                "NEW identity, generation or path columns differ from the intent",
            ));
        }
        let evidence: Option<Evidence> = evidence.as_deref().map(parse).transpose()?;
        let receipt = self
            .db
            .query_row(
                "SELECT binding FROM activation_receipt WHERE operation_id=?1 AND generation=1",
                [operation_id],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional()
            .code(SQL)?
            .as_deref()
            .map(parse)
            .transpose()?;
        if !matches!(
            (phase.as_str(), &evidence, &receipt),
            ("intent", None, None) | ("prepared", Some(_), None) | ("committed", Some(_), Some(_))
        ) || evidence.as_ref().is_some_and(|value| {
            value.binding.descriptor != intent.descriptor
                || value.binding.root_path != intent.final_root
                || value.binding.verified_schema_version != SCHEMA
                || value.initial_empty_inventory != intent.intake.is_none()
        }) {
            return Err(invalid("NEW intent phase and evidence disagree"));
        }
        Ok(Record {
            intent,
            evidence,
            receipt,
        })
    }

    pub fn expect_unbound(&self, intent: &Intent) -> Result<()> {
        self.revalidate()?;
        check_unbound(&self.db, intent)
    }

    pub fn optional_binding(&self, registration_id: &str) -> Result<Option<Binding>> {
        let observed = self
            .db
            .query_row(
                "SELECT environment_id, project_id, generation, root_path, operation_id, binding
             FROM active_binding WHERE registration_id=?1",
                [registration_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, Vec<u8>>(5)?,
                    ))
                },
            )
            .optional()
            .code(SQL)?;
        let Some((env, project, generation, root, op, bytes)) = observed else {
            return Ok(None);
        };
        let binding: Binding = parse(&bytes)?;
        let d = &binding.descriptor;
        if d.environment_id != env
            || d.project_id != project
            || d.generation != generation
            || d.operation_id != op
            || d.registration_id != registration_id
            || binding.root_path.to_str() != Some(&root)
        {
            return Err(invalid("registry binding keys differ from the record"));
        }
        Ok(Some(binding))
    }

    pub fn binding(&self, registration_id: &str) -> Result<Binding> {
        self.revalidate()?;
        self.optional_binding(registration_id)?
            .ok_or_else(|| invalid("registration ID has no active binding"))
    }

    pub fn binding_at(&self, registration_id: &str, expected_generation: i64) -> Result<Binding> {
        validate_uuid(registration_id)?;
        let binding = self.binding(registration_id)?;
        if binding.descriptor.generation != expected_generation {
            return Err(invalid("stale expected registration generation"));
        }
        Ok(binding)
    }
}

fn read_anchor(db: &Connection) -> Result<Anchor> {
    let bytes = db
        .query_row(
            "SELECT anchor FROM registry_header WHERE singleton=1",
            [],
            |row| row.get::<_, Vec<u8>>(0),
        )
        .code(SQL)?;
    parse(&bytes)
}

fn configure(db: &Connection) -> Result<()> {
    let mode: String = db
        .pragma_query_value(None, "journal_mode", |row| row.get(0))
        .code(SQL)?;
    if mode != "delete" {
        return Err(invalid(
            "registry requires standalone rollback journal mode",
        ));
    }
    db.pragma_update(None, "synchronous", "EXTRA").code(SQL)
}

fn check_unbound(db: &Connection, intent: &Intent) -> Result<()> {
    let d = &intent.descriptor;
    let occupied = db.prepare(
        "SELECT 1 FROM active_binding
         WHERE (environment_id=?1 AND project_id=?2) OR registration_id=?3 OR root_path=?4 OR operation_id=?5",
    ).code(SQL)?.exists(params![
        d.environment_id, d.project_id, d.registration_id,
        intent.final_root.to_str().ok_or_else(|| invalid("non-Unicode target root"))?, d.operation_id,
    ]).code(SQL)?;
    if occupied {
        return Err(invalid("NEW expected an empty binding"));
    }
    Ok(())
}
