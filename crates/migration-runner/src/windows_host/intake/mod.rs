//! Explicit intake from the fixed, unregistered 001 profile.
mod data;
mod source;

use super::*;
use crate::{JournalPolicy, MIGRATIONS, MigrationContext};

pub(super) use data::import;
pub(super) use source::OfflineSource;

const PROFILE: &str = "fixed-001";

/// Caller-selected legacy input and the reason for choosing the new environment.
/// The source has no trusted environment metadata. The caller must establish
/// provenance and authorize both source access and creation in the selected
/// host environment before calling.
pub struct Fixed001Source<'a> {
    pub database: &'a Path,
    pub provenance: &'a str,
    pub target_environment: Environment,
    pub target_environment_reason: &'a str,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Intake {
    profile: String,
    baseline_sha256: String,
    provenance: String,
    target_environment_reason: String,
    source: source::SourceEvidence,
    logical_database_sha256: String,
    pub reconciliation: data::Reconciliation,
}

impl Intake {
    pub fn validate(&self) -> Result<()> {
        if self.profile != PROFILE || self.baseline_sha256 != MIGRATIONS[0].sha256 {
            return Err(invalid("unknown D4 source profile"));
        }
        validate_description(&self.provenance)?;
        validate_description(&self.target_environment_reason)?;
        self.source.validate()?;
        if !valid_digest(&self.logical_database_sha256) {
            return Err(invalid("D4 logical snapshot digest is missing"));
        }
        self.reconciliation.validate()
    }

    pub fn confirm_unchanged(&self, source: &OfflineSource, owner: &str) -> Result<()> {
        if self.source != source.evidence(owner)? {
            return Err(invalid("D4 source evidence changed during intake"));
        }
        Ok(())
    }
}

impl WindowsProjectHost {
    /// Creates a new package from an explicitly authorized fixed 001 source.
    /// Source access uses native read-only handles. SQLite reads only the
    /// verified private copy. An existing candidate is never replaced.
    pub fn import_fixed_001(
        &self,
        operation_id: &str,
        directory_name: &str,
        selected: Fixed001Source<'_>,
    ) -> Result<ActivationReceipt> {
        preflight(self.application, &self.release)?;
        validate_uuid(operation_id)?;
        validate_name(directory_name)?;
        validate_description(selected.provenance)?;
        validate_description(selected.target_environment_reason)?;
        if selected.target_environment != self.application.environment {
            return Err(invalid(
                "D4 selected target environment differs from the host",
            ));
        }
        let source = OfflineSource::open(self, selected.database)?;
        let source_evidence = source.evidence(&self.owner)?;
        let registry = Registry::open(self)?;
        let final_root = registry.package_parent.join(directory_name);
        let stage = registry
            .package_parent
            .join(format!(".import-{operation_id}"));
        ensure_absent(&final_root)?;
        ensure_absent(&stage)?;
        let scratch = tempfile::Builder::new()
            .prefix(&format!(".intake-{operation_id}-"))
            .tempdir_in(&registry.package_parent)
            .code(PATH)?;
        let _scratch_pin = Pin::dir(scratch.path(), &self.owner)?;
        let snapshot = source.snapshot(scratch.path(), &source_evidence)?;
        let logical_database_sha256 = crate::backup::digest_file(&snapshot)?;
        let db = source::connect_snapshot(&snapshot)?;
        let (project_id, display_name) = data::source_project(&db)?;
        let descriptor = Descriptor {
            package_format_version: 1,
            project_id,
            environment_id: self.application.environment.id().into(),
            application_id: self.application.environment.product_application_id(),
            database: DATABASE.into(),
            registration_id: new_operation_id()?,
            generation: 1,
            operation_id: operation_id.into(),
        };
        let context = self.project_context(&descriptor, &stage);
        data::validate_source(&db, &context)?;
        let reconciliation = data::Reconciliation::from_source(&db, &context)?;
        let intake = Intake {
            profile: PROFILE.into(),
            baseline_sha256: MIGRATIONS[0].sha256.into(),
            provenance: selected.provenance.into(),
            target_environment_reason: selected.target_environment_reason.into(),
            source: source_evidence,
            logical_database_sha256,
            reconciliation,
        };
        intake.confirm_unchanged(&source, &self.owner)?;
        let intent = Intent {
            schema: SCHEMA,
            descriptor,
            display_name,
            stage,
            final_root,
            parent: registry.target_parent.id,
            intake: Some(intake),
        };
        registry.insert_intent(&intent)?;
        boundary("intent");
        self.run_new_intent(&registry, &intent, Some((&db, &source)))
    }

    pub(super) fn project_context(&self, descriptor: &Descriptor, root: &Path) -> MigrationContext {
        MigrationContext {
            environment: self.application.environment,
            environment_id: descriptor.environment_id.clone(),
            project_id: descriptor.project_id.clone(),
            project_root: root.to_path_buf(),
            database_path: root.join(DATABASE),
            expected_application_id: descriptor.application_id,
            app_version: self.release.version.clone(),
            minimum_app_versions: std::array::from_fn(|_| self.release.version.clone()),
            journal_policy: JournalPolicy::Preserve,
        }
    }
}

fn validate_description(description: &str) -> Result<()> {
    if description.trim().is_empty() || description.len() > 4096 || description.contains('\0') {
        return Err(invalid(
            "D4 requires a bounded source description and environment selection reason",
        ));
    }
    Ok(())
}

fn valid_digest(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
