use std::fs;
use std::path::Path;

use rusqlite::{Connection, TransactionBehavior, params};

use super::native_files::require_no_sidecars;
use super::*;
use crate::{
    ErrorCode, MIGRATIONS, MigrationContext, MigrationRunner, WithCode, backup, checks, connect,
    lineage, paths,
};

impl WindowsProjectHost {
    /// Executes a selected NEW request in the host-owned packages directory.
    pub fn new_project(
        &self,
        operation_id: &str,
        directory_name: &str,
        display_name: &str,
    ) -> Result<ActivationReceipt> {
        validate_uuid(operation_id)?;
        validate_name(directory_name)?;
        validate_display_name(display_name)?;
        let registry = Registry::open(self)?;
        let intent = Intent {
            schema: self.release.maximum_schema,
            descriptor: Descriptor {
                package_format_version: 1,
                project_id: new_operation_id()?,
                environment_id: self.application.environment.id().into(),
                application_id: self.application.environment.product_application_id(),
                database: DATABASE.into(),
                registration_id: new_operation_id()?,
                generation: 1,
                operation_id: operation_id.into(),
            },
            display_name: display_name.into(),
            stage: registry.package_parent.join(format!(".new-{operation_id}")),
            final_root: registry.package_parent.join(directory_name),
            parent: registry.target_parent.id,
            intake: None,
        };
        ensure_absent(&intent.final_root)?;
        ensure_absent(&intent.stage)?;
        registry.insert_intent(&intent)?;
        boundary("intent");
        self.run_new_intent(&registry, &intent, None)
    }

    pub(super) fn run_new_intent(
        &self,
        registry: &Registry<'_>,
        intent: &Intent,
        source: Option<(&Connection, &intake::OfflineSource)>,
    ) -> Result<ActivationReceipt> {
        if intent.intake.is_some() != source.is_some() {
            return Err(invalid("D4 source is required to build an intake stage"));
        }
        ensure_absent(&intent.final_root)?;
        ensure_absent(&intent.stage)?;
        let pair = self.build_stage(registry, intent, source.map(|(db, _)| db))?;
        let stage = ManagedProject::open(registry, &intent.descriptor, &intent.stage)?;
        let evidence = self.capture(&stage, intent, &pair)?;
        if let (Some(intake), Some((_, offline))) = (&intent.intake, source) {
            intake.confirm_unchanged(offline, &self.owner)?;
        }
        registry.record_evidence(intent, &evidence)?;
        boundary("prepared");
        stage.revalidate()?;
        registry.target_parent.revalidate(true, &self.owner)?;
        // The environment lock and parent pins outlive the rename. Release
        // Windows stage handles that would prevent renaming the directory.
        drop(stage);
        ensure_absent(&intent.final_root)?;
        native_files::publish(&intent.stage, &intent.final_root)?;
        boundary("published");
        self.activate(registry, intent, &evidence)
    }

    /// Queries a NEW operation. Explicit resume can activate an already
    /// published candidate if its complete publication evidence matches.
    pub fn recover_new(&self, operation_id: &str, resume: bool) -> Result<NewRecovery> {
        self.recover_creation(operation_id, resume, false)
    }

    /// Queries an intake. Explicit resume may activate a fully evidenced
    /// published candidate. An intake paused before publication is preserved.
    pub fn recover_fixed_001_import(
        &self,
        operation_id: &str,
        resume: bool,
    ) -> Result<NewRecovery> {
        self.recover_creation(operation_id, resume, true)
    }

    fn recover_creation(
        &self,
        operation_id: &str,
        resume: bool,
        importing: bool,
    ) -> Result<NewRecovery> {
        validate_uuid(operation_id)?;
        let registry = Registry::open(self)?;
        let state = registry.operation(operation_id)?;
        let intent = state.intent;
        if intent.intake.is_some() != importing {
            return Err(invalid(
                "recovery entry point does not match the recorded creation type",
            ));
        }
        if let Some(receipt) = state.receipt {
            let current = registry.binding(&intent.descriptor.registration_id)?;
            if state.evidence.as_ref().map(|value| &value.binding) != Some(&receipt)
                || registry.creation_ancestor(&current)? != receipt
            {
                return Err(invalid(
                    "completed creation has contradictory registry evidence",
                ));
            }
            let _package = self.verified_bound(&registry, &current)?;
            return Ok(NewRecovery::Committed(ActivationReceipt::from(
                &receipt.descriptor,
            )));
        }
        let staged = !absent(&intent.stage)?;
        let published = !absent(&intent.final_root)?;
        if staged && published {
            return Err(invalid("both recorded creation candidates are present"));
        }
        registry.expect_unbound(&intent)?;
        if !published {
            if resume && !importing && !staged && state.evidence.is_none() {
                return self
                    .run_new_intent(&registry, &intent, None)
                    .map(NewRecovery::Committed);
            }
            return Ok(NewRecovery::PausedBeforePublication);
        }
        let evidence = state
            .evidence
            .ok_or_else(|| invalid("published candidate has no confirmed evidence"))?;
        if resume {
            return self
                .activate(&registry, &intent, &evidence)
                .map(NewRecovery::Committed);
        }
        let _candidate = self.verify_candidate(&registry, &intent, &evidence)?;
        Ok(NewRecovery::PublishedAwaitingActivation)
    }

    /// Performs a scoped read under both locks and the expected generation.
    pub fn read_project(
        &self,
        registration_id: &str,
        expected_generation: i64,
    ) -> Result<ProjectBatch> {
        self.run_bound_read(registration_id, expected_generation, |db, binding| {
            project_info(db, &binding.descriptor.project_id)
        })
    }

    pub(super) fn run_bound_read<T>(
        &self,
        registration_id: &str,
        expected_generation: i64,
        inspect: impl FnOnce(&Connection, &Binding) -> Result<T>,
    ) -> Result<T> {
        let registry = Registry::open(self)?;
        let binding = registry.binding_at(registration_id, expected_generation)?;
        let project = self.verified_bound(&registry, &binding)?;
        let db = project.connection(true)?;
        inspect(&db, &binding)
    }

    /// Verifies admission to a scoped write transaction for this generation.
    /// Business commands will use the internal batch path.
    pub fn validate_write_batch(
        &self,
        registration_id: &str,
        expected_generation: i64,
    ) -> Result<()> {
        self.run_write_batch(registration_id, expected_generation, |_| Ok(()))
    }

    fn run_write_batch(
        &self,
        registration_id: &str,
        expected_generation: i64,
        apply: impl FnOnce(&rusqlite::Transaction<'_>) -> Result<()>,
    ) -> Result<()> {
        self.run_bound_write_batch(
            registration_id,
            expected_generation,
            |_| Ok(()),
            |tx, ()| apply(tx),
        )
    }

    pub(super) fn run_bound_write_batch<A, T>(
        &self,
        registration_id: &str,
        expected_generation: i64,
        admit: impl FnOnce(&Binding) -> Result<A>,
        apply: impl FnOnce(&rusqlite::Transaction<'_>, A) -> Result<T>,
    ) -> Result<T> {
        let registry = Registry::open(self)?;
        let binding = registry.binding_at(registration_id, expected_generation)?;
        let project = self.verified_bound(&registry, &binding)?;
        let admission = admit(&binding)?;
        let mut db = project.connection(false)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .code(SQL)?;
        project.verify_at(&tx, binding.verified_schema_version)?;
        let result = apply(&tx, admission)?;
        project.verify_at(&tx, binding.verified_schema_version)?;
        project.revalidate_identity()?;
        project.verify_descriptor()?;
        super::native_files::verify_transaction_sidecars(project.database_path(), &self.owner)?;
        tx.commit().code(ErrorCode::MigrationCommitUnknown)?;
        let confirmation = db
            .close()
            .map_err(|(_, error)| error)
            .code(SQL)
            .and_then(|()| project.revalidate());
        #[cfg(not(all(test, feature = "command-preview")))]
        confirmation?;
        #[cfg(all(test, feature = "command-preview"))]
        {
            confirmation.code(ErrorCode::MigrationCommitUnknown)?;
            super::boundary("command-committed");
        }
        Ok(result)
    }

    #[cfg(test)]
    pub(super) fn test_write_display_name(
        &self,
        id: &str,
        generation: i64,
        name: &str,
    ) -> Result<()> {
        self.run_write_batch(id, generation, |tx| {
            tx.execute("UPDATE projects SET name=?1", [name])
                .code(SQL)?;
            Ok(())
        })
    }

    #[cfg(test)]
    pub(super) fn test_d09_batch(
        &self,
        id: &str,
        generation: i64,
        apply: impl FnOnce(&rusqlite::Transaction<'_>) -> Result<()>,
    ) -> Result<()> {
        self.run_write_batch(id, generation, apply)
    }

    pub(super) fn verified_bound<'a>(
        &self,
        registry: &'a Registry<'_>,
        binding: &Binding,
    ) -> Result<ManagedProject<'a>> {
        if registry.has_pending_lifecycle(&binding.descriptor.registration_id)? {
            return Err(invalid("project has a pending lifecycle operation"));
        }
        self.verified_binding_package(registry, binding)
    }

    pub(super) fn verified_binding_package<'a>(
        &self,
        registry: &'a Registry<'_>,
        binding: &Binding,
    ) -> Result<ManagedProject<'a>> {
        if binding.descriptor.generation > 1 {
            if let Some(package) = self.verified_restore_package(registry, binding)? {
                return Ok(package);
            }
            return self.verified_move_package(registry, binding);
        }
        self.validate_descriptor(&binding.descriptor)?;
        let record = registry.operation(&binding.descriptor.operation_id)?;
        if record.receipt.as_ref() != Some(binding)
            || record.evidence.as_ref().map(|evidence| &evidence.binding) != Some(binding)
            || record.intent.descriptor != binding.descriptor
            || record.intent.final_root != binding.root_path
            || !absent(&record.intent.stage)?
        {
            return Err(invalid(
                "active registration and committed NEW evidence disagree",
            ));
        }
        let package = ManagedProject::open(registry, &binding.descriptor, &binding.root_path)?;
        package.match_binding(binding)?;
        package.verify_descriptor()?;
        if lineage::sha256(&package.descriptor_bytes()?)
            != record
                .evidence
                .as_ref()
                .expect("verified evidence is present")
                .descriptor_sha256
        {
            return Err(invalid("committed package descriptor bytes changed"));
        }
        {
            let db = package.connection(true)?;
            package.verify_at(&db, binding.verified_schema_version)?;
        }
        Ok(package)
    }

    fn build_stage(
        &self,
        registry: &Registry<'_>,
        intent: &Intent,
        source: Option<&Connection>,
    ) -> Result<String> {
        intent.validate(registry, &intent.descriptor.operation_id)?;
        registry.expect_unbound(intent)?;
        fs::create_dir(&intent.stage).code(PATH)?;
        let stage = Pin::dir(&intent.stage, &self.owner)?;
        let data = intent.stage.join("data");
        fs::create_dir(&data).code(PATH)?;
        let _data = Pin::dir(&data, &self.owner)?;
        let assets = intent.stage.join("assets");
        fs::create_dir(&assets).code(PATH)?;
        let _assets = Pin::dir(&assets, &self.owner)?;
        create_file(&intent.stage.join(PROJECT_LOCK), b"")?;
        let db_path = data.join("project.sqlite3");
        create_file(&db_path, b"")?;
        let package = ManagedProject::open(registry, &intent.descriptor, &intent.stage)?;
        if package.root.id != stage.id {
            return Err(invalid("exclusive NEW stage changed"));
        }
        let mut db = package.connection(false)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .code(SQL)?;
        let migration = &MIGRATIONS[0];
        tx.execute_batch(migration.sql).code(SQL)?;
        if let (Some(intake), Some(source)) = (&intent.intake, source) {
            intake::import(&tx, source)?;
            intake.reconciliation.verify_baseline(&tx)?;
        } else {
            let time = timestamp()?;
            tx.execute(
                "INSERT INTO projects(id,name,created_at,updated_at) VALUES(?1,?2,?3,?3)",
                params![intent.descriptor.project_id, intent.display_name, time],
            )
            .code(SQL)?;
        }
        tx.pragma_update(None, "application_id", intent.descriptor.application_id)
            .code(SQL)?;
        lineage::register(&tx, migration, &self.release.version)?;
        if lineage::read_state(&tx, package.context())?.version != 1 {
            return Err(invalid(
                "initialized project is outside confirmed baseline 001",
            ));
        }
        checks::verify(&tx, package.context(), 1)?;
        tx.commit().code(ErrorCode::MigrationCommitUnknown)?;
        db.close().map_err(|(_, error)| error).code(SQL)?;
        let backups = intent.stage.join("backups");
        fs::create_dir(&backups).code(PATH)?;
        let _backups = Pin::dir(&backups, &self.owner)?;
        let pair_parent = backups.join("pre-migration");
        fs::create_dir(&pair_parent).code(PATH)?;
        let _pair_parent = Pin::dir(&pair_parent, &self.owner)?;
        let report = MigrationRunner::default().migrate_managed(&package, intent.schema)?;
        if report.from_version != 1
            || report.to_version != intent.schema
            || !report
                .applied
                .iter()
                .map(|applied| applied.migration.version)
                .eq(2..=intent.schema)
        {
            return Err(invalid(
                "NEW did not traverse the standard migration lineage",
            ));
        }
        let pair = report
            .backup
            .ok_or_else(|| invalid("NEW has no migration backup pair"))?;
        let name = pair
            .backup_path
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .ok_or_else(|| invalid("invalid migration pair directory"))?
            .to_owned();
        create_file(
            &intent.stage.join(DESCRIPTOR),
            &serialize(&intent.descriptor)?,
        )?;
        flush_database(&db_path)?;
        Ok(name)
    }

    fn capture(
        &self,
        package: &ManagedProject<'_>,
        intent: &Intent,
        pair_name: &str,
    ) -> Result<Evidence> {
        package.verify_descriptor()?;
        package.revalidate()?;
        exact_entries(
            package.root_path(),
            &[PROJECT_LOCK, "assets", "backups", "data", DESCRIPTOR],
        )?;
        exact_entries(&package.root_path().join("data"), &["project.sqlite3"])?;
        let assets = package.root_path().join("assets");
        let _assets = Pin::dir(&assets, &self.owner)?;
        exact_entries(&assets, &[])?;
        let mut db = package.connection(true)?;
        let snapshot = db.transaction().code(SQL)?;
        package.verify_at(&snapshot, intent.schema)?;
        if let Some(intake) = &intent.intake {
            intake.reconciliation.verify_final(&snapshot)?;
        } else if project_info(&snapshot, &intent.descriptor.project_id)?.name
            != intent.display_name
            || !zero_business_data(&snapshot, &intent.descriptor.project_id)?
        {
            return Err(invalid(
                "NEW data differs from the authorized empty initial dataset",
            ));
        }
        snapshot.commit().code(SQL)?;
        db.close().map_err(|(_, error)| error).code(SQL)?;
        let backups = package.root_path().join("backups");
        let _backups = Pin::dir(&backups, &self.owner)?;
        exact_entries(&backups, &["pre-migration"])?;
        let pairs = backups.join("pre-migration");
        let _pairs = Pin::dir(&pairs, &self.owner)?;
        let name_valid = pair_name.strip_prefix("backup-").is_some_and(|suffix| {
            !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
        });
        if !name_valid {
            return Err(invalid("unexpected NEW migration backup inventory"));
        }
        exact_entries(&pairs, &[pair_name])?;
        let pair = pairs.join(pair_name);
        let _pair = Pin::dir(&pair, &self.owner)?;
        exact_entries(&pair, &["database.sqlite", "manifest.json"])?;
        let db_path = pair.join("database.sqlite");
        let _db = Pin::file(&db_path, &self.owner)?;
        require_no_sidecars(&db_path)?;
        let manifest = pair.join("manifest.json");
        let _manifest = Pin::file(&manifest, &self.owner)?;
        let pair_digest = backup::verify_managed_pair(&db_path, &manifest, package.context(), 1)?;
        if let Some(intake) = &intent.intake {
            let baseline = connect(&db_path, true)?;
            intake.reconciliation.verify_baseline(&baseline)?;
            baseline.close().map_err(|(_, error)| error).code(SQL)?;
        }
        let database_sha256 = backup::digest_file(package.database_path())?;
        let descriptor_sha256 = lineage::sha256(&package.descriptor_bytes()?);
        package.revalidate()?;
        Ok(Evidence {
            binding: Binding {
                descriptor: intent.descriptor.clone(),
                root_path: intent.final_root.clone(),
                root: package.root.id,
                database: package.db.id,
                lock: package.lock.id,
                verified_schema_version: intent.schema,
            },
            database_sha256,
            descriptor_sha256,
            initial_empty_inventory: intent.intake.is_none(),
            initial_pair_directory: pair_name.into(),
            initial_pair_db_sha256: pair_digest,
            initial_pair_manifest_sha256: backup::digest_file(&manifest)?,
        })
    }

    fn verify_candidate<'a>(
        &self,
        registry: &'a Registry<'_>,
        intent: &Intent,
        evidence: &Evidence,
    ) -> Result<ManagedProject<'a>> {
        intent.validate(registry, &intent.descriptor.operation_id)?;
        registry.expect_unbound(intent)?;
        ensure_absent(&intent.stage)?;
        let package = ManagedProject::open(registry, &intent.descriptor, &intent.final_root)?;
        package.match_binding(&evidence.binding)?;
        if self.capture(&package, intent, &evidence.initial_pair_directory)? != *evidence {
            return Err(invalid(
                "published NEW evidence differs from the verified stage",
            ));
        }
        Ok(package)
    }

    fn activate(
        &self,
        registry: &Registry<'_>,
        intent: &Intent,
        evidence: &Evidence,
    ) -> Result<ActivationReceipt> {
        let mut candidate = self.verify_candidate(registry, intent, evidence)?;
        registry.activate(intent, evidence)?;
        boundary("pointer");
        let state = registry.operation(&intent.descriptor.operation_id)?;
        if state.receipt.as_ref() != Some(&evidence.binding)
            || state.evidence.as_ref() != Some(evidence)
            || registry.binding(&intent.descriptor.registration_id)? != evidence.binding
        {
            return Err(unknown("NEW activation could not be confirmed"));
        }
        candidate.active_binding = Some(evidence.binding.clone());
        candidate.revalidate()?;
        candidate.match_binding(&evidence.binding)?;
        candidate.verify_descriptor()?;
        boundary("readback");
        Ok(ActivationReceipt::from(&intent.descriptor))
    }
}

pub(crate) struct ManagedProject<'a> {
    registry: &'a Registry<'a>,
    context: MigrationContext,
    descriptor: Descriptor,
    pub(super) root: Pin,
    data: Pin,
    pub(super) db: Pin,
    pub(super) lock: Pin,
    descriptor_pin: Option<Pin>,
    pub(super) active_binding: Option<Binding>,
    external_parent: Option<std::rc::Rc<super::relocate::MoveParent>>,
}

impl<'a> ManagedProject<'a> {
    fn open(registry: &'a Registry<'_>, descriptor: &Descriptor, path: &Path) -> Result<Self> {
        Self::open_in(registry, descriptor, path, None)
    }

    pub(super) fn open_in(
        registry: &'a Registry<'_>,
        descriptor: &Descriptor,
        path: &Path,
        external_parent: Option<std::rc::Rc<super::relocate::MoveParent>>,
    ) -> Result<Self> {
        registry.host.validate_descriptor(descriptor)?;
        let (parent, parent_path) = external_parent.as_ref().map_or(
            (&registry.target_parent, registry.package_parent.as_path()),
            |parent| (parent.pin(), parent.path()),
        );
        parent.revalidate(true, &registry.host.owner)?;
        if path.parent() != Some(parent_path) {
            return Err(invalid("package is outside the pinned destination parent"));
        }
        let owner = &registry.host.owner;
        let root = Pin::dir(path, owner)?;
        let lock = Pin::lock(&path.join(PROJECT_LOCK), owner)?;
        let data_path = path.join("data");
        let data = Pin::dir(&data_path, owner)?;
        let database_path = data_path.join("project.sqlite3");
        let db = Pin::file(&database_path, owner)?;
        if [root.id, lock.id, data.id, db.id]
            .iter()
            .any(|id| id.volume_serial != parent.id.volume_serial)
        {
            return Err(invalid("package crossed the pinned parent volume"));
        }
        let context = registry.host.project_context(descriptor, path);
        let descriptor_path = path.join(DESCRIPTOR);
        let descriptor_pin = if absent(&descriptor_path)? {
            None
        } else {
            Some(Pin::file(&descriptor_path, owner)?)
        };
        let active_binding = registry.optional_binding(&descriptor.registration_id)?;
        let package = Self {
            registry,
            context,
            descriptor: descriptor.clone(),
            root,
            data,
            db,
            lock,
            descriptor_pin,
            active_binding,
            external_parent,
        };
        package.revalidate()?;
        Ok(package)
    }

    pub(crate) fn context(&self) -> &MigrationContext {
        &self.context
    }

    pub(super) fn root_path(&self) -> &Path {
        &self.context.project_root
    }

    pub(super) fn database_path(&self) -> &Path {
        &self.context.database_path
    }

    fn revalidate_identity(&self) -> Result<()> {
        self.registry.revalidate()?;
        if let Some(parent) = &self.external_parent {
            parent.pin().revalidate(true, &self.registry.host.owner)?;
        }
        let owner = &self.registry.host.owner;
        self.root.revalidate(true, owner)?;
        self.data.revalidate(true, owner)?;
        self.db.revalidate(false, owner)?;
        self.lock.revalidate(false, owner)?;
        if self
            .registry
            .optional_binding(&self.descriptor.registration_id)?
            != self.active_binding
        {
            return Err(invalid(
                "project registration changed while the package was pinned",
            ));
        }
        Ok(())
    }

    pub(crate) fn revalidate(&self) -> Result<()> {
        self.revalidate_identity()?;
        require_no_sidecars(self.database_path())
    }

    pub(super) fn connection(&self, read_only: bool) -> Result<Connection> {
        self.revalidate()?;
        paths::check_legacy_read_journal(self.database_path())?;
        let db = connect(self.database_path(), read_only)?;
        let mode: String = db
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .code(SQL)?;
        if mode != "delete" {
            return Err(invalid(
                "managed host requires standalone rollback journal mode",
            ));
        }
        Ok(db)
    }

    pub(crate) fn check_schema_capability(&self, schema: i64) -> Result<()> {
        if !self.registry.host.release.allows(schema) {
            return Err(MigrationError::new(
                ErrorCode::DatabaseSchemaNewerThanApp,
                "host build cannot admit this package schema",
            ));
        }
        Ok(())
    }

    pub(super) fn schema(&self, db: &Connection) -> Result<i64> {
        let version =
            lineage::read_state_at(db, &self.context, self.registry.host.release.maximum_schema)?
                .version;
        self.check_schema_capability(version)?;
        Ok(version)
    }

    pub(super) fn verify_at(&self, db: &Connection, schema: i64) -> Result<()> {
        if self.schema(db)? != schema {
            return Err(invalid(
                "database schema differs from verified package binding",
            ));
        }
        checks::verify(db, &self.context, schema)?;
        Ok(())
    }

    pub(super) fn verify(&self, db: &Connection) -> Result<()> {
        let version = self.schema(db)?;
        checks::verify(db, &self.context, version)?;
        Ok(())
    }

    pub(super) fn verify_descriptor(&self) -> Result<()> {
        let descriptor: Descriptor = parse(&self.descriptor_bytes()?)?;
        if descriptor != self.descriptor {
            return Err(invalid(
                "package descriptor differs from trusted registration",
            ));
        }
        Ok(())
    }

    pub(super) fn descriptor_bytes(&self) -> Result<Vec<u8>> {
        let owner = &self.registry.host.owner;
        self.descriptor_pin
            .as_ref()
            .ok_or_else(|| invalid("package descriptor is missing"))?
            .revalidate(false, owner)?;
        read_regular(&self.root_path().join(DESCRIPTOR), owner, 16384)
    }

    pub(super) fn match_binding(&self, binding: &Binding) -> Result<()> {
        if self.descriptor != binding.descriptor
            || self.root_path() != binding.root_path
            || self.root.id != binding.root
            || self.db.id != binding.database
            || self.lock.id != binding.lock
            || !self
                .registry
                .host
                .release
                .allows(binding.verified_schema_version)
        {
            return Err(invalid(
                "package root, database or lock differs from the binding",
            ));
        }
        Ok(())
    }
}

fn exact_entries(directory: &Path, expected: &[&str]) -> Result<()> {
    let files = fs::read_dir(directory)
        .code(PATH)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<std::io::Result<Vec<_>>>()
        .code(PATH)?;
    if files.len() != expected.len()
        || expected
            .iter()
            .any(|name| !files.iter().any(|file| file == *name))
    {
        return Err(invalid(format!(
            "unexpected NEW contents in {}",
            directory.display()
        )));
    }
    Ok(())
}

pub(super) fn project_info(db: &Connection, id: &str) -> Result<ProjectBatch> {
    db.query_row(
        "SELECT name,updated_at FROM projects WHERE id=?1 AND deleted_at IS NULL",
        [id],
        |row| {
            Ok(ProjectBatch {
                name: row.get(0)?,
                updated_at: row.get(1)?,
            })
        },
    )
    .code(SQL)
}

fn zero_business_data(db: &Connection, project: &str) -> Result<bool> {
    let project_subject_only: bool = db
        .query_row(
            "SELECT count(*)=1 AND count(CASE WHEN subject_type='project'
          AND subject_id=?1 AND project_id IS NULL AND lifecycle_state='active' THEN 1 END)=1
          FROM revision_subjects",
            [project],
            |row| row.get(0),
        )
        .code(SQL)?;
    if !project_subject_only {
        return Ok(false);
    }
    // Empty rows in all business tables prove the absence of persistent refs.
    let mut statement = db.prepare(
        "SELECT name FROM sqlite_schema WHERE type='table' AND name NOT IN ('projects','schema_migrations','revision_subjects') AND name NOT GLOB 'sqlite_*'",
    ).code(SQL)?;
    let names = statement
        .query_map([], |row| row.get::<_, String>(0))
        .code(SQL)?;
    for table in names {
        let escaped = table.code(SQL)?.replace('"', "\"\"");
        if db
            .query_row(
                &format!("SELECT EXISTS(SELECT 1 FROM \"{escaped}\")"),
                [],
                |row| row.get::<_, bool>(0),
            )
            .code(SQL)?
        {
            return Ok(false);
        }
    }
    Ok(true)
}
