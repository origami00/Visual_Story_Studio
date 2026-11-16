# Windows x64 MigrationRunner

The synchronous Rust runner checks, plans, verifies and upgrades an explicitly bound project. It uses bundled SQLite 3.54.1 from the pinned rusqlite 0.42.0 dependency with Online Backup support. The runner does not install, provision, register, import, publish or activate a project.

## Product admission

The trusted host supplies the registered project identity and absolute paths, its built-in release version, its configured environment, and the journal policy.

| Environment | Environment ID | Project application_id |
|---|---|---|
| Development | development | 0x56535344 |
| Staging | staging | 0x56535353 |
| Production | production | 0x56535350 |

Product writes require stable SemVer 0.1.0 or newer, SQLite 3.53.0 or newer, and the complete embedded lineage through schema 4. SemVer build metadata does not affect precedence. No product preview policy is in effect. The pure product_preflight function returns the compiled application's environment identity, supported schema ceiling and actual SQLite version without accessing a project path. Production migrate and restore apply the policy before taking any project lock or performing filesystem or database writes. Product capability does not depend on the legacy minimum_app_versions array. Nonproduction maintenance contexts using other nonzero IDs retain the legacy 001–003 contract. Reserved Foundation fixture IDs and cross-environment product bindings are rejected.

Product inspection compares the complete applied schema catalog against an in-memory reference created from the immutable migrations on the current engine. Comparison includes catalog SQL, object type, name, table, and automatic index definitions, and excludes SQLite's sqlite_stat1 and sqlite_stat4 planner-statistics tables. Schema 4 also has an explicit documents.work_id NOT NULL check. Even an already-applied schema must pass. This exact representation admits the pinned lineage and may reject separately recreated SQL with different spelling or formatting. The Rust runner never executes SQL from a source database to derive the reference.

The host must exclude other package writers and stabilize the registered paths for the call. The runner holds a cross-process exclusive lock on the persistent .vss-migration.lock file. The host must preserve that lock file and its identity. Registered inspection uses read-only SQLite connections. On supported SQLite, registered inspection may create transient WAL/SHM sidecars, including for a clean, closed WAL database. This product operation is distinct from the strict forensic intake reserved for D4. Production legacy inspection on engines from 3.46.1 up to 3.53.0 requires an existing lock file and a rollback-mode database. WAL-mode inspection requires the supported product engine because a Windows SQLite read-only database connection can still write to shared-memory sidecar metadata. A hot rollback journal returns DATABASE_RECOVERY_REQUIRED during inspect, plan, and verify. Migrate can let SQLite roll back that journal after write admission, under the same lock, after checking SQLite magic and the raw application ID. After recovery, it revalidates the registered project, schema and data before backup and migration.

Product release binding, stable Windows file identity and package lifecycle remain host integration tasks. The policy is not evidence of an actual release. Adoption of identity-less P0 and handling the superseded migration 002 checksum require separate profile work.

## Schema 004 and recovery

004 uses SQLite's native ALTER COLUMN to enforce documents.work_id NOT NULL. The runner enables foreign_keys and recursive_triggers on SQLite connections. The product host must also enable both for every write connection. SQLite needs recursive_triggers for a REPLACE operation to invoke the DELETE guard on an implicitly displaced row. The direct Link guard and local reverse guards maintain Work scope through Document, StoryNode, Variant, Work and Session changes, plus Node/template Project alignment. DocumentItem's existing composite foreign keys inherit the Link and Variant scope and preserve standalone ownership. The existing D10 Revision append-only and typed directory Project propagation rules remain in place. Registered typed IDs reject actual changes. Physical deletion of a current target with an active typed directory entry is rejected, even without a Revision. The existing FK restrictions and retention through explicit archived/deleted directory state still apply. Legal soft-deleted history and consistent explicit archived/deleted directory entries are retained. The runner returns per-record ScopeViolation diagnostics for unresolved ownership and historical inconsistencies, including dangling active typed history, without modifying the source records.

A batch with pending migrations publishes one verified pre-migration pair in backups/pre-migration, using SQLite Online Backup and a single directory rename. Each migration commits separately, including its DDL, registry entry, and user_version. A failed 004 after committed 003 preserves v3. The error records both the last confirmed schema version and the schema captured by the batch backup, which may be v1. A subsequent v3 retry publishes and validates a new v3 backup before any 004 write. Reopening after a commit error verifies the registry, schema objects and integrity while retaining the lock. A verified v4 is never replayed. The runner does not provide a split-target migration API or a down migration.

RestoreService requires a published backup- pair with a matching manifest, environment, application identity and hash. It verifies the copied database and publishes into a fresh offline path outside the project package, refusing an existing file or SQLite sidecar. Preserve the original database and sidecars for diagnosis if commit integrity cannot be confirmed. Activation of the recovered copy is a separate trusted host operation.

## Verification

Run from the repository root with the audited MSVC toolchain.

    $null = . ./scripts/toolchain/Initialize-VssToolchain.ps1
    cargo +1.100.0 fmt --manifest-path crates/migration-runner/Cargo.toml -- --check
    cargo +1.100.0 clippy --locked --manifest-path crates/migration-runner/Cargo.toml --target x86_64-pc-windows-msvc --all-targets -- -D warnings
    cargo +1.100.0 test --locked --manifest-path crates/migration-runner/Cargo.toml --target x86_64-pc-windows-msvc
    python -B -m unittest discover -s crates/migration-runner/database/tests

The three archived 001–003 SQL scripts and three Python modules retain their exact source bytes. The SHA-256 of 004 is 7152e3626be9703287b4dc7f1affe700600c16303b7bdd2317a758fe2ddb361c. Native tests retain MR-01–14 and exercise PM-02/03/04/10/11/12/14 at the crate boundary. PM-04 checks lower engine versions through the pure policy; the physical migration executes only on the bundled runtime. PM-01 covers fixed identity selection and cross-environment open rejection. PM-13 and PM-15 cover database backup, journal recovery and offline restore; PM-16 covers refusal of unmarked and obsolete profiles. Provision, activation, release integration, lifecycle crash boundaries, and the exact P0 importer remain outside this implementation, including PM-05/06/07/08/09 and the host-dependent portions of other PM cases.
