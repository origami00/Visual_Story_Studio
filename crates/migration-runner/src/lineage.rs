use rusqlite::{Connection, params};
use semver::Version;
use sha2::{Digest, Sha256};

use crate::{
    ErrorCode, MigrationContext, MigrationError, MigrationPlan, Result, SchemaState, WithCode,
};

#[derive(Debug)]
pub struct Migration {
    pub version: i64,
    pub name: &'static str,
    pub sha256: &'static str,
    pub depends_on: Option<i64>,
    pub script_resource: &'static str,
    pub post_checks: &'static [&'static str],
    pub(crate) sql: &'static str,
}

const COMMON_CHECKS: &[&str] = &["foreign_key_check", "integrity_check", "ADR-010 Work scope"];

pub const MIGRATIONS: [Migration; 4] = [
    Migration {
        version: 1,
        name: "p0_baseline",
        sha256: "22c352686eabfc42d07a9ad675ee322ed572411266c545090905ddf382783bab",
        depends_on: None,
        script_resource: "database/schema_vss_p0_baseline_retrieved_20261115.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/schema_vss_p0_baseline_retrieved_20261115.sql"),
    },
    Migration {
        version: 2,
        name: "d10_history",
        sha256: "2402719c6b477727fc25d3d948bbe7705642f4faa1a2394db6900676600f520d",
        depends_on: Some(1),
        script_resource: "database/migrations/002_d10_history.sql",
        post_checks: &[
            "foreign_key_check",
            "integrity_check",
            "ADR-010 Work scope",
            "Revision SHA-256",
        ],
        sql: include_str!("../database/migrations/002_d10_history.sql"),
    },
    Migration {
        version: 3,
        name: "command_receipts",
        sha256: "f4067b9128a3331a6f9780b314787a94c169afcd7654cf82bdfa5573b73c2462",
        depends_on: Some(2),
        script_resource: "database/migrations/003_command_receipts.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/003_command_receipts.sql"),
    },
    Migration {
        version: 4,
        name: "document_work_scope",
        sha256: "7152e3626be9703287b4dc7f1affe700600c16303b7bdd2317a758fe2ddb361c",
        depends_on: Some(3),
        script_resource: "database/migrations/004_document_work_scope.sql",
        post_checks: &[
            "foreign_key_check",
            "integrity_check",
            "ADR-010 Work scope",
            "schema shape",
        ],
        sql: include_str!("../database/migrations/004_document_work_scope.sql"),
    },
];

pub(crate) const D09_SCHEMA: i64 = 5;
pub(crate) const D09_LABEL: &str = "0.1.0-d09.preview";

const D09: Migration = Migration {
    version: D09_SCHEMA,
    name: "d09_assets",
    sha256: "fc6108570690fd70609b840b79c40f1372aff87e6dddeee37bf4f2481178c7a8",
    depends_on: Some(4),
    script_resource: "database/migrations/005_d09_assets.sql",
    post_checks: COMMON_CHECKS,
    sql: include_str!("../database/migrations/005_d09_assets.sql"),
};

pub(crate) fn scripts() -> impl Iterator<Item = &'static Migration> {
    let scripts = MIGRATIONS.iter().chain(std::iter::once(&D09));
    #[cfg(feature = "desktop-development-006")]
    let scripts = scripts.chain(std::iter::once(&WORK_METADATA));
    #[cfg(feature = "desktop-development-story")]
    let scripts = scripts.chain(STORY_MIGRATIONS.iter());
    scripts
}

#[cfg(feature = "desktop-development-006")]
pub(crate) const WORK_METADATA_SCHEMA: i64 = 6;
#[cfg(feature = "desktop-development-006")]
pub(crate) const WORK_METADATA_LABEL: &str = "0.1.0-desktop.preview";
#[cfg(feature = "desktop-development-006")]
const WORK_METADATA: Migration = Migration {
    version: WORK_METADATA_SCHEMA,
    name: "work_metadata",
    sha256: "e4be99109b3656c4e81cf3a95c582efe95c8d838d879013580a334fa1fbdfe93",
    depends_on: Some(5),
    script_resource: "database/migrations/006_work_metadata.sql",
    post_checks: &[
        "foreign_key_check",
        "integrity_check",
        "ADR-010 Work scope",
        "schema shape",
        "Work template binding",
    ],
    sql: include_str!("../database/migrations/006_work_metadata.sql"),
};

// Immutable per-version script identities. These are reachable only through
// the separately authorized Development desktop route, never stable admission.
#[cfg(feature = "desktop-development-story")]
pub(crate) const STORY_MIGRATIONS: &[Migration] = &[
    Migration {
        version: 7,
        name: "story_events",
        sha256: "bb854ca8ccb5d3d0a328eebc67cb5a67da2f0b90d2662686dbbd9cb26e88b574",
        depends_on: Some(6),
        script_resource: "database/migrations/007_story_events.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/007_story_events.sql"),
    },
    Migration {
        version: 8,
        name: "cast_lore",
        sha256: "a48fd7f5b7874f5d37166245a783cd1cd7f38bcb0189464f58bec9b0d948b13d",
        depends_on: Some(7),
        script_resource: "database/migrations/008_cast_lore.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/008_cast_lore.sql"),
    },
    Migration {
        version: 9,
        name: "story_node_relations",
        sha256: "c43910d31388897d44dfaef149bea692736a33ea2ad601005e5e04d804996cd2",
        depends_on: Some(8),
        script_resource: "database/migrations/009_story_node_relations.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/009_story_node_relations.sql"),
    },
    Migration {
        version: 10,
        name: "worldbook",
        sha256: "486b502ee8172c55650dd93842158e0517a51bb06ec0b9b0eb6b1da49ffae559",
        depends_on: Some(9),
        script_resource: "database/migrations/010_worldbook.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/010_worldbook.sql"),
    },
    Migration {
        version: 11,
        name: "timelines",
        sha256: "d1a60ef1cb4c2106a8a579d9416d5a30855b712025180eeb0956785b14cd5499",
        depends_on: Some(10),
        script_resource: "database/migrations/011_timelines.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/011_timelines.sql"),
    },
    Migration {
        version: 12,
        name: "setting_rules",
        sha256: "1961358dc3c87ce236494712a51cb3df06400cdfd35cce5ca98216a7e033bf6d",
        depends_on: Some(11),
        script_resource: "database/migrations/012_setting_rules.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/012_setting_rules.sql"),
    },
    Migration {
        version: 13,
        name: "annotations",
        sha256: "b0a6ac6dcaa8ed6cec31f38437253e8b9d74dda585809cc25806c0ab90695884",
        depends_on: Some(12),
        script_resource: "database/migrations/013_annotations.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/013_annotations.sql"),
    },
    Migration {
        version: 14,
        name: "character_arcs",
        sha256: "a2221a48fe254404e57bcdc10422ff839ee9e399391c8e365279dad8edaa512f",
        depends_on: Some(13),
        script_resource: "database/migrations/014_character_arcs.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/014_character_arcs.sql"),
    },
    Migration {
        version: 15,
        name: "story_curves",
        sha256: "c182deeeed38fdccc4cd6339e2a2da0941746db5b6db90811545f41076e2df7e",
        depends_on: Some(14),
        script_resource: "database/migrations/015_story_curves.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/015_story_curves.sql"),
    },
    Migration {
        version: 16,
        name: "asset_library",
        sha256: "d6362c1f8187a79eb54bed17ca35d503aba43c91a73f7b472157cb8870491b5f",
        depends_on: Some(15),
        script_resource: "database/migrations/016_asset_library.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/016_asset_library.sql"),
    },
    Migration {
        version: 17,
        name: "image_maps",
        sha256: "3c4bdcbce93413058e876fd3dbaf832ba7de6ca44caa52d4a3b21abc024e5397",
        depends_on: Some(16),
        script_resource: "database/migrations/017_image_maps.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/017_image_maps.sql"),
    },
    Migration {
        version: 18,
        name: "visual_boards",
        sha256: "6127e74340a3deb348b5cd3d02746d58b930b9f86af1275d843a01b59dbf3209",
        depends_on: Some(17),
        script_resource: "database/migrations/018_visual_boards.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/018_visual_boards.sql"),
    },
    Migration {
        version: 19,
        name: "event_presentations",
        sha256: "39109f0cf09f79fe966cbc5b85116ed02786ab853cb192469d9ac61afb19ffcc",
        depends_on: Some(18),
        script_resource: "database/migrations/019_event_presentations.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/019_event_presentations.sql"),
    },
    Migration {
        version: 20,
        name: "atlas_geography",
        sha256: "0eda102eb3733e3bfd588f96fab39f70d2f6ef7b7b0b5b19976e92183637d9fc",
        depends_on: Some(19),
        script_resource: "database/migrations/020_atlas_geography.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/020_atlas_geography.sql"),
    },
    Migration {
        version: 21,
        name: "shot_production",
        sha256: "259d0bc89fd7c8cab3adcaf38046826e00deb0937e6c7c661861b2510548170a",
        depends_on: Some(20),
        script_resource: "database/migrations/021_shot_production.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/021_shot_production.sql"),
    },
    Migration {
        version: 22,
        name: "atlas_terrain",
        sha256: "e4819ecb087287505bd918d43006133b85f3ce8aa5d6929408d9b4989c5f6eaa",
        depends_on: Some(21),
        script_resource: "database/migrations/022_atlas_terrain.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/022_atlas_terrain.sql"),
    },
    Migration {
        version: 23,
        name: "story_asset_links",
        sha256: "2e8bc66b006f38417a4f8458c130afb04f8600325aa5904490b72722b7c322fc",
        depends_on: Some(22),
        script_resource: "database/migrations/023_story_asset_links.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/023_story_asset_links.sql"),
    },
    Migration {
        version: 24,
        name: "image_marker_story_links",
        sha256: "064821d786c3fa3c61a9b0f2bed34ebef7f27e10e9ed3806cc7cae6e87b4ae76",
        depends_on: Some(23),
        script_resource: "database/migrations/024_image_marker_story_links.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/024_image_marker_story_links.sql"),
    },
    Migration {
        version: 25,
        name: "work_relations",
        sha256: "91f560650a83a323c0c2f9f260702c9fcdc1304a62d927a2695994cf362a1d43",
        depends_on: Some(24),
        script_resource: "database/migrations/025_work_relations.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/025_work_relations.sql"),
    },
    Migration {
        version: 26,
        name: "prompt_tasks",
        sha256: "76c2f75c60551612374508900db4bcd545c6d9dd4770159a35317a0836e8ff02",
        depends_on: Some(25),
        script_resource: "database/migrations/026_prompt_tasks.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/026_prompt_tasks.sql"),
    },
    Migration {
        version: 27,
        name: "project_workspaces",
        sha256: "93cd22fa047e2970accba5900f00d522914aadb85cf01a412f5c1d7271e993f1",
        depends_on: Some(26),
        script_resource: "database/migrations/027_project_workspaces.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/027_project_workspaces.sql"),
    },
    Migration {
        version: 28,
        name: "board_reverse_indexes",
        sha256: "2cfc5d69d2bc017c600aa4cbf31bb3e09eca59f1df1d9123e4a27c0aeaa347e2",
        depends_on: Some(27),
        script_resource: "database/migrations/028_board_reverse_indexes.sql",
        post_checks: COMMON_CHECKS,
        sql: include_str!("../database/migrations/028_board_reverse_indexes.sql"),
    },
];

pub(crate) fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(crate) fn read_state(db: &Connection, ctx: &MigrationContext) -> Result<SchemaState> {
    read_state_at(db, ctx, ctx.schema_limit()?)
}

pub(crate) fn read_state_at(
    db: &Connection,
    ctx: &MigrationContext,
    supported: i64,
) -> Result<SchemaState> {
    let header_id: i32 = db
        .pragma_query_value(None, "application_id", |row| row.get(0))
        .map_err(|error| crate::database_read_error(error, ErrorCode::DatabaseIdentityMismatch))?;
    if header_id != ctx.expected_application_id {
        return Err(MigrationError::new(
            ErrorCode::DatabaseIdentityMismatch,
            format!("application_id {header_id} does not match the trusted registration"),
        ));
    }
    let version: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .code(ErrorCode::MigrationGap)?;
    if version > supported {
        return Err(MigrationError::new(
            ErrorCode::DatabaseSchemaNewerThanApp,
            format!("database version {version}, app supports through {supported}"),
        ));
    }
    if version < 1 {
        return Err(MigrationError::new(
            ErrorCode::MigrationGap,
            "database has no registered baseline",
        ));
    }
    check_project(db, ctx)?;
    let mut rows = db
        .prepare(
            "SELECT version, checksum, execution_state FROM schema_migrations ORDER BY version",
        )
        .code(ErrorCode::MigrationGap)?;
    let mut rows = rows.query([]).code(ErrorCode::MigrationGap)?;
    let mut expected = 1;
    while let Some(row) = rows.next().code(ErrorCode::MigrationGap)? {
        let actual: i64 = row.get(0).code(ErrorCode::MigrationGap)?;
        let checksum: String = row.get(1).code(ErrorCode::MigrationGap)?;
        let status: String = row.get(2).code(ErrorCode::MigrationGap)?;
        if actual != expected || actual > version || status != "applied" {
            return Err(MigrationError::new(
                ErrorCode::MigrationGap,
                format!(
                    "registry expected applied version {expected}, found {actual} ({status}) with user_version {version}"
                ),
            ));
        }
        if scripts()
            .nth((expected - 1) as usize)
            .is_none_or(|migration| migration.sha256 != checksum)
        {
            return Err(MigrationError::new(
                ErrorCode::MigrationChecksumMismatch,
                format!("registry checksum differs for version {actual}"),
            ));
        }
        expected += 1;
    }
    if expected != version + 1 {
        return Err(MigrationError::new(
            ErrorCode::MigrationGap,
            format!("registry does not cover user_version {version}"),
        ));
    }
    if ctx.is_product() {
        crate::shape::verify(db, version)?;
    }
    Ok(SchemaState { version })
}

fn check_project(db: &Connection, ctx: &MigrationContext) -> Result<()> {
    let valid: bool = db.query_row(
        "SELECT count(*)=1 AND count(CASE WHEN id=?1 AND deleted_at IS NULL THEN 1 END)=1 FROM projects",
        [&ctx.project_id], |row| row.get(0),
    ).code(ErrorCode::DatabaseIdentityMismatch)?;
    if !valid {
        return Err(MigrationError::new(
            ErrorCode::DatabaseIdentityMismatch,
            "projects must contain the single active project in the trusted registration",
        ));
    }
    Ok(())
}

pub(crate) fn validate_manifest() -> Result<()> {
    validate_through(MIGRATIONS.len() as i64)
}

pub(crate) fn validate_through(limit: i64) -> Result<()> {
    if limit < 1 || scripts().take(limit as usize).count() != limit as usize {
        return Err(MigrationError::new(
            ErrorCode::MigrationGap,
            "unsupported migration target",
        ));
    }
    let mut prior = None;
    for (index, migration) in scripts().take(limit as usize).enumerate() {
        if migration.version != index as i64 + 1 || migration.depends_on != prior {
            return Err(MigrationError::new(
                ErrorCode::MigrationGap,
                "embedded migration lineage is not contiguous",
            ));
        }
        if sha256(migration.sql.as_bytes()) != migration.sha256 {
            return Err(MigrationError::new(
                ErrorCode::MigrationChecksumMismatch,
                migration.script_resource,
            ));
        }
        prior = Some(migration.version);
    }
    Ok(())
}

pub(crate) fn plan(state: SchemaState, ctx: &MigrationContext) -> Result<MigrationPlan> {
    plan_at(state, ctx.schema_limit()?)
}

pub(crate) fn plan_at(state: SchemaState, to_version: i64) -> Result<MigrationPlan> {
    validate_through(to_version)?;
    if state.version > to_version {
        return Err(MigrationError::new(
            ErrorCode::DatabaseSchemaNewerThanApp,
            "database exceeds migration target",
        ));
    }
    let pending = scripts()
        .take(to_version as usize)
        .skip(state.version as usize)
        .collect();
    Ok(MigrationPlan {
        from_version: state.version,
        to_version,
        pending,
    })
}

pub(crate) fn register(db: &Connection, migration: &Migration, app: &Version) -> Result<()> {
    db.execute(
        "INSERT INTO schema_migrations(version, migration_name, checksum, applied_at, execution_state, app_version, notes)
         VALUES(?1, ?2, ?3, unixepoch(), 'applied', ?4, NULL)",
        params![migration.version, migration.name, migration.sha256, app.to_string()],
    ).code(ErrorCode::MigrationSqlFailed)?;
    db.pragma_update(None, "user_version", migration.version)
        .code(ErrorCode::MigrationSqlFailed)
}
