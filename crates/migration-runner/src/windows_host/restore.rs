//! Trusted package capture, offline publication, and independent activation.
use std::rc::Rc;

use rusqlite::{Connection, OptionalExtension, params};

use super::native_files::{self, require_no_sidecars};
use super::project::ManagedProject;
use super::relocate::{
    Inventory, Location, MoveParent, Pair, copy_exclusive, ensure_no_target_alias, exact_inventory,
    overlaps, package_inventory, seal_db, verify_no_external_loads, version,
};
use super::*;
use crate::{backup, lineage};

pub(super) const CAPTURES: &str = "
CREATE TABLE capture_records (
    capture_id TEXT PRIMARY KEY,
    registration_id TEXT NOT NULL REFERENCES active_binding(registration_id),
    intent BLOB NOT NULL,
    proof BLOB,
    committed INTEGER NOT NULL CHECK(committed IN (0,1)),
    CHECK(committed=0 OR proof IS NOT NULL)
) STRICT;";
pub(super) const OFFLINE: &str = "
CREATE TABLE offline_restores (
    operation_id TEXT PRIMARY KEY,
    activation_id TEXT NOT NULL UNIQUE,
    registration_id TEXT NOT NULL REFERENCES active_binding(registration_id),
    capture_id TEXT NOT NULL REFERENCES capture_records(capture_id),
    target_generation INTEGER NOT NULL CHECK(target_generation>1),
    final_root TEXT NOT NULL UNIQUE COLLATE NOCASE,
    intent BLOB NOT NULL,
    proof BLOB,
    ready INTEGER NOT NULL CHECK(ready IN (0,1)),
    CHECK(ready=0 OR proof IS NOT NULL),
    UNIQUE(registration_id,target_generation)
) STRICT;";
pub(super) const ACTIVATIONS: &str = "
CREATE TABLE restore_activations (
    operation_id TEXT PRIMARY KEY REFERENCES offline_restores(activation_id),
    offline_id TEXT NOT NULL UNIQUE REFERENCES offline_restores(operation_id),
    registration_id TEXT NOT NULL REFERENCES active_binding(registration_id),
    receipt BLOB
) STRICT;";

const CAPTURE_DB: &str = "database.sqlite";
const PAIR_MANIFEST: &str = "manifest.json";
const ASSETS: &str = "assets.json";
const EXTERNAL: &str = "external.json";
const CAPTURE_MANIFEST: &str = "capture.json";
const CAPTURE_METADATA_LIMIT: usize = 4_194_304;
const EMPTY_ASSETS: &[u8] = br#"{"kind":"managed-assets","files":[]}"#;
const EMPTY_EXTERNAL: &[u8] = br#"{"kind":"persistent-external-payloads","files":[]}"#;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Capture {
    id: String,
    source: Binding,
    source_inventory: Inventory,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    assets: Option<assets::AssetManifest>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileProof {
    relative: String,
    identity: FileId,
    bytes: u64,
    sha256: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ArchiveManifest {
    format: u32,
    capture: Capture,
    files: Vec<FileProof>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ArchiveProof {
    root: FileId,
    manifest: FileProof,
    contents: ArchiveManifest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaptureReceipt {
    pub capture_id: String,
    pub registration_id: String,
    pub captured_generation: i64,
}

impl From<&Capture> for CaptureReceipt {
    fn from(value: &Capture) -> Self {
        Self {
            capture_id: value.id.clone(),
            registration_id: value.source.descriptor.registration_id.clone(),
            captured_generation: value.source.descriptor.generation,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OfflineIntent {
    operation: String,
    old: Binding,
    capture: Capture,
    archive: ArchiveProof,
    target: Descriptor,
    parent: Location,
    stage: PathBuf,
    destination: PathBuf,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CandidateProof {
    binding: Binding,
    inventory: Inventory,
    files: Vec<FileProof>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OfflineRestoreReceipt {
    pub operation_id: String,
    pub activation_operation_id: String,
    pub capture_id: String,
    pub captured_generation: i64,
    pub expected_active_generation: i64,
    pub target_generation: i64,
    pub registration_id: String,
    pub final_root: PathBuf,
}

impl From<&OfflineIntent> for OfflineRestoreReceipt {
    fn from(intent: &OfflineIntent) -> Self {
        Self {
            operation_id: intent.operation.clone(),
            activation_operation_id: intent.target.operation_id.clone(),
            capture_id: intent.capture.id.clone(),
            captured_generation: intent.capture.source.descriptor.generation,
            expected_active_generation: intent.old.descriptor.generation,
            target_generation: intent.target.generation,
            registration_id: intent.target.registration_id.clone(),
            final_root: intent.destination.clone(),
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum OfflineRecovery {
    Paused,
    PublishedAwaitingRecord,
    Ready(Box<OfflineRestoreReceipt>),
}

struct CaptureRecord {
    capture: Capture,
    proof: Option<ArchiveProof>,
    committed: bool,
}

struct OfflineRecord {
    intent: OfflineIntent,
    proof: Option<CandidateProof>,
    ready: bool,
}

fn restore_tables(db: &Connection) -> Result<bool> {
    Ok(version(db)? >= 3)
}

pub(super) fn check_restore_conflict(db: &Connection, operation: &str, path: &Path) -> Result<()> {
    if !restore_tables(db)? {
        return Ok(());
    }
    if db
        .prepare("SELECT 1 FROM capture_records WHERE capture_id=?1")
        .code(SQL)?
        .exists([operation])
        .code(SQL)?
    {
        return Err(invalid("operation ID belongs to a capture"));
    }
    let mut query = db
        .prepare("SELECT intent FROM offline_restores")
        .code(SQL)?;
    for raw in query
        .query_map([], |row| row.get::<_, Vec<u8>>(0))
        .code(SQL)?
    {
        let intent: OfflineIntent = parse(&raw.code(SQL)?)?;
        if operation == intent.operation
            || operation == intent.target.operation_id
            || overlaps(path, &intent.destination)
            || overlaps(path, &intent.stage)
        {
            return Err(invalid(
                "operation or path belongs to an offline restore record",
            ));
        }
    }
    Ok(())
}

impl Registry<'_> {
    pub(super) fn has_pending_restore(&self, registration: &str) -> Result<bool> {
        if !restore_tables(&self.db)? {
            return Ok(false);
        }
        self.db.prepare(
            "SELECT 1 FROM offline_restores WHERE registration_id=?1 AND ready=0
             UNION ALL SELECT 1 FROM restore_activations WHERE registration_id=?1 AND receipt IS NULL",
        ).code(SQL)?.exists([registration]).code(SQL)
    }

    pub(super) fn max_restore_generation(&self, registration: &str) -> Result<i64> {
        if !restore_tables(&self.db)? {
            return Ok(1);
        }
        let highest: Option<i64> = self
            .db
            .query_row(
                "SELECT max(target_generation) FROM offline_restores WHERE registration_id=?1",
                [registration],
                |row| row.get(0),
            )
            .code(SQL)?;
        Ok(highest.unwrap_or(1))
    }

    fn archive_base(&self) -> PathBuf {
        self.host.root.join("projects")
    }

    fn archive_paths(&self, id: &str) -> Result<(PathBuf, PathBuf)> {
        validate_uuid(id)?;
        self.directory.revalidate(true, &self.host.owner)?;
        let base = self.archive_base();
        Ok((
            base.join(format!(".capture-stage-{id}")),
            base.join(format!("capture-{id}")),
        ))
    }

    fn capture_record(&self, id: &str) -> Result<CaptureRecord> {
        self.revalidate()?;
        if !restore_tables(&self.db)? {
            return Err(invalid("capture was never registered"));
        }
        let (registration, raw, proof, committed) = self.db.query_row(
            "SELECT registration_id,intent,proof,committed FROM capture_records WHERE capture_id=?1",
            [id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?,
                row.get::<_, Option<Vec<u8>>>(2)?, row.get::<_, bool>(3)?)),
        ).optional().code(SQL)?.ok_or_else(|| invalid("capture was never registered"))?;
        let capture: Capture = parse(&raw)?;
        let proof: Option<ArchiveProof> = proof.as_deref().map(parse).transpose()?;
        self.host.validate_descriptor(&capture.source.descriptor)?;
        if capture.id != id
            || registration != capture.source.descriptor.registration_id
            || !self
                .host
                .release
                .allows(capture.source.verified_schema_version)
            || (capture.assets.is_some()
                != (capture.source.verified_schema_version == lineage::D09_SCHEMA))
            || (committed && proof.is_none())
            || proof
                .as_ref()
                .is_some_and(|proof| proof.contents.capture != capture)
        {
            return Err(invalid("capture and registered proof disagree"));
        }
        Ok(CaptureRecord {
            capture,
            proof,
            committed,
        })
    }

    fn offline_record(&self, operation: &str) -> Result<OfflineRecord> {
        self.revalidate()?;
        if !restore_tables(&self.db)? {
            return Err(invalid("offline restore ID is unknown"));
        }
        let (activation, registration, capture, generation, root, raw, proof, ready) = self.db.query_row(
            "SELECT activation_id,registration_id,capture_id,target_generation,final_root,intent,proof,ready
             FROM offline_restores WHERE operation_id=?1",
            [operation],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?, row.get::<_, String>(4)?, row.get::<_, Vec<u8>>(5)?,
                row.get::<_, Option<Vec<u8>>>(6)?, row.get::<_, bool>(7)?)),
        ).optional().code(SQL)?.ok_or_else(|| invalid("offline restore ID is unknown"))?;
        let intent: OfflineIntent = parse(&raw)?;
        intent.validate(self.host, operation)?;
        let proof: Option<CandidateProof> = proof.as_deref().map(parse).transpose()?;
        if activation != intent.target.operation_id
            || registration != intent.target.registration_id
            || capture != intent.capture.id
            || generation != intent.target.generation
            || Some(root.as_str()) != intent.destination.to_str()
            || (ready && proof.is_none())
            || proof.as_ref().is_some_and(|proof| {
                proof.binding.descriptor != intent.target
                    || proof.binding.root_path != intent.destination
                    || proof.binding.verified_schema_version
                        != intent.capture.source.verified_schema_version
                    || proof.inventory.database_sha256
                        != intent.capture.source_inventory.database_sha256
                    || proof.inventory.pairs != intent.capture.source_inventory.pairs
            })
        {
            return Err(invalid("offline restore and registered proof disagree"));
        }
        Ok(OfflineRecord {
            intent,
            proof,
            ready,
        })
    }
}

impl OfflineIntent {
    fn require_current_binding(&self, current: &Binding) -> Result<()> {
        if current != &self.old {
            return Err(invalid(
                "expected active generation changed after offline restore",
            ));
        }
        Ok(())
    }

    fn validate(&self, host: &WindowsProjectHost, operation: &str) -> Result<()> {
        validate_uuid(operation)?;
        validate_uuid(&self.capture.id)?;
        host.validate_descriptor(&self.old.descriptor)?;
        host.validate_descriptor(&self.capture.source.descriptor)?;
        host.validate_descriptor(&self.target)?;
        let new = &self.target;
        let old = &self.old.descriptor;
        let archived = &self.capture.source.descriptor;
        let name = self
            .destination
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| invalid("offline restore target has no ordinary name"))?;
        validate_name(name)?;
        if self.operation != operation
            || new.operation_id == operation
            || !same_project(new, old)
            || !same_project(new, archived)
            || self.archive.contents.capture != self.capture
            || !host
                .release
                .allows(self.capture.source.verified_schema_version)
            || self.old.verified_schema_version != self.capture.source.verified_schema_version
            || new.generation <= old.generation
            || archived.generation > old.generation
            || self.destination != self.parent.path.join(name)
            || self.stage != self.parent.path.join(format!(".restore-{operation}"))
            || overlaps(&self.destination, &self.old.root_path)
            || overlaps(&self.stage, &self.old.root_path)
        {
            return Err(invalid("offline restore identities or paths differ"));
        }
        Ok(())
    }
}

fn same_project(a: &Descriptor, b: &Descriptor) -> bool {
    a.registration_id == b.registration_id
        && a.project_id == b.project_id
        && a.application_id == b.application_id
        && a.environment_id == b.environment_id
}

impl WindowsProjectHost {
    /// Creates a trusted schema-4 archive from one sealed healthy generation.
    pub fn capture_project(
        &self,
        capture_id: &str,
        registration_id: &str,
        generation: i64,
    ) -> Result<CaptureReceipt> {
        validate_uuid(capture_id)?;
        let registry = Registry::open(self)?;
        let binding = registry.binding_at(registration_id, generation)?;
        let source = self.verified_bound(&registry, &binding)?;
        let genesis = self.require_new_origin(&registry, &binding)?;
        let _sealed = seal_db(&source, &self.owner)?;
        let handles = seal_package_assets(&source, binding.verified_schema_version, &self.owner)?;
        let source_inventory = package_inventory(&source, &self.owner, self.capture_commands)?;
        let original = Pair {
            name: genesis.initial_pair_directory,
            database_sha256: genesis.initial_pair_db_sha256,
            manifest_sha256: genesis.initial_pair_manifest_sha256,
        };
        if !source_inventory.pairs.contains(&original)
            || (generation > 1
                && !self
                    .binding_pairs(&registry, &binding)?
                    .iter()
                    .all(|pair| source_inventory.pairs.contains(pair)))
        {
            return Err(invalid("capture requires the verified protection pairs"));
        }
        let (stage, final_root) = registry.archive_paths(capture_id)?;
        registry.check_move_destination(capture_id, &final_root)?;
        ensure_absent(&stage)?;
        ensure_absent(&final_root)?;
        registry.upgrade_for_restore()?;
        let capture = Capture {
            id: capture_id.into(),
            source: binding,
            source_inventory,
            assets: handles.manifest.clone(),
        };
        let tx = registry.transaction()?;
        tx.execute(
            "INSERT INTO capture_records VALUES (?1,?2,?3,NULL,0)",
            params![capture.id, registration_id, serialize(&capture)?],
        )
        .code(SQL)?;
        registry.commit(tx)?;
        if registry.capture_record(capture_id)?.capture != capture {
            return Err(unknown("capture intent could not be read back"));
        }
        boundary("capture-intent");
        fs::create_dir(&stage).code(PATH)?;
        let root = Pin::dir(&stage, &self.owner)?;
        if let Some(manifest) = &capture.assets {
            write_capture_metadata(&stage.join(ASSETS), manifest)?;
            fs::create_dir(stage.join("assets")).code(PATH)?;
            handles.copy_to(&stage, &self.owner)?;
        } else {
            create_file(&stage.join(ASSETS), EMPTY_ASSETS)?;
        }
        create_file(&stage.join(EXTERNAL), EMPTY_EXTERNAL)?;
        copy_exclusive(source.database_path(), &stage.join(CAPTURE_DB), &self.owner)?;
        backup::seal_captured_pair(
            &stage.join(CAPTURE_DB),
            &stage.join(PAIR_MANIFEST),
            source.context(),
            capture.source.verified_schema_version,
        )?;
        copy_pairs(
            source.root_path(),
            &stage,
            &capture.source_inventory.pairs,
            &self.owner,
        )?;
        if package_inventory(&source, &self.owner, self.capture_commands)?
            != capture.source_inventory
            || seal_package_assets(&source, capture.source.verified_schema_version, &self.owner)?
                .manifest
                != capture.assets
        {
            return Err(invalid("capture source changed during the sealed window"));
        }
        let mut pins = Vec::new();
        let contents = self.measure_archive(&stage, &capture, &mut pins)?;
        write_capture_metadata(&stage.join(CAPTURE_MANIFEST), &contents)?;
        let proof = ArchiveProof {
            root: root.id,
            manifest: file_proof(
                &stage.join(CAPTURE_MANIFEST),
                CAPTURE_MANIFEST.into(),
                &self.owner,
                &mut pins,
            )?,
            contents,
        };
        let tx = registry.transaction()?;
        update_one(
            &tx,
            "UPDATE capture_records SET proof=?1 WHERE capture_id=?2 AND intent=?3
             AND committed=0 AND proof IS NULL",
            params![serialize(&proof)?, capture_id, serialize(&capture)?],
        )?;
        registry.commit(tx)?;
        if registry.capture_record(capture_id)?.proof.as_ref() != Some(&proof) {
            return Err(unknown("prepared capture proof could not be read back"));
        }
        boundary("capture-prepared");
        drop((pins, root));
        native_files::publish(&stage, &final_root)?;
        boundary("capture-published");
        self.confirm_capture(&registry, &capture, &proof, &final_root)?;
        Ok(CaptureReceipt::from(&capture))
    }

    /// Reads a committed capture. Explicit resume may confirm a published and
    /// durably prepared archive without reopening its earlier active package.
    pub fn recover_capture(
        &self,
        capture_id: &str,
        resume_published: bool,
    ) -> Result<CaptureReceipt> {
        let registry = Registry::open(self)?;
        let (stage, final_root) = registry.archive_paths(capture_id)?;
        let record = registry.capture_record(capture_id)?;
        self.check_capture_lineage(&registry, &record.capture)?;
        let proof = record
            .proof
            .as_ref()
            .ok_or_else(|| invalid("capture is paused without archive proof"))?;
        ensure_absent(&stage)?;
        if record.committed {
            let _pins = self.verify_archive(&final_root, &record.capture, proof)?;
        } else {
            if !resume_published {
                return Err(invalid("archive awaits explicit capture readback"));
            }
            self.confirm_capture(&registry, &record.capture, proof, &final_root)?;
        }
        Ok(CaptureReceipt::from(&record.capture))
    }

    fn confirm_capture(
        &self,
        registry: &Registry<'_>,
        capture: &Capture,
        proof: &ArchiveProof,
        final_root: &Path,
    ) -> Result<()> {
        let _pins = self.verify_archive(final_root, capture, proof)?;
        let tx = registry.transaction()?;
        update_one(
            &tx,
            "UPDATE capture_records SET committed=1 WHERE capture_id=?1 AND intent=?2
             AND proof=?3 AND committed=0",
            params![capture.id, serialize(capture)?, serialize(proof)?],
        )?;
        registry.commit(tx)?;
        if !registry.capture_record(&capture.id)?.committed {
            return Err(unknown("archive trust transaction could not be confirmed"));
        }
        Ok(())
    }

    fn check_capture_lineage(&self, registry: &Registry<'_>, capture: &Capture) -> Result<()> {
        let current = registry.binding(&capture.source.descriptor.registration_id)?;
        if !registry.confirms_ancestor(&current, &capture.source)? {
            return Err(invalid(
                "captured generation is outside the current registration history",
            ));
        }
        let _origin = self.require_new_origin(registry, &capture.source)?;
        Ok(())
    }

    fn verify_archive(
        &self,
        root: &Path,
        capture: &Capture,
        proof: &ArchiveProof,
    ) -> Result<Vec<Pin>> {
        let root_pin = Pin::dir(root, &self.owner)?;
        if root_pin.id != proof.root {
            return Err(invalid("capture archive root identity changed"));
        }
        if capture.assets.is_some() {
            exact_inventory(
                root,
                &[
                    "assets",
                    ASSETS,
                    "backups",
                    CAPTURE_MANIFEST,
                    CAPTURE_DB,
                    EXTERNAL,
                    PAIR_MANIFEST,
                ],
            )?;
        } else {
            exact_inventory(
                root,
                &[
                    ASSETS,
                    "backups",
                    CAPTURE_MANIFEST,
                    CAPTURE_DB,
                    EXTERNAL,
                    PAIR_MANIFEST,
                ],
            )?;
        }
        let mut pins = vec![root_pin];
        let manifest = file_proof(
            &root.join(CAPTURE_MANIFEST),
            CAPTURE_MANIFEST.into(),
            &self.owner,
            &mut pins,
        )?;
        let contents: ArchiveManifest = parse(&read_regular(
            &root.join(CAPTURE_MANIFEST),
            &self.owner,
            CAPTURE_METADATA_LIMIT as u64,
        )?)?;
        if manifest != proof.manifest
            || contents != proof.contents
            || self.measure_archive(root, capture, &mut pins)? != contents
        {
            return Err(invalid(
                "registered capture archive contents or identities changed",
            ));
        }
        Ok(pins)
    }

    fn measure_archive(
        &self,
        root: &Path,
        capture: &Capture,
        pins: &mut Vec<Pin>,
    ) -> Result<ArchiveManifest> {
        let mut files = Vec::new();
        let asset_manifest = capture.assets.as_ref().map(serialize).transpose()?;
        for (leaf, expected) in [
            (ASSETS, asset_manifest.as_deref().unwrap_or(EMPTY_ASSETS)),
            (EXTERNAL, EMPTY_EXTERNAL),
        ] {
            let path = root.join(leaf);
            files.push(file_proof(&path, leaf.into(), &self.owner, pins)?);
            if read_regular(&path, &self.owner, CAPTURE_METADATA_LIMIT as u64)? != expected {
                return Err(invalid(
                    "archive asset or external payload manifest differs from trusted evidence",
                ));
            }
        }
        for leaf in [CAPTURE_DB, PAIR_MANIFEST] {
            files.push(file_proof(
                &root.join(leaf),
                leaf.into(),
                &self.owner,
                pins,
            )?);
        }
        let db_path = root.join(CAPTURE_DB);
        require_no_sidecars(&db_path)?;
        crate::paths::check_legacy_read_journal(&db_path)?;
        let context = self.project_context(&capture.source.descriptor, root);
        let schema = capture.source.verified_schema_version;
        let hash =
            backup::verify_captured_pair(&db_path, &root.join(PAIR_MANIFEST), &context, schema)?;
        let db = crate::connect(&db_path, true)?;
        verify_no_external_loads(&db, &context, self.capture_commands)?;
        if capture.assets.is_some() {
            let assets = assets::seal(
                &db,
                schema,
                root,
                &self.owner,
                &capture.source.descriptor.project_id,
            )?;
            assets.compare_rows(capture.assets.as_ref())?;
            record_asset_files(assets, pins, &mut files);
        }
        db.close().map_err(|(_, err)| err).code(SQL)?;
        if hash != capture.source_inventory.database_sha256 {
            return Err(invalid(
                "archive database differs from the captured generation",
            ));
        }
        measure_protection_pairs(
            root,
            &capture.source_inventory.pairs,
            &self.owner,
            pins,
            &mut files,
        )?;
        Ok(ArchiveManifest {
            format: if capture.assets.is_some() { 2 } else { 1 },
            capture: capture.clone(),
            files,
        })
    }
}

fn write_capture_metadata(path: &Path, metadata: &impl Serialize) -> Result<()> {
    let bytes = serialize(metadata)?;
    if bytes.len() > CAPTURE_METADATA_LIMIT {
        return Err(invalid(
            "capture metadata exceeds its verified readback limit",
        ));
    }
    create_file(path, &bytes)
}

fn file_proof(
    path: &Path,
    relative: String,
    owner: &str,
    pins: &mut Vec<Pin>,
) -> Result<FileProof> {
    let pin = Pin::offline_file(path, owner)?;
    let bytes = pin.offline_reader()?.metadata().code(PATH)?.len();
    let digest = backup::digest_file(path)?;
    let identity = pin.id;
    pins.push(pin);
    Ok(FileProof {
        relative,
        identity,
        bytes,
        sha256: digest,
    })
}

fn protection_path(root: &Path, owner: &str, pins: &mut Vec<Pin>) -> Result<PathBuf> {
    let backups = root.join("backups");
    pins.push(Pin::dir(&backups, owner)?);
    exact_inventory(&backups, &["pre-migration"])?;
    let folder = backups.join("pre-migration");
    pins.push(Pin::dir(&folder, owner)?);
    Ok(folder)
}

fn pair_name(name: &str) -> Result<&str> {
    if !name.strip_prefix("backup-").is_some_and(|suffix| {
        !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
    }) {
        return Err(invalid("invalid protection pair name"));
    }
    Ok(name)
}

fn measure_protection_pairs(
    root: &Path,
    pairs: &[Pair],
    owner: &str,
    pins: &mut Vec<Pin>,
    files: &mut Vec<FileProof>,
) -> Result<()> {
    let folder = protection_path(root, owner, pins)?;
    let names = pairs
        .iter()
        .map(|pair| pair_name(&pair.name))
        .collect::<Result<Vec<_>>>()?;
    exact_inventory(&folder, &names)?;
    for pair in pairs {
        let directory = folder.join(&pair.name);
        pins.push(Pin::dir(&directory, owner)?);
        exact_inventory(&directory, &[CAPTURE_DB, PAIR_MANIFEST])?;
        for (leaf, expected) in [
            (CAPTURE_DB, &pair.database_sha256),
            (PAIR_MANIFEST, &pair.manifest_sha256),
        ] {
            let proof = file_proof(
                &directory.join(leaf),
                format!("backups/pre-migration/{}/{leaf}", pair.name),
                owner,
                pins,
            )?;
            if &proof.sha256 != expected {
                return Err(invalid(
                    "capture protection pair differs from its trusted digest",
                ));
            }
            files.push(proof);
        }
    }
    Ok(())
}

fn copy_pairs(source: &Path, target: &Path, pairs: &[Pair], owner: &str) -> Result<()> {
    let mut source_pins = Vec::new();
    let source = protection_path(source, owner, &mut source_pins)?;
    let root = target.join("backups");
    fs::create_dir(&root).code(PATH)?;
    let _root = Pin::dir(&root, owner)?;
    let parent = root.join("pre-migration");
    fs::create_dir(&parent).code(PATH)?;
    let _parent = Pin::dir(&parent, owner)?;
    for pair in pairs {
        let name = pair_name(&pair.name)?;
        let original = source.join(name);
        let _original = Pin::dir(&original, owner)?;
        let target = parent.join(name);
        fs::create_dir(&target).code(PATH)?;
        let _target = Pin::dir(&target, owner)?;
        for leaf in [CAPTURE_DB, PAIR_MANIFEST] {
            copy_exclusive(&original.join(leaf), &target.join(leaf), owner)?;
        }
    }
    Ok(())
}

fn update_one(db: &Connection, sql: &str, bindings: impl rusqlite::Params) -> Result<()> {
    if db.execute(sql, bindings).code(SQL)? != 1 {
        return Err(invalid("restore record or binding changed before commit"));
    }
    Ok(())
}

impl WindowsProjectHost {
    /// Publishes an offline candidate without switching the activation pointer.
    pub fn restore_offline(
        &self,
        operation: &str,
        registration: &str,
        capture_id: &str,
        expected_generation: i64,
        selected_parent: &Path,
        directory_name: &str,
    ) -> Result<OfflineRestoreReceipt> {
        validate_uuid(operation)?;
        validate_uuid(capture_id)?;
        validate_name(directory_name)?;
        let registry = Registry::open(self)?;
        let old = registry.binding_at(registration, expected_generation)?;
        if registry.has_pending_lifecycle(registration)? {
            return Err(invalid(
                "registration already has a pending lifecycle operation",
            ));
        }
        let captured = registry.capture_record(capture_id)?;
        if !captured.committed
            || !same_project(&old.descriptor, &captured.capture.source.descriptor)
        {
            return Err(invalid("capture was not committed for this registration"));
        }
        let archive = captured
            .proof
            .ok_or_else(|| invalid("capture proof is missing"))?;
        let activation = new_operation_id()?;
        let parent = MoveParent::select_excluding(self, selected_parent, Some(&old.root_path))?;
        let stage = parent.path().join(format!(".restore-{operation}"));
        let destination = parent.path().join(directory_name);
        let intent = OfflineIntent {
            operation: operation.into(),
            target: Descriptor {
                operation_id: activation,
                generation: registry.next_move_generation(&old)?,
                ..old.descriptor.clone()
            },
            old,
            capture: captured.capture,
            archive,
            parent: parent.location.clone(),
            stage,
            destination,
        };
        intent.validate(self, operation)?;
        self.check_capture_lineage(&registry, &intent.capture)?;
        let _capture_pins = self.require_archive_for_intent(&registry, &intent)?;
        registry.check_move_destination(operation, &intent.destination)?;
        registry.check_move_destination(&intent.target.operation_id, &intent.destination)?;
        ensure_no_target_alias(&intent.destination)?;
        ensure_absent(&intent.destination)?;
        ensure_absent(&intent.stage)?;
        let tx = registry.transaction()?;
        tx.execute(
            "INSERT INTO offline_restores VALUES (?1,?2,?3,?4,?5,?6,?7,NULL,0)",
            params![
                intent.operation,
                intent.target.operation_id,
                registration,
                capture_id,
                intent.target.generation,
                intent.destination.to_str(),
                serialize(&intent)?
            ],
        )
        .code(SQL)?;
        registry.commit(tx)?;
        if registry.offline_record(operation)?.intent != intent {
            return Err(unknown("offline restore intent could not be confirmed"));
        }
        boundary("restore-intent");
        self.build_offline(&registry, &parent, &intent)
    }

    /// Explicit resume can finish offline publication or register a matching
    /// published candidate. This API never starts or resumes activation.
    pub fn recover_offline_restore(
        &self,
        operation: &str,
        resume: bool,
    ) -> Result<OfflineRecovery> {
        validate_uuid(operation)?;
        let registry = Registry::open(self)?;
        let record = registry.offline_record(operation)?;
        let intent = &record.intent;
        if let Some((_, Some(receipt))) = registry.activation(&intent.target.operation_id)? {
            if record.proof.as_ref().map(|proof| &proof.binding) != Some(&receipt) {
                return Err(invalid(
                    "offline receipt is outside the current activation history",
                ));
            }
            self.check_activation_history(&registry, &receipt)?;
            return Ok(OfflineRecovery::Ready(Box::new(
                OfflineRestoreReceipt::from(intent),
            )));
        }
        let parent = MoveParent::reopen(self, &intent.parent)?;
        let staged = !absent(&intent.stage)?;
        let published = !absent(&intent.destination)?;
        if staged && published {
            return Err(invalid("offline restore has two competing candidates"));
        }
        let _capture_pins = self.require_archive_for_intent(&registry, intent)?;
        if !published {
            if record.ready {
                return Err(invalid("confirmed offline candidate is missing"));
            }
            if resume
                && !staged
                && record.proof.is_none()
                && registry.binding(&intent.target.registration_id)? == intent.old
            {
                return self
                    .build_offline(&registry, &parent, intent)
                    .map(|receipt| OfflineRecovery::Ready(Box::new(receipt)));
            }
            return Ok(OfflineRecovery::Paused);
        }
        let proof = record
            .proof
            .as_ref()
            .ok_or_else(|| invalid("published restore has no trusted candidate proof"))?;
        let (_package, _pins) = self.verify_offline_candidate(&registry, &parent, intent, proof)?;
        if record.ready {
            intent.require_current_binding(&registry.binding(&intent.target.registration_id)?)?;
            return Ok(OfflineRecovery::Ready(Box::new(
                OfflineRestoreReceipt::from(intent),
            )));
        }
        if !resume {
            return Ok(OfflineRecovery::PublishedAwaitingRecord);
        }
        self.confirm_offline(&registry, intent, proof)
            .map(|receipt| OfflineRecovery::Ready(Box::new(receipt)))
    }

    /// Explicit user-confirmed activation of a verified offline receipt.
    pub fn activate_restored_project(
        &self,
        receipt: &OfflineRestoreReceipt,
        expected_generation: i64,
    ) -> Result<ActivationReceipt> {
        validate_uuid(&receipt.operation_id)?;
        validate_uuid(&receipt.activation_operation_id)?;
        let registry = Registry::open(self)?;
        let record = registry.offline_record(&receipt.operation_id)?;
        let intent = &record.intent;
        let proof = record
            .proof
            .as_ref()
            .ok_or_else(|| invalid("offline proof is missing"))?;
        if !record.ready
            || &OfflineRestoreReceipt::from(intent) != receipt
            || expected_generation != intent.old.descriptor.generation
        {
            return Err(invalid(
                "activation does not match the confirmed offline receipt and requested generation",
            ));
        }
        let current = registry.binding(&intent.target.registration_id)?;
        match registry.activation(&intent.target.operation_id)? {
            Some((id, Some(committed))) => {
                if id != intent.operation || committed != proof.binding {
                    return Err(invalid(
                        "restore activation receipt contradicts the active chain",
                    ));
                }
                return self.check_activation_history(&registry, &committed);
            }
            Some((id, None)) if id != intent.operation => {
                return Err(invalid(
                    "pending activation belongs to another offline result",
                ));
            }
            _ => (),
        }
        intent.require_current_binding(&current)?;
        let _archive = self.require_archive_for_intent(&registry, intent)?;
        let parent = MoveParent::reopen(self, &intent.parent)?;
        let (mut candidate, _files) =
            self.verify_offline_candidate(&registry, &parent, intent, proof)?;
        let existing = registry.activation(&intent.target.operation_id)?;
        if existing.is_none() {
            if registry.has_pending_lifecycle(&intent.target.registration_id)? {
                return Err(invalid("another lifecycle operation is pending"));
            }
            let tx = registry.transaction()?;
            tx.execute(
                "INSERT INTO restore_activations VALUES (?1,?2,?3,NULL)",
                params![
                    intent.target.operation_id,
                    intent.operation,
                    intent.target.registration_id
                ],
            )
            .code(SQL)?;
            registry.commit(tx)?;
            if registry.activation(&intent.target.operation_id)?
                != Some((intent.operation.clone(), None))
            {
                return Err(unknown("activation confirmation could not be read back"));
            }
            boundary("restore-activation-intent");
        }
        registry.commit_restore_activation(intent, proof)?;
        boundary("restore-pointer");
        if registry.binding(&intent.target.registration_id)? != proof.binding
            || registry.activation(&intent.target.operation_id)?
                != Some((intent.operation.clone(), Some(proof.binding.clone())))
        {
            return Err(unknown("restore activation could not be confirmed"));
        }
        candidate.active_binding = Some(proof.binding.clone());
        candidate.revalidate()?;
        candidate.match_binding(&proof.binding)?;
        candidate.verify_descriptor()?;
        {
            let db = candidate.connection(true)?;
            candidate.verify(&db)?;
        }
        boundary("restore-readback");
        Ok(ActivationReceipt::from(&intent.target))
    }

    /// Reads a committed activation by operation ID without reopening a
    /// retired package or starting an activation.
    pub fn recover_restore_activation(&self, operation: &str) -> Result<Option<ActivationReceipt>> {
        validate_uuid(operation)?;
        let registry = Registry::open(self)?;
        let Some((_, Some(receipt))) = registry.activation(operation)? else {
            return Ok(None);
        };
        self.check_activation_history(&registry, &receipt).map(Some)
    }

    fn check_activation_history(
        &self,
        registry: &Registry<'_>,
        receipt: &Binding,
    ) -> Result<ActivationReceipt> {
        let current = registry.binding(&receipt.descriptor.registration_id)?;
        if !registry.confirms_ancestor(&current, receipt)? {
            return Err(invalid(
                "restore activation receipt is outside the current history",
            ));
        }
        let _current = self.verified_binding_package(registry, &current)?;
        Ok(ActivationReceipt::from(&receipt.descriptor))
    }

    fn require_archive_for_intent(
        &self,
        registry: &Registry<'_>,
        intent: &OfflineIntent,
    ) -> Result<Vec<Pin>> {
        let captured = registry.capture_record(&intent.capture.id)?;
        if !captured.committed
            || captured.capture != intent.capture
            || captured.proof.as_ref() != Some(&intent.archive)
        {
            return Err(invalid("offline intent and committed capture disagree"));
        }
        self.check_capture_lineage(registry, &intent.capture)?;
        let (stage, archive) = registry.archive_paths(&intent.capture.id)?;
        ensure_absent(&stage)?;
        self.verify_archive(&archive, &intent.capture, &intent.archive)
    }

    fn build_offline(
        &self,
        registry: &Registry<'_>,
        parent: &Rc<MoveParent>,
        intent: &OfflineIntent,
    ) -> Result<OfflineRestoreReceipt> {
        if registry.binding(&intent.target.registration_id)? != intent.old {
            return Err(invalid("active generation changed before offline restore"));
        }
        let _capture_pins = self.require_archive_for_intent(registry, intent)?;
        let (_, archive) = registry.archive_paths(&intent.capture.id)?;
        ensure_no_target_alias(&intent.destination)?;
        ensure_absent(&intent.destination)?;
        ensure_absent(&intent.stage)?;
        fs::create_dir(&intent.stage).code(PATH)?;
        let stage = Pin::dir(&intent.stage, &self.owner)?;
        let data = intent.stage.join("data");
        fs::create_dir(&data).code(PATH)?;
        let _data = Pin::dir(&data, &self.owner)?;
        let assets = intent.stage.join("assets");
        fs::create_dir(&assets).code(PATH)?;
        let _assets = Pin::dir(&assets, &self.owner)?;
        let lock_path = intent.stage.join(PROJECT_LOCK);
        create_file(&lock_path, b"")?;
        let lock = Pin::lock(&lock_path, &self.owner)?;
        create_file(&intent.stage.join(DESCRIPTOR), &serialize(&intent.target)?)?;
        copy_exclusive(
            &archive.join(CAPTURE_DB),
            &data.join("project.sqlite3"),
            &self.owner,
        )?;
        if intent.capture.assets.is_some() {
            let db = crate::connect(&archive.join(CAPTURE_DB), true)?;
            let assets = assets::seal(
                &db,
                intent.capture.source.verified_schema_version,
                &archive,
                &self.owner,
                &intent.target.project_id,
            )?;
            assets.compare_rows(intent.capture.assets.as_ref())?;
            assets.copy_to(&intent.stage, &self.owner)?;
            db.close().map_err(|(_, err)| err).code(SQL)?;
        }
        copy_pairs(
            &archive,
            &intent.stage,
            &intent.capture.source_inventory.pairs,
            &self.owner,
        )?;
        drop(lock);
        let candidate = ManagedProject::open_in(
            registry,
            &intent.target,
            &intent.stage,
            Some(Rc::clone(parent)),
        )?;
        let (proof, pins) = candidate_proof(&candidate, intent, self)?;
        let tx = registry.transaction()?;
        update_one(
            &tx,
            "UPDATE offline_restores SET proof=?1 WHERE operation_id=?2 AND intent=?3
             AND proof IS NULL AND ready=0",
            params![serialize(&proof)?, intent.operation, serialize(intent)?],
        )?;
        registry.commit(tx)?;
        if registry.offline_record(&intent.operation)?.proof.as_ref() != Some(&proof) {
            return Err(unknown("offline candidate proof was not confirmed"));
        }
        boundary("restore-prepared");
        parent.pin().revalidate(true, &self.owner)?;
        drop((candidate, pins, stage, _data, _assets));
        ensure_no_target_alias(&intent.destination)?;
        native_files::publish(&intent.stage, &intent.destination)?;
        boundary("restore-published");
        let (_candidate, _pins) =
            self.verify_offline_candidate(registry, parent, intent, &proof)?;
        self.confirm_offline(registry, intent, &proof)
    }

    fn verify_offline_candidate<'a>(
        &self,
        registry: &'a Registry<'_>,
        parent: &Rc<MoveParent>,
        intent: &OfflineIntent,
        expected: &CandidateProof,
    ) -> Result<(ManagedProject<'a>, Vec<Pin>)> {
        ensure_absent(&intent.stage)?;
        let candidate = ManagedProject::open_in(
            registry,
            &intent.target,
            &intent.destination,
            Some(Rc::clone(parent)),
        )?;
        candidate.match_binding(&expected.binding)?;
        let (observed, pins) = candidate_proof(&candidate, intent, self)?;
        if observed != *expected {
            return Err(invalid(
                "offline package differs from the registered candidate proof",
            ));
        }
        Ok((candidate, pins))
    }

    fn confirm_offline(
        &self,
        registry: &Registry<'_>,
        intent: &OfflineIntent,
        proof: &CandidateProof,
    ) -> Result<OfflineRestoreReceipt> {
        if registry.binding(&intent.target.registration_id)? != intent.old {
            return Err(invalid("active generation changed before offline receipt"));
        }
        let tx = registry.transaction()?;
        update_one(
            &tx,
            "UPDATE offline_restores SET ready=1 WHERE operation_id=?1 AND intent=?2 AND proof=?3 AND ready=0",
            params![intent.operation, serialize(intent)?, serialize(proof)?],
        )?;
        registry.commit(tx)?;
        let record = registry.offline_record(&intent.operation)?;
        if !record.ready
            || record.proof.as_ref() != Some(proof)
            || registry.binding(&intent.target.registration_id)? != intent.old
        {
            return Err(unknown("offline receipt could not be confirmed"));
        }
        boundary("restore-offline-readback");
        Ok(OfflineRestoreReceipt::from(intent))
    }

    pub(super) fn verified_restore_package<'a>(
        &self,
        registry: &'a Registry<'_>,
        binding: &Binding,
    ) -> Result<Option<ManagedProject<'a>>> {
        let Some(record) = registry.committed_restore(binding)? else {
            return Ok(None);
        };
        let intent = record.intent;
        let proof = record
            .proof
            .expect("committed restore requires candidate proof");
        ensure_absent(&intent.stage)?;
        let parent = MoveParent::reopen(self, &intent.parent)?;
        let package =
            ManagedProject::open_in(registry, &intent.target, &intent.destination, Some(parent))?;
        package.match_binding(binding)?;
        package.verify_descriptor()?;
        if lineage::sha256(&package.descriptor_bytes()?) != proof.inventory.descriptor_sha256 {
            return Err(invalid("active restored package descriptor changed"));
        }
        {
            let db = package.connection(true)?;
            package.verify_at(&db, binding.verified_schema_version)?;
            if intent.capture.assets.is_some() {
                let assets = assets::seal(
                    &db,
                    binding.verified_schema_version,
                    package.root_path(),
                    &self.owner,
                    &binding.descriptor.project_id,
                )?;
                assets.compare_rows(intent.capture.assets.as_ref())?;
                let mut pins = Vec::new();
                let mut files = Vec::new();
                record_asset_files(assets, &mut pins, &mut files);
                if !proof
                    .files
                    .iter()
                    .filter(|proof| proof.relative.starts_with("assets/"))
                    .eq(files.iter())
                {
                    return Err(invalid("active restored asset identities or bytes changed"));
                }
            }
        }
        Ok(Some(package))
    }
}

fn seal_package_assets(
    project: &ManagedProject<'_>,
    schema: i64,
    owner: &str,
) -> Result<assets::SealedAssets> {
    let db = project.connection(true)?;
    project.verify_at(&db, schema)?;
    let sealed = assets::seal(
        &db,
        schema,
        project.root_path(),
        owner,
        &project.context().project_id,
    )?;
    db.close().map_err(|(_, err)| err).code(SQL)?;
    Ok(sealed)
}

fn record_asset_files(
    sealed: assets::SealedAssets,
    pins: &mut Vec<Pin>,
    proofs: &mut Vec<FileProof>,
) {
    pins.extend(sealed.directories);
    for file in sealed.files {
        proofs.push(FileProof {
            relative: file.relative,
            identity: file.pin.id,
            bytes: file.bytes,
            sha256: file.sha256,
        });
        pins.push(file.pin);
    }
}

fn candidate_proof(
    candidate: &ManagedProject<'_>,
    intent: &OfflineIntent,
    host: &WindowsProjectHost,
) -> Result<(CandidateProof, Vec<Pin>)> {
    let owner = &host.owner;
    let root = candidate.root_path();
    exact_inventory(
        root,
        &[PROJECT_LOCK, "assets", "backups", "data", DESCRIPTOR],
    )?;
    let sealed = seal_db(candidate, owner)?;
    let schema = intent.capture.source.verified_schema_version;
    let assets = seal_package_assets(candidate, schema, owner)?;
    assets.compare_rows(intent.capture.assets.as_ref())?;
    let contents = package_inventory(candidate, owner, host.capture_commands)?;
    if contents.database_sha256 != intent.capture.source_inventory.database_sha256
        || contents.pairs != intent.capture.source_inventory.pairs
    {
        return Err(invalid(
            "offline copy is not from the selected registered capture",
        ));
    }
    let mut pins = vec![sealed];
    let mut files = vec![
        file_proof(candidate.database_path(), DATABASE.into(), owner, &mut pins)?,
        file_proof(&root.join(DESCRIPTOR), DESCRIPTOR.into(), owner, &mut pins)?,
    ];
    record_asset_files(assets, &mut pins, &mut files);
    measure_protection_pairs(root, &contents.pairs, owner, &mut pins, &mut files)?;
    Ok((
        CandidateProof {
            binding: Binding {
                descriptor: intent.target.clone(),
                root_path: intent.destination.clone(),
                root: candidate.root.id,
                database: candidate.db.id,
                lock: candidate.lock.id,
                verified_schema_version: schema,
            },
            inventory: contents,
            files,
        },
        pins,
    ))
}

impl Registry<'_> {
    fn activation(&self, operation: &str) -> Result<Option<(String, Option<Binding>)>> {
        if !restore_tables(&self.db)? {
            return Ok(None);
        }
        let row = self.db.query_row(
            "SELECT offline_id,registration_id,receipt FROM restore_activations WHERE operation_id=?1",
            [operation],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, Option<Vec<u8>>>(2)?)),
        ).optional().code(SQL)?;
        let Some((id, registration, raw)) = row else {
            return Ok(None);
        };
        let record = self.offline_record(&id)?;
        let receipt = raw.as_deref().map(parse).transpose()?;
        if !record.ready
            || record.intent.target.operation_id != operation
            || record.intent.target.registration_id != registration
            || receipt
                .as_ref()
                .is_some_and(|receipt| record.proof.as_ref().map(|p| &p.binding) != Some(receipt))
        {
            return Err(invalid(
                "restore activation disagrees with its offline record",
            ));
        }
        Ok(Some((id, receipt)))
    }

    fn commit_restore_activation(
        &self,
        intent: &OfflineIntent,
        proof: &CandidateProof,
    ) -> Result<()> {
        let tx = self.transaction()?;
        let binding = &proof.binding;
        update_one(
            &tx,
            "UPDATE active_binding SET generation=?1,root_path=?2,operation_id=?3,binding=?4
             WHERE registration_id=?5 AND generation=?6 AND binding=?7",
            params![
                intent.target.generation,
                intent.destination.to_str(),
                intent.target.operation_id,
                serialize(binding)?,
                intent.target.registration_id,
                intent.old.descriptor.generation,
                serialize(&intent.old)?
            ],
        )?;
        update_one(
            &tx,
            "UPDATE restore_activations SET receipt=?1 WHERE operation_id=?2 AND offline_id=?3
               AND registration_id=?4 AND receipt IS NULL",
            params![
                serialize(binding)?,
                intent.target.operation_id,
                intent.operation,
                intent.target.registration_id
            ],
        )?;
        self.commit(tx)
    }

    fn committed_restore(&self, binding: &Binding) -> Result<Option<OfflineRecord>> {
        let Some((offline, receipt)) = self.activation(&binding.descriptor.operation_id)? else {
            return Ok(None);
        };
        if receipt.as_ref() != Some(binding) {
            return Err(invalid(
                "active binding differs from its committed restore receipt",
            ));
        }
        self.offline_record(&offline).map(Some)
    }

    pub(super) fn restore_predecessor(&self, binding: &Binding) -> Result<Option<Binding>> {
        Ok(self
            .committed_restore(binding)?
            .map(|record| record.intent.old))
    }

    pub(super) fn restore_binding_pairs(&self, binding: &Binding) -> Result<Option<Vec<Pair>>> {
        Ok(self
            .committed_restore(binding)?
            .map(|record| record.intent.capture.source_inventory.pairs))
    }
}
