# Explicit Development candidate migration

P0-06-MANAGEMENT · status review. The native action is available from the
Development desktop confirmation dialog. Ordinary open verifies the existing
database. The current desktop route requests confirmation for verified versions from 004 up to, but excluding, the supported maximum.

- The source must be a closed, registered desktop Development project. Native
  binding, Project ID, marker, pinned directory/database identity, existing lock,
  exact schema lineage, DELETE journal header, integrity and foreign keys are
  checked. Existing WAL/SHM/journal files stop admission without recovery writes.
- The initial `desktop-development-d09` API is capped at fixed schema 005 and retains its existing
  `0.1.0-d09.preview` registry marker. Stable product admission remains schema
  004. Managed packages, Staging and Production cannot use this new route.
- A source 004 database receives a verified online 004 backup before 005 writes.
  Existing backups and business rows are preserved. DDL, lineage registration,
  integrity/FK/shape checks and user_version commit in the existing transaction.
- The confirmation binds the verified source version and database SHA-256.
  The runner rechecks the source before backup and inside the first
  `BEGIN IMMEDIATE` transaction. A same-schema SQLite edit after confirmation
  requires a fresh confirmation. A published backup and the last confirmed
  version are reported if a failure occurs after backup.
- A precommit failure rolls back the candidate step and retains the backup. A
  commit error uses existing runner reconciliation. Failure of final native
  admission returns an indeterminate-commit diagnostic with backup evidence;
  callers must inspect before allowing further writes.
- Interruption with a journal present is preserved for separate recovery; this
  entry does not delete recovery evidence, overwrite the DB or auto-retry. An
  already verified 005 has no pending step and is not replayed.
- No down migration is provided. Recovery must use the approved backup recovery
  path and preserve original database/registration identity rules; copying a
  backup onto a registered path is not an authorized identity rebind.
- A future 006 requires fixed reviewed SQL bytes, a registered checksum, exact
  schema reference and explicit route change. Callers cannot supply a target or
  SQL. The stable/managed caps must not rise as a side effect.

## Fixed 006 extension

`desktop-development-006` depends on the original feature and explicitly raises
only this desktop route to 006. Its SQL is supplied and committed by A01;
SHA-256 `e4be99109b3656c4e81cf3a95c582efe95c8d838d879013580a334fa1fbdfe93`.
The 7 trigger definitions comprise 5 new guards and 2 replacements of the Work
D10 lifecycle triggers. Original scripts 001–005 are unchanged. Registration of
006 uses `0.1.0-desktop.preview`; it is not a stable release authorization.

An explicit upgrade from 004 executes 005 and 006 in consecutive independently
committed migration transactions, preserving the verified 004 backup. A failure
of 006 can therefore leave verified 005, not 004. A subsequent explicit retry
backs up 005 separately before running only 006, preserving the previous 004
pair. Current rows and their history are preserved; no automatic down migration
or identity replacement is attempted. Existing StoryNodes in a 004/005 source
are rejected before any migration: the older Work table has no explicit template
assignment, and inferring it would change business semantics.

Candidate migration-backup creation/restore uses the explicit 006 admission
limit and supports 004/005/006 offline files. Stable RestoreService still refuses
005/006. Restoration remains a new offline file outside the original project;
it does not enroll the recovered identity. Desktop preservation bundles verify
the independently copied 004–006 payload using the same fixed candidate lineage.

`initialize(directory, project_id, title)` is exclusively for Project::create
after reservation of its new marker and empty data folder. It first establishes
004 through the existing initializer, then follows the same explicit candidate
route. Both initialization and upgrade backups remain. Registration occurs only
in the caller after successful initialization. Existing files cannot be reused.

Additional synthetic tests cover actual 004→006, 006 precommit failure leaving
005, 005 retry with a separate backup, 004/005/006 offline restore compatibility,
explicit rejection of old StoryNodes, archived Work lifecycle, FK corruption,
and fresh initialization without registration.

Tests are isolated synthetic fixtures covering 004 upgrade/backup/idempotence,
stable admission remaining at 004, foreign environments, candidate labels,
managed markers, logs, missing lock, registration rejection, precommit rollback,
schema drift, foreign identity and unknown future schemas. The Linux runner suite
uses synthetic fixtures and covers the SQL path with `cargo test --locked
--features desktop-development-006` in `crates/migration-runner`. Windows native
file identity, NTFS, WebView2 and recovery interruption checks are documented in
the [desktop validation instructions](../../../README.md). Real power loss is
outside these exercises.

## Desktop development story lineage

The desktop build selects `desktop-development-story`. This feature is separate from the fixed 005 and 006 capabilities described above. The stable gate remains at 004. The ordered SQL resources and checksums in `crates/migration-runner/src/lineage.rs` determine the desktop ceiling. The independent oracle in `apps/desktop/tests/development-lineage.json` must match every entry.

Versions 007–015 add event, cast, relationship, world, timeline, rule, annotation, arc and curve data. Versions 016 and 017 append immutable asset versions and version-pinned image maps. No prior script is edited. Map geometry uses the registered asset and version pair. A later asset version must not change an existing map. Failed image publication or registration preserves the source. A verified content-addressed deposit requires explicit registration after interruption. Unregistered assets or mismatched bytes block a complete backup.

A failed migration may leave the last validated intermediate version. Preserve the entire original package, the lock, pending files, journals, pre-step backups and registration. Diagnose on synthetic data or an explicitly authorized copy. Never use a lower-version binary to open the upgraded database, edit the migration ledger or roll SQL back by hand. A clean intermediate state can be offered for a newly confirmed upgrade. An ambiguous state requires inspection before any write.

Run `cargo test --locked --features desktop-development-story` from the independent runner. From the repository root, run `cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml` and the relevant desktop browser flows. Use a separate Cargo target directory per checkout, because the desktop runner manifest references the shared migration sources outside its own directory.
