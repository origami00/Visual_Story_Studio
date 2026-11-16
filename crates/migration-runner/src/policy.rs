use std::cmp::Ordering;

use semver::Version;

use crate::{Environment, ErrorCode, MigrationContext, MigrationError, Result, lineage};

pub(crate) const LEGACY_SQLITE_MIN: i32 = 3_046_001;
const PRODUCT_SQLITE_MIN: i32 = 3_053_000;
const PRODUCT_SCHEMA_MAX: i64 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProductCapability {
    pub application_id: i32,
    pub maximum_schema: i64,
    pub sqlite_version_number: i32,
}

/// Pure admission check for a future trusted host's built-in release record.
/// The version is a product version. The SQLite runtime is queried here.
pub fn product_preflight(
    environment: Environment,
    release_version: &Version,
) -> Result<ProductCapability> {
    let sqlite = rusqlite::version_number();
    let maximum_schema = product_limit(release_version, sqlite, true)?;
    lineage::validate_manifest()?;
    Ok(ProductCapability {
        application_id: environment.product_application_id(),
        maximum_schema,
        sqlite_version_number: sqlite,
    })
}

pub(crate) fn product_limit(release_version: &Version, sqlite: i32, write: bool) -> Result<i64> {
    if !release_version.pre.is_empty() {
        return Err(MigrationError::new(
            ErrorCode::MigrationContextInvalid,
            "product admission requires a stable release; no preview channel is approved",
        ));
    }
    if release_version.cmp_precedence(&Version::new(0, 1, 0)) == Ordering::Less {
        return Err(MigrationError::new(
            ErrorCode::MigrationContextInvalid,
            "product admission requires version 0.1.0 or newer",
        ));
    }
    if sqlite < LEGACY_SQLITE_MIN || (write && sqlite < PRODUCT_SQLITE_MIN) {
        return Err(MigrationError::new(
            ErrorCode::SqliteVersionUnsupported,
            format!(
                "SQLite runtime {sqlite} lacks the required {} capability",
                if write {
                    "3.53.0 schema 4"
                } else {
                    "3.46.1 legacy read"
                }
            ),
        ));
    }
    Ok(if sqlite >= PRODUCT_SQLITE_MIN {
        PRODUCT_SCHEMA_MAX
    } else {
        3
    })
}

impl Environment {
    pub const fn product_application_id(self) -> i32 {
        match self {
            Self::Development => 0x5653_5344,
            Self::Staging => 0x5653_5353,
            Self::Production => 0x5653_5350,
        }
    }
}

impl MigrationContext {
    pub(crate) fn is_product(&self) -> bool {
        self.environment == Environment::Production
            || [
                Environment::Development,
                Environment::Staging,
                Environment::Production,
            ]
            .iter()
            .any(|env| env.product_application_id() == self.expected_application_id)
    }

    pub(crate) fn schema_limit(&self) -> Result<i64> {
        if self.is_product() {
            return product_limit(&self.app_version, rusqlite::version_number(), false);
        }
        Ok(self
            .minimum_app_versions
            .iter()
            .take_while(|minimum| self.app_version.cmp_precedence(minimum) != Ordering::Less)
            .count() as i64)
    }

    pub(crate) fn validate_write(&self) -> Result<()> {
        self.validate()?;
        if self.is_product() {
            product_limit(&self.app_version, rusqlite::version_number(), true)?;
        }
        Ok(())
    }

    pub(crate) fn can_create_read_lock(&self) -> bool {
        self.environment != Environment::Production
            || rusqlite::version_number() >= PRODUCT_SQLITE_MIN
    }
}
