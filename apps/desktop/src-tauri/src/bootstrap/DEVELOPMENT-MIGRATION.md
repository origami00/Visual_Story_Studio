# Explicit Development candidate migration

P0-06-DB-B04; status review. This module is a separate native migration action,
not an implicit upgrade on ordinary open. Its parent module declaration and UI
integration belong to A01.

- The source must be a closed, registered desktop Development project. Native
  binding, Project ID, marker, pinned directory/database identity, existing lock,
  exact schema lineage, DELETE journal header, integrity and foreign keys are
  checked. Existing WAL/SHM/journal files stop admission without recovery writes.
- The opt-in runner API is capped at fixed schema 005 and retains its existing
  `0.1.0-d09.preview` registry marker. Stable product admission remains schema
  004. Managed packages, Staging and Production cannot use this new route.
- A source 004 database receives a verified online 004 backup before 005 writes.
  Existing backups and business rows are preserved. DDL, lineage registration,
  integrity/FK/shape checks and user_version commit in the existing transaction.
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

Tests are isolated synthetic fixtures covering 004 upgrade/backup/idempotence,
stable admission remaining at 004, foreign environments, candidate labels,
managed markers, logs, missing lock, registration rejection, precommit rollback,
schema drift, foreign identity and unknown future schemas. No tests or builds
were run by this subtask; A01 owns execution. Real power loss is not validated.
