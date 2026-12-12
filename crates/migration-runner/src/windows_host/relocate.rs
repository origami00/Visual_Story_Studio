use std::io;
use std::rc::Rc;

use rusqlite::{Connection, OptionalExtension, params};

use super::{native_files, project::ManagedProject, *};
use crate::{backup, lineage};

#[derive(Clone, Copy)]
pub(super) enum CommandHistory {
    Empty,
    #[cfg(all(test, feature = "command-preview"))]
    InlineDocumentRenames,
}

pub(super) const MOVES: &str = "
CREATE TABLE move_operations (
    operation_id TEXT PRIMARY KEY,
    registration_id TEXT NOT NULL REFERENCES active_binding(registration_id),
    target_generation INTEGER NOT NULL CHECK(target_generation>1),
    intent BLOB NOT NULL,
    evidence BLOB,
    receipt BLOB,
    pending_slot INTEGER CHECK(pending_slot=1),
    UNIQUE(registration_id, target_generation),
    UNIQUE(registration_id, pending_slot)
) STRICT;";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Location {
    pub(super) path: PathBuf,
    id: FileId,
}

pub(super) struct MoveParent {
    pub(super) location: Location,
    pins: Vec<Pin>,
}

impl MoveParent {
    pub(super) fn select(host: &WindowsProjectHost, selected: &Path) -> Result<Rc<Self>> {
        Self::select_excluding(host, selected, None)
    }

    pub(super) fn select_excluding(
        host: &WindowsProjectHost,
        selected: &Path,
        blocked: Option<&Path>,
    ) -> Result<Rc<Self>> {
        let (path, pins) =
            native_files::pin_known_parent_excluding(selected, &host.owner, blocked)?;
        let family = host
            .root
            .parent()
            .ok_or_else(|| invalid("environment family is missing"))?;
        let packages = host.root.join("projects").join("packages");
        // Permit the default parent or a separate user-selected local parent.
        // Related ancestors could overlap another environment or an installer.
        if path != packages && overlaps(&path, family) {
            return Err(invalid("MOVE target overlaps an application environment"));
        }
        if host
            .install_root
            .as_ref()
            .is_some_and(|root| overlaps(&path, root))
        {
            return Err(invalid("MOVE target overlaps the installed application"));
        }
        for ancestor in path.ancestors().filter(|ancestor| ancestor.is_absolute()) {
            if !absent(&ancestor.join(DESCRIPTOR))? {
                return Err(invalid("MOVE target is inside an existing project package"));
            }
        }
        let id = pins.last().expect("Windows path has a pinned drive").id;
        Ok(Rc::new(Self {
            location: Location { path, id },
            pins,
        }))
    }

    pub(super) fn reopen(host: &WindowsProjectHost, expected: &Location) -> Result<Rc<Self>> {
        let dos = expected
            .path
            .to_str()
            .and_then(|value| value.strip_prefix(r"\\?\"))
            .ok_or_else(|| invalid("recorded target parent is not a canonical DOS directory"))?;
        let parent = Self::select(host, Path::new(dos))?;
        if &parent.location != expected {
            return Err(invalid("recorded MOVE parent changed"));
        }
        Ok(parent)
    }
}

pub(super) fn overlaps(a: &Path, b: &Path) -> bool {
    // The OS provided the canonical names for both paths.
    a.starts_with(b) || b.starts_with(a)
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveIntent {
    source: Binding,
    captured: Inventory,
    target: Descriptor,
    parent: Location,
    stage: PathBuf,
    final_root: PathBuf,
}

impl MoveIntent {
    fn validate(&self, host: &WindowsProjectHost, operation: &str) -> Result<()> {
        host.validate_descriptor(&self.source.descriptor)?;
        host.validate_descriptor(&self.target)?;
        let old = &self.source.descriptor;
        let leaf = self
            .final_root
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| invalid("missing MOVE target name"))?;
        validate_name(leaf)?;
        if self.target.operation_id != operation
            || self.target.registration_id != old.registration_id
            || self.target.project_id != old.project_id
            || self.target.generation <= old.generation
            || self.stage != self.parent.path.join(format!(".move-{operation}"))
            || self.final_root != self.parent.path.join(leaf)
            || overlaps(&self.source.root_path, &self.final_root)
            || overlaps(&self.source.root_path, &self.stage)
        {
            return Err(invalid("MOVE intent has conflicting identities or paths"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pair {
    pub(super) name: String,
    pub(super) database_sha256: String,
    pub(super) manifest_sha256: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Inventory {
    pub(super) database_sha256: String,
    pub(super) descriptor_sha256: String,
    pub(super) pairs: Vec<Pair>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveEvidence {
    target: Inventory,
    binding: Binding,
}

struct MoveRecord {
    intent: MoveIntent,
    evidence: Option<MoveEvidence>,
    receipt: Option<Binding>,
    pending: bool,
}

#[derive(Debug, Eq, PartialEq)]
pub enum MoveRecovery {
    PausedBeforePublication,
    PublishedAwaitingActivation,
    Abandoned,
    Committed(ActivationReceipt),
}

pub(super) fn version(db: &Connection) -> Result<i64> {
    db.pragma_query_value(None, "user_version", |row| row.get(0))
        .code(SQL)
}

pub(super) fn check_new_available(db: &Connection, intent: &Intent) -> Result<()> {
    if version(db)? == 1 {
        return Ok(());
    }
    if moved_paths_or_operation(db, &intent.descriptor.operation_id, &intent.final_root)? {
        return Err(invalid(
            "NEW operation or target conflicts with a recorded MOVE",
        ));
    }
    Ok(())
}

fn moved_paths_or_operation(db: &Connection, operation: &str, path: &Path) -> Result<bool> {
    let mut stmt = db
        .prepare("SELECT intent,pending_slot,receipt IS NOT NULL FROM move_operations")
        .code(SQL)?;
    for raw in stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })
        .code(SQL)?
    {
        let (raw, pending, committed) = raw.code(SQL)?;
        let intent: MoveIntent = parse(&raw)?;
        if intent.target.operation_id == operation
            || (committed && overlaps(&intent.source.root_path, path))
            || ((overlaps(&intent.final_root, path) || overlaps(&intent.stage, path))
                && (pending.is_some()
                    || committed
                    || !absent(&intent.final_root)?
                    || !absent(&intent.stage)?))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

impl Registry<'_> {
    pub(super) fn has_pending_lifecycle(&self, registration: &str) -> Result<bool> {
        if self.has_pending_restore(registration)? {
            return Ok(true);
        }
        if version(&self.db)? == 1 {
            return Ok(false);
        }
        self.db
            .prepare("SELECT 1 FROM move_operations WHERE registration_id=?1 AND pending_slot=1")
            .code(SQL)?
            .exists([registration])
            .code(SQL)
    }

    fn move_record(&self, operation: &str) -> Result<MoveRecord> {
        self.revalidate()?;
        if version(&self.db)? == 1 {
            return Err(invalid("unknown MOVE operation"));
        }
        let (registration, generation, intent, evidence, receipt, pending) = self
            .db
            .query_row(
                "SELECT registration_id,target_generation,intent,evidence,receipt,pending_slot
               FROM move_operations WHERE operation_id=?1",
                [operation],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, Vec<u8>>(2)?,
                        r.get::<_, Option<Vec<u8>>>(3)?,
                        r.get::<_, Option<Vec<u8>>>(4)?,
                        r.get::<_, Option<i64>>(5)?,
                    ))
                },
            )
            .optional()
            .code(SQL)?
            .ok_or_else(|| invalid("unknown MOVE operation"))?;
        let intent: MoveIntent = parse(&intent)?;
        intent.validate(self.host, operation)?;
        let evidence: Option<MoveEvidence> = evidence.as_deref().map(parse).transpose()?;
        let receipt: Option<Binding> = receipt.as_deref().map(parse).transpose()?;
        if registration != intent.target.registration_id
            || generation != intent.target.generation
            || receipt.as_ref().is_some_and(|receipt| {
                pending.is_some() || evidence.as_ref().map(|e| &e.binding) != Some(receipt)
            })
            || evidence.as_ref().is_some_and(|proof| {
                proof.binding.descriptor != intent.target
                    || proof.binding.root_path != intent.final_root
                    || proof.binding.verified_schema_version != SCHEMA
                    || intent.captured.database_sha256 != proof.target.database_sha256
                    || intent.captured.pairs != proof.target.pairs
            })
        {
            return Err(invalid("MOVE record, evidence and receipt disagree"));
        }
        Ok(MoveRecord {
            intent,
            evidence,
            receipt,
            pending: pending.is_some(),
        })
    }

    pub(super) fn next_move_generation(&self, source: &Binding) -> Result<i64> {
        let recorded: Option<i64> = self
            .db
            .query_row(
                "SELECT max(target_generation) FROM move_operations WHERE registration_id=?1",
                [&source.descriptor.registration_id],
                |r| r.get(0),
            )
            .code(SQL)?;
        let reserved = self.max_restore_generation(&source.descriptor.registration_id)?;
        recorded
            .unwrap_or(1)
            .max(reserved)
            .max(source.descriptor.generation)
            .checked_add(1)
            .ok_or_else(|| invalid("MOVE generation overflow"))
    }

    pub(super) fn check_move_destination(&self, operation: &str, path: &Path) -> Result<()> {
        super::restore::check_restore_conflict(&self.db, operation, path)?;
        let occupied = self
            .db
            .prepare(
                "SELECT 1 FROM new_intents WHERE operation_id=?1 OR final_root=?2 COLLATE NOCASE
             UNION ALL SELECT 1 FROM active_binding WHERE root_path=?2 COLLATE NOCASE",
            )
            .code(SQL)?
            .exists(params![operation, path.to_str()])
            .code(SQL)?;
        if occupied
            || (version(&self.db)? >= 2 && moved_paths_or_operation(&self.db, operation, path)?)
        {
            return Err(invalid("MOVE operation or target was already recorded"));
        }
        Ok(())
    }

    fn insert_move(&self, intent: &MoveIntent) -> Result<()> {
        intent.validate(self.host, &intent.target.operation_id)?;
        if self.binding(&intent.target.registration_id)? != intent.source
            || self.has_pending_lifecycle(&intent.target.registration_id)?
            || self.next_move_generation(&intent.source)? != intent.target.generation
        {
            return Err(invalid(
                "MOVE expected a stable old binding with no existing intent",
            ));
        }
        self.check_move_destination(&intent.target.operation_id, &intent.final_root)?;
        let tx = self.transaction()?;
        tx.execute(
            "INSERT INTO move_operations VALUES (?1,?2,?3,?4,NULL,NULL,1)",
            params![
                intent.target.operation_id,
                intent.target.registration_id,
                intent.target.generation,
                serialize(intent)?
            ],
        )
        .code(SQL)?;
        self.commit(tx)?;
        let record = self.move_record(&intent.target.operation_id)?;
        if record.intent != *intent || !record.pending || record.evidence.is_some() {
            return Err(unknown("MOVE intent could not be read back"));
        }
        Ok(())
    }

    fn prepare_move(&self, intent: &MoveIntent, evidence: &MoveEvidence) -> Result<()> {
        let tx = self.transaction()?;
        if tx
            .execute(
                "UPDATE move_operations SET evidence=?1 WHERE operation_id=?2 AND intent=?3
                AND pending_slot=1 AND evidence IS NULL AND receipt IS NULL",
                params![
                    serialize(evidence)?,
                    intent.target.operation_id,
                    serialize(intent)?
                ],
            )
            .code(SQL)?
            != 1
        {
            return Err(invalid("cannot prepare the recorded MOVE"));
        }
        self.commit(tx)?;
        let record = self.move_record(&intent.target.operation_id)?;
        if !record.pending || record.evidence.as_ref() != Some(evidence) {
            return Err(unknown("MOVE evidence could not be read back"));
        }
        Ok(())
    }

    fn complete_move(&self, intent: &MoveIntent, evidence: &MoveEvidence) -> Result<()> {
        let tx = self.transaction()?;
        let binding = &evidence.binding;
        if tx
            .execute(
                "UPDATE active_binding SET generation=?1,root_path=?2,operation_id=?3,binding=?4
             WHERE registration_id=?5 AND generation=?6 AND binding=?7",
                params![
                    intent.target.generation,
                    binding.root_path.to_str(),
                    intent.target.operation_id,
                    serialize(binding)?,
                    intent.target.registration_id,
                    intent.source.descriptor.generation,
                    serialize(&intent.source)?
                ],
            )
            .code(SQL)?
            != 1
            || tx
                .execute(
                    "UPDATE move_operations SET receipt=?1,pending_slot=NULL WHERE operation_id=?2
                AND intent=?3 AND evidence=?4 AND pending_slot=1 AND receipt IS NULL",
                    params![
                        serialize(binding)?,
                        intent.target.operation_id,
                        serialize(intent)?,
                        serialize(evidence)?
                    ],
                )
                .code(SQL)?
                != 1
        {
            return Err(invalid("MOVE lost its old binding or prepared evidence"));
        }
        self.commit(tx)
    }

    fn abandon_move(&self, intent: &MoveIntent) -> Result<()> {
        if self.binding(&intent.target.registration_id)? != intent.source {
            return Err(invalid("cannot abandon MOVE with a changed old binding"));
        }
        let tx = self.transaction()?;
        if tx
            .execute(
                "UPDATE move_operations SET pending_slot=NULL WHERE operation_id=?1
                AND intent=?2 AND pending_slot=1 AND receipt IS NULL",
                params![intent.target.operation_id, serialize(intent)?],
            )
            .code(SQL)?
            != 1
        {
            return Err(invalid("MOVE is no longer pending"));
        }
        self.commit(tx)?;
        if self.move_record(&intent.target.operation_id)?.pending {
            return Err(unknown("MOVE abandonment could not be confirmed"));
        }
        Ok(())
    }

    fn predecessor(&self, binding: &Binding) -> Result<Binding> {
        if let Some(source) = self.restore_predecessor(binding)? {
            return Ok(source);
        }
        let record = self.move_record(&binding.descriptor.operation_id)?;
        if record.receipt.as_ref() != Some(binding) {
            return Err(invalid("MOVE history does not confirm the stored binding"));
        }
        Ok(record.intent.source)
    }

    pub(super) fn creation_ancestor(&self, current: &Binding) -> Result<Binding> {
        let mut current = current.clone();
        while current.descriptor.generation > 1 {
            current = self.predecessor(&current)?;
        }
        Ok(current)
    }

    pub(super) fn confirms_ancestor(
        &self,
        current: &Binding,
        historical: &Binding,
    ) -> Result<bool> {
        let mut current = current.clone();
        while current.descriptor.generation > historical.descriptor.generation {
            current = self.predecessor(&current)?;
        }
        Ok(&current == historical)
    }
}

impl WindowsProjectHost {
    /// Moves the selected active generation to a new name under a user-approved
    /// existing local NTFS directory. The old package is retained in full.
    pub fn move_project(
        &self,
        operation: &str,
        registration: &str,
        expected_generation: i64,
        selected_parent: &Path,
        directory_name: &str,
    ) -> Result<ActivationReceipt> {
        validate_uuid(operation)?;
        validate_name(directory_name)?;
        let registry = Registry::open(self)?;
        let binding = registry.binding_at(registration, expected_generation)?;
        let source = self.verified_bound(&registry, &binding)?;
        let parent = MoveParent::select(self, selected_parent)?;
        let final_root = parent.path().join(directory_name);
        let stage = parent.path().join(format!(".move-{operation}"));
        if overlaps(&binding.root_path, &final_root) || overlaps(&binding.root_path, &stage) {
            return Err(invalid("MOVE positions overlap the active package"));
        }
        registry.check_move_destination(operation, &final_root)?;
        ensure_no_target_alias(&final_root)?;
        ensure_absent(&final_root)?;
        ensure_absent(&stage)?;
        let genesis = self.require_new_origin(&registry, &binding)?;
        let _sealed_source = seal_db(&source, &self.owner)?;
        let captured = inventory(&source, &self.owner)?;
        let initial_pair = Pair {
            name: genesis.initial_pair_directory,
            database_sha256: genesis.initial_pair_db_sha256,
            manifest_sha256: genesis.initial_pair_manifest_sha256,
        };
        if !captured.pairs.contains(&initial_pair) {
            return Err(invalid(
                "MOVE source has lost the original published backup pair",
            ));
        }
        if binding.descriptor.generation > 1 {
            let previous = self.binding_pairs(&registry, &binding)?;
            if !previous.iter().all(|pair| captured.pairs.contains(pair)) {
                return Err(invalid(
                    "MOVE source lost previously confirmed backup pairs",
                ));
            }
        }
        registry.upgrade_for_move()?;
        let target = Descriptor {
            generation: registry.next_move_generation(&binding)?,
            operation_id: operation.into(),
            ..binding.descriptor.clone()
        };
        let intent = MoveIntent {
            source: binding,
            captured,
            target,
            parent: parent.location.clone(),
            stage,
            final_root,
        };
        registry.insert_move(&intent)?;
        boundary("move-intent");
        self.build_move(&registry, &source, &parent, &intent)
    }

    /// Looks up the operation. Explicit resume advances a provable candidate.
    pub fn recover_move(&self, operation: &str, resume: bool) -> Result<MoveRecovery> {
        validate_uuid(operation)?;
        let registry = Registry::open(self)?;
        let record = registry.move_record(operation)?;
        let intent = &record.intent;
        let current = registry.binding(&intent.target.registration_id)?;
        if let Some(receipt) = &record.receipt {
            if !registry.confirms_ancestor(&current, receipt)? {
                return Err(invalid(
                    "MOVE receipt is outside the current activation history",
                ));
            }
            let _active = self.verified_binding_package(&registry, &current)?;
            return Ok(MoveRecovery::Committed(ActivationReceipt::from(
                &receipt.descriptor,
            )));
        }
        if !record.pending {
            return Ok(MoveRecovery::Abandoned);
        }
        if current != intent.source {
            return Err(invalid(
                "pending MOVE source no longer matches the active generation",
            ));
        }
        let source = self.verified_binding_package(&registry, &current)?;
        let _sealed_source = seal_db(&source, &self.owner)?;
        if inventory(&source, &self.owner)? != intent.captured {
            return Err(invalid(
                "unresolved MOVE old source drifted from its recorded snapshot",
            ));
        }
        let parent = MoveParent::reopen(self, &intent.parent)?;
        let staged = !absent(&intent.stage)?;
        let published = !absent(&intent.final_root)?;
        if staged && published {
            return Err(invalid("both recorded MOVE candidates exist"));
        }
        if !published {
            if resume && !staged && record.evidence.is_none() {
                return self
                    .build_move(&registry, &source, &parent, intent)
                    .map(MoveRecovery::Committed);
            }
            return Ok(MoveRecovery::PausedBeforePublication);
        }
        let evidence = record
            .evidence
            .as_ref()
            .ok_or_else(|| invalid("published MOVE has no confirmed evidence"))?;
        if resume {
            return self
                .activate_move(&registry, &source, &parent, intent, evidence)
                .map(MoveRecovery::Committed);
        }
        let _candidate =
            self.verify_published_move(&registry, &source, &parent, intent, evidence)?;
        Ok(MoveRecovery::PublishedAwaitingActivation)
    }

    /// Closes a pending MOVE while retaining all candidate files. It proves that
    /// the untouched old generation is still safe and active before resuming it.
    pub fn abandon_pending_move(&self, operation: &str) -> Result<()> {
        validate_uuid(operation)?;
        let registry = Registry::open(self)?;
        let record = registry.move_record(operation)?;
        if !record.pending || record.receipt.is_some() {
            return Err(invalid("MOVE is not awaiting abandonment"));
        }
        let active = registry.binding(&record.intent.target.registration_id)?;
        if active != record.intent.source {
            return Err(invalid("MOVE old binding changed"));
        }
        let parent = MoveParent::reopen(self, &record.intent.parent)?;
        let staged = !absent(&record.intent.stage)?;
        let published = !absent(&record.intent.final_root)?;
        if (staged && published) || (published && record.evidence.is_none()) {
            return Err(invalid(
                "contradictory MOVE candidates must be preserved for diagnosis",
            ));
        }
        let source = self.verified_binding_package(&registry, &active)?;
        let _sealed_source = seal_db(&source, &self.owner)?;
        let observed = inventory(&source, &self.owner)?;
        if observed != record.intent.captured {
            return Err(invalid(
                "MOVE abandonment requires the unchanged old snapshot",
            ));
        }
        if let Some(evidence) = &record.evidence {
            if !staged && !published {
                return Err(invalid(
                    "MOVE abandonment has contradictory source or candidate evidence",
                ));
            }
            if published {
                let _candidate = self.verify_published_move(
                    &registry,
                    &source,
                    &parent,
                    &record.intent,
                    evidence,
                )?;
            } else {
                let target = ManagedProject::open_in(
                    &registry,
                    &record.intent.target,
                    &record.intent.stage,
                    Some(parent),
                )?;
                check_candidate(&target, &record.intent, evidence, &self.owner)?;
            }
        }
        registry.abandon_move(&record.intent)
    }

    pub(super) fn require_new_origin(
        &self,
        registry: &Registry<'_>,
        binding: &Binding,
    ) -> Result<Evidence> {
        let origin = registry.creation_ancestor(binding)?;
        let genesis = registry.operation(&origin.descriptor.operation_id)?;
        let proof = genesis
            .evidence
            .ok_or_else(|| invalid("missing NEW origin evidence"))?;
        if genesis.receipt.as_ref() != Some(&origin)
            || genesis.intent.intake.is_some()
            || !proof.initial_empty_inventory
            || proof.binding != origin
        {
            return Err(invalid(
                "MOVE first slice requires a verified NEW lineage without intake or asset writes",
            ));
        }
        Ok(proof)
    }

    pub(super) fn binding_pairs(
        &self,
        registry: &Registry<'_>,
        binding: &Binding,
    ) -> Result<Vec<Pair>> {
        if let Some(pairs) = registry.restore_binding_pairs(binding)? {
            return Ok(pairs);
        }
        let record = registry.move_record(&binding.descriptor.operation_id)?;
        if record.receipt.as_ref() != Some(binding) {
            return Err(invalid("backup history lacks this MOVE binding"));
        }
        Ok(record
            .evidence
            .ok_or_else(|| invalid("missing MOVE evidence"))?
            .target
            .pairs)
    }

    pub(super) fn verified_move_package<'a>(
        &self,
        registry: &'a Registry<'_>,
        binding: &Binding,
    ) -> Result<ManagedProject<'a>> {
        let record = registry.move_record(&binding.descriptor.operation_id)?;
        let evidence = record
            .evidence
            .ok_or_else(|| invalid("active MOVE is missing its evidence"))?;
        if record.receipt.as_ref() != Some(binding)
            || evidence.binding != *binding
            || !absent(&record.intent.stage)?
        {
            return Err(invalid("activation and MOVE receipt disagree"));
        }
        self.require_new_origin(registry, binding)?;
        let parent = MoveParent::reopen(self, &record.intent.parent)?;
        let package = ManagedProject::open_in(
            registry,
            &binding.descriptor,
            &binding.root_path,
            Some(parent),
        )?;
        package.match_binding(binding)?;
        package.verify_descriptor()?;
        if lineage::sha256(&package.descriptor_bytes()?) != evidence.target.descriptor_sha256 {
            return Err(invalid("active MOVE package descriptor changed"));
        }
        {
            let db = package.connection(true)?;
            package.verify(&db)?;
        }
        Ok(package)
    }

    fn build_move(
        &self,
        registry: &Registry<'_>,
        source: &ManagedProject<'_>,
        parent: &Rc<MoveParent>,
        intent: &MoveIntent,
    ) -> Result<ActivationReceipt> {
        if inventory(source, &self.owner)? != intent.captured {
            return Err(invalid(
                "MOVE source differs from its original recorded snapshot",
            ));
        }
        ensure_absent(&intent.stage)?;
        ensure_no_target_alias(&intent.final_root)?;
        ensure_absent(&intent.final_root)?;
        fs::create_dir(&intent.stage).code(PATH)?;
        let _stage = Pin::dir(&intent.stage, &self.owner)?;
        for name in ["data", "assets", "backups"] {
            fs::create_dir(intent.stage.join(name)).code(PATH)?;
        }
        let data = intent.stage.join("data");
        let _data = Pin::dir(&data, &self.owner)?;
        let assets = intent.stage.join("assets");
        let _assets = Pin::dir(&assets, &self.owner)?;
        let backups = intent.stage.join("backups");
        let _backups = Pin::dir(&backups, &self.owner)?;
        let pairs = backups.join("pre-migration");
        fs::create_dir(&pairs).code(PATH)?;
        let _pairs = Pin::dir(&pairs, &self.owner)?;
        create_file(&intent.stage.join(PROJECT_LOCK), b"")?;
        let stage_lock = Pin::lock(&intent.stage.join(PROJECT_LOCK), &self.owner)?;
        create_file(&intent.stage.join(DESCRIPTOR), &serialize(&intent.target)?)?;
        // A clean DELETE-mode DB under the source package lock is already
        // a consistent snapshot. Byte-copy keeps every SQLite page identical.
        copy_exclusive(
            source.database_path(),
            &data.join("project.sqlite3"),
            &self.owner,
        )?;
        let source_backups = source.root_path().join("backups");
        let _source_backups = Pin::dir(&source_backups, &self.owner)?;
        let source_pairs = source_backups.join("pre-migration");
        let _source_pairs = Pin::dir(&source_pairs, &self.owner)?;
        for pair in &intent.captured.pairs {
            let original = source_pairs.join(&pair.name);
            let _original = Pin::dir(&original, &self.owner)?;
            let dest = pairs.join(&pair.name);
            fs::create_dir(&dest).code(PATH)?;
            let _dest = Pin::dir(&dest, &self.owner)?;
            for name in ["database.sqlite", "manifest.json"] {
                copy_exclusive(&original.join(name), &dest.join(name), &self.owner)?;
            }
        }
        drop(stage_lock);
        let candidate = ManagedProject::open_in(
            registry,
            &intent.target,
            &intent.stage,
            Some(Rc::clone(parent)),
        )?;
        let target = inventory(&candidate, &self.owner)?;
        if target.database_sha256 != intent.captured.database_sha256
            || target.pairs != intent.captured.pairs
            || inventory(source, &self.owner)? != intent.captured
        {
            return Err(invalid(
                "MOVE staged bytes differ from the stable source snapshot",
            ));
        }
        let evidence = MoveEvidence {
            target,
            binding: Binding {
                descriptor: intent.target.clone(),
                root_path: intent.final_root.clone(),
                root: candidate.root.id,
                database: candidate.db.id,
                lock: candidate.lock.id,
                verified_schema_version: SCHEMA,
            },
        };
        registry.prepare_move(intent, &evidence)?;
        boundary("move-prepared");
        parent.pin().revalidate(true, &self.owner)?;
        source.revalidate()?;
        drop((candidate, _stage, _data, _assets, _backups, _pairs));
        ensure_no_target_alias(&intent.final_root)?;
        ensure_absent(&intent.final_root)?;
        native_files::publish(&intent.stage, &intent.final_root)?;
        boundary("move-published");
        self.activate_move(registry, source, parent, intent, &evidence)
    }

    fn verify_published_move<'a>(
        &self,
        registry: &'a Registry<'_>,
        source: &ManagedProject<'_>,
        parent: &Rc<MoveParent>,
        intent: &MoveIntent,
        evidence: &MoveEvidence,
    ) -> Result<ManagedProject<'a>> {
        ensure_absent(&intent.stage)?;
        if registry.binding(&intent.target.registration_id)? != intent.source
            || inventory(source, &self.owner)? != intent.captured
        {
            return Err(invalid("MOVE source differs from its stable snapshot"));
        }
        let candidate = ManagedProject::open_in(
            registry,
            &intent.target,
            &intent.final_root,
            Some(Rc::clone(parent)),
        )?;
        candidate.match_binding(&evidence.binding)?;
        check_candidate(&candidate, intent, evidence, &self.owner)?;
        Ok(candidate)
    }

    fn activate_move(
        &self,
        registry: &Registry<'_>,
        source: &ManagedProject<'_>,
        parent: &Rc<MoveParent>,
        intent: &MoveIntent,
        evidence: &MoveEvidence,
    ) -> Result<ActivationReceipt> {
        let mut candidate =
            self.verify_published_move(registry, source, parent, intent, evidence)?;
        registry.complete_move(intent, evidence)?;
        boundary("move-pointer");
        let found = registry.move_record(&intent.target.operation_id)?;
        if found.receipt.as_ref() != Some(&evidence.binding)
            || registry.binding(&intent.target.registration_id)? != evidence.binding
        {
            return Err(unknown("MOVE committed binding could not be confirmed"));
        }
        candidate.active_binding = Some(evidence.binding.clone());
        candidate.revalidate()?;
        candidate.match_binding(&evidence.binding)?;
        candidate.verify_descriptor()?;
        boundary("move-readback");
        Ok(ActivationReceipt::from(&intent.target))
    }
}

impl MoveParent {
    pub(super) fn pin(&self) -> &Pin {
        self.pins
            .last()
            .expect("MOVE parent retains its handle chain")
    }

    pub(super) fn path(&self) -> &Path {
        &self.location.path
    }
}

fn check_candidate(
    candidate: &ManagedProject<'_>,
    intent: &MoveIntent,
    evidence: &MoveEvidence,
    owner: &str,
) -> Result<()> {
    exact_inventory(
        candidate.root_path(),
        &[PROJECT_LOCK, "assets", "backups", "data", DESCRIPTOR],
    )?;
    if candidate.root.id != evidence.binding.root
        || candidate.db.id != evidence.binding.database
        || candidate.lock.id != evidence.binding.lock
        || evidence.binding.descriptor != intent.target
        || inventory(candidate, owner)? != evidence.target
    {
        return Err(invalid("MOVE candidate differs from verified evidence"));
    }
    Ok(())
}

pub(super) fn inventory(project: &ManagedProject<'_>, owner: &str) -> Result<Inventory> {
    {
        let database = project.connection(true)?;
        project.verify_at(&database, SCHEMA)?;
    }
    let asset_root = project.root_path().join("assets");
    let _assets = Pin::dir(&asset_root, owner)?;
    exact_inventory(&asset_root, &[])?;
    package_inventory(project, owner, CommandHistory::Empty)
}

pub(super) fn package_inventory(
    project: &ManagedProject<'_>,
    owner: &str,
    commands: CommandHistory,
) -> Result<Inventory> {
    let root = project.root_path();
    for entry in entries(root)? {
        match entry.as_str() {
            DESCRIPTOR | PROJECT_LOCK | "assets" | "backups" | "data" => (),
            "cache" | "exports" => {
                let _excluded = Pin::dir(&root.join(entry), owner)?;
            }
            _ => return Err(invalid("unknown persistent location in MOVE source")),
        }
    }
    exact_inventory(&root.join("data"), &["project.sqlite3"])?;
    project.verify_descriptor()?;
    {
        let db = project.connection(true)?;
        project.verify(&db)?;
        verify_no_external_loads(&db, project.context(), commands)?;
    }
    let backups = root.join("backups");
    let _backups = Pin::dir(&backups, owner)?;
    exact_inventory(&backups, &["pre-migration"])?;
    let pair_root = backups.join("pre-migration");
    let _pair_root = Pin::dir(&pair_root, owner)?;
    let mut pairs = Vec::new();
    for name in entries(&pair_root)? {
        let valid = name.strip_prefix("backup-").is_some_and(|suffix| {
            !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
        });
        if !valid {
            return Err(invalid("unrecognized persistent backup in MOVE"));
        }
        let directory = pair_root.join(&name);
        let _directory = Pin::dir(&directory, owner)?;
        exact_inventory(&directory, &["database.sqlite", "manifest.json"])?;
        let database = directory.join("database.sqlite");
        let manifest = directory.join("manifest.json");
        let _database = Pin::file(&database, owner)?;
        let _manifest = Pin::file(&manifest, owner)?;
        native_files::require_no_sidecars(&database)?;
        crate::paths::check_legacy_read_journal(&database)?;
        let db = crate::connect(&database, true)?;
        let version: i64 = db
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .code(SQL)?;
        db.close().map_err(|(_, error)| error).code(SQL)?;
        if !(1..=SCHEMA).contains(&version) {
            return Err(invalid("unknown MOVE backup database version"));
        }
        pairs.push(Pair {
            name,
            database_sha256: backup::verify_managed_pair(
                &database,
                &manifest,
                project.context(),
                version,
            )?,
            manifest_sha256: backup::digest_file(&manifest)?,
        });
    }
    if pairs.is_empty() {
        return Err(invalid(
            "MOVE source lost its published pre-migration backup",
        ));
    }
    project.revalidate()?;
    Ok(Inventory {
        database_sha256: backup::digest_file(project.database_path())?,
        descriptor_sha256: lineage::sha256(&project.descriptor_bytes()?),
        pairs,
    })
}

pub(super) fn verify_no_external_loads(
    db: &Connection,
    _context: &crate::MigrationContext,
    commands: CommandHistory,
) -> Result<()> {
    let (external, has_commands) = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM story_nodes WHERE cover_asset_id IS NOT NULL)
             OR EXISTS(SELECT 1 FROM revisions)
             OR EXISTS(SELECT 1 FROM save_checkpoints)
             OR EXISTS(SELECT 1 FROM content_blocks)
             OR EXISTS(SELECT 1 FROM story_nodes WHERE json(metadata_json)<>'{}')
             OR EXISTS(SELECT 1 FROM structure_templates WHERE json(settings_json)<>'{}')
             OR EXISTS(SELECT 1 FROM structure_levels
                        WHERE json(settings_json)<>'{}' OR json(editor_template_json)<>'{}'
                           OR json(allowed_block_types_json)<>'[]' OR json(default_block_types_json)<>'[]'
                           OR json(allowed_editor_modes_json)<>'[]')
             OR EXISTS(SELECT 1 FROM content_variants WHERE json(settings_json)<>'{}')
             OR EXISTS(SELECT 1 FROM content_block_types WHERE schema_json IS NOT NULL)
             OR EXISTS(SELECT 1 FROM documents WHERE json(settings_json)<>'{}')
             OR EXISTS(SELECT 1 FROM content_variant_items WHERE json(display_settings_json)<>'{}')
             OR EXISTS(SELECT 1 FROM content_block_relations WHERE json(metadata_json)<>'{}')
             OR EXISTS(SELECT 1 FROM document_node_links WHERE json(metadata_json)<>'{}')
             OR EXISTS(SELECT 1 FROM document_sections WHERE json(metadata_json)<>'{}')
             OR EXISTS(SELECT 1 FROM document_items WHERE json(display_settings_json)<>'{}'),
             EXISTS(SELECT 1 FROM command_receipts) OR EXISTS(SELECT 1 FROM edit_sessions)
             OR EXISTS(SELECT 1 FROM edit_operations)",
            [],
            |row| Ok((row.get::<_, bool>(0)?, row.get::<_, bool>(1)?)),
        )
        .code(SQL)?;
    if external {
        return Err(invalid(
            "package cannot prove absence of external references in these business payloads",
        ));
    }
    if !has_commands {
        return Ok(());
    }
    match commands {
        CommandHistory::Empty => Err(invalid(
            "package cannot prove absence of external references in command history",
        )),
        #[cfg(all(test, feature = "command-preview"))]
        CommandHistory::InlineDocumentRenames => {
            command::verify_inline_rename_history(db, _context)
        }
    }
}

pub(super) fn ensure_no_target_alias(path: &Path) -> Result<()> {
    let (Some(parent), Some(name)) = (
        path.parent(),
        path.file_name().and_then(|name| name.to_str()),
    ) else {
        return Err(invalid("MOVE target has no ordinary name"));
    };
    for entry in fs::read_dir(parent).code(PATH)? {
        let entry = entry.code(PATH)?.file_name();
        if entry.to_str().is_some_and(|entry| {
            entry
                .trim_end_matches(['.', ' '])
                .eq_ignore_ascii_case(name)
        }) {
            return Err(invalid(
                "MOVE target collides with an existing Windows name",
            ));
        }
    }
    Ok(())
}

pub(super) fn entries(path: &Path) -> Result<Vec<String>> {
    let mut result = Vec::new();
    for entry in fs::read_dir(path).code(PATH)? {
        let name = entry
            .code(PATH)?
            .file_name()
            .into_string()
            .map_err(|_| invalid("non-Unicode MOVE inventory name"))?;
        result.push(name);
    }
    result.sort_unstable();
    Ok(result)
}

pub(super) fn exact_inventory(path: &Path, expected: &[&str]) -> Result<()> {
    if entries(path)? != expected {
        return Err(invalid(format!(
            "unexpected inventory at {}",
            path.display()
        )));
    }
    Ok(())
}

pub(super) fn seal_db(project: &ManagedProject<'_>, owner: &str) -> Result<Pin> {
    let db = Pin::offline_file(project.database_path(), owner)?;
    if db.id != project.db.id {
        return Err(invalid(
            "MOVE source database identity changed before sealing",
        ));
    }
    Ok(db)
}

pub(super) fn copy_exclusive(source: &Path, destination: &Path, owner: &str) -> Result<()> {
    let stable_source = Pin::offline_file(source, owner)?;
    let mut original = stable_source.offline_reader()?;
    let mut target = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .code(PATH)?;
    io::copy(&mut original, &mut target).code(PATH)?;
    target.sync_all().code(PATH)
}
