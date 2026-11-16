# MigrationRunner V0.1

This Windows x64 Rust library upgrades an existing, explicitly registered Visual Story Studio project database. It exposes synchronous inspect, plan, migrate, verify, and offline restore operations. A migration attempt with pending steps publishes a verified pre-migration backup before opening the project database for writes. Staged backup directories use the .partial- prefix and published pairs use backup- under backups/pre-migration.

## Trusted host integration

- Supply the registered absolute project root and existing database path, the project ID, the configured environment, the app version, the ordered minimum app versions for 001–003, the registered nonzero SQLite application ID, and the journal policy. The runner checks the header, the migration registry and the single active project row. It also checks scoped history/session/receipt rows once their tables exist. The v1 schema carries no independent environment field, so its environment binding depends on the trusted registration.
- Serialize every package writer with the host. The runner holds a cross-process exclusive lock on the persistent .vss-migration.lock file while it reads, upgrades, verifies or restores. Do not delete or replace the lock file. The host must stabilize the trusted paths and exclude external writers, path renames and mount changes for the duration. Use a local project filesystem. The lock does not prevent writers that ignore it.
- Select EnableWal to deliberately request WAL during an upgrade, after publishing the backup. Preserve uses the existing journal mode. The busy timeout is 500 ms and the online backup step loop has a 30-second budget. The separate validation, hashing, and file I/O take additional time.
- A package carries its original application ID and baseline registry entry into the runner. The exact 001 source initializes synthetic test fixtures with an explicit ID and registry entry. The product's initializer, production application IDs and adoption of identity-less prototypes remain separate design decisions. The historical 002 checksum is rejected.
- Resolve ADR-010 NULL, invalid and cross-Work document scopes before upgrading. The runner reports offending records at preflight and in the migration transaction. A versioned physical constraint and data remediation policy require separate design and review.

## Failure and recovery

Each pending migration receives a separate transaction that includes its registry entry and user_version update. Failure in 003 leaves the confirmed version 2 available for inspection and a later retry. The error includes the published pre-migration backup and the last confirmed version when available. If SQLite returns a commit error, the runner closes and reopens the connection while retaining the project lock. It reads the registry, header and integrity state to confirm the previous or target version. A process killed mid-migration goes through the same checks on its next invocation before any replay. If SQLite reports SQLITE_READONLY_ROLLBACK, inspect, plan and verify return DATABASE_RECOVERY_REQUIRED. Migrate checks the on-disk SQLite magic and registered application ID before reopening under the same lock so SQLite can roll back its hot journal. It then revalidates the project and integrity before creating the backup and starting any pending migration.

If a reopened database cannot be verified, preserve the project database and its SQLite sidecars for diagnosis. RestoreService accepts published backup- pairs and validates the manifest binding, hashes a staged copy and checks its schema version, foreign keys, integrity and document scope, then publishes to a fresh offline path outside the project package. It refuses an existing file or SQLite sidecar and never replaces the project's live database. The caller controls the offline directory. Backup and restore verify SHA-256 against the manifest. A host must protect the backup pair from replacement as part of trusted package storage.

## SQL provenance and checks

The three embedded SQL files and three Python test modules come from the verified database members of visual_story_studio_adr009_command_receipts_bundle.zip, whose MANIFEST.ADR009.sha256 verified all ten entries in the source audit. The Rust lineage contains the exact three SQL SHA-256 values and checks the embedded bytes before planning any migration.

Run from the repository root after initializing the audited MSVC toolchain.

    $null = . ./scripts/toolchain/Initialize-VssToolchain.ps1
    cargo +1.100.0 fmt --manifest-path crates/migration-runner/Cargo.toml -- --check
    cargo +1.100.0 clippy --locked --manifest-path crates/migration-runner/Cargo.toml --target x86_64-pc-windows-msvc --all-targets -- -D warnings
    cargo +1.100.0 test --locked --manifest-path crates/migration-runner/Cargo.toml --target x86_64-pc-windows-msvc
    python -B -m unittest discover -s crates/migration-runner/database/tests

The Rust tests are named by MR-01 through MR-14. MR-09 terminates a subprocess while 002 is uncommitted and again after 002 has durably committed. MR-14 starts a competing subprocess while the first holds the project lock. All paths and IDs in tests are synthetic.
