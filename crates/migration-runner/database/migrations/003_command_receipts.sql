-- Visual Story Studio ADR-009 / P0-02 command idempotency receipts
-- Requires migration 002_d10_history.sql to be applied first.
-- SQLite 3.46.1+. Execute on the same connection with foreign_keys=ON
-- and inside the migration runner's BEGIN IMMEDIATE transaction.

CREATE TABLE command_receipts (
    environment_id        TEXT NOT NULL CHECK(length(trim(environment_id)) > 0),
    project_id            TEXT NOT NULL,
    command_id            TEXT NOT NULL CHECK(length(trim(command_id)) > 0),
    session_id            TEXT,
    command_type          TEXT NOT NULL CHECK(length(trim(command_type)) > 0),
    request_hash          TEXT NOT NULL
        CHECK(length(request_hash)=64 AND request_hash NOT GLOB '*[^0-9a-f]*'),
    result_json           TEXT NOT NULL CHECK(json_valid(result_json)),
    result_schema_version INTEGER NOT NULL DEFAULT 1 CHECK(result_schema_version >= 1),
    transaction_id        TEXT NOT NULL,
    operation_group_id    TEXT,
    operation_id          TEXT,
    completed_at          INTEGER NOT NULL,
    PRIMARY KEY(environment_id, project_id, command_id),
    UNIQUE(operation_id),
    FOREIGN KEY(project_id) REFERENCES projects(id) ON DELETE RESTRICT,
    FOREIGN KEY(session_id, project_id, environment_id)
        REFERENCES edit_sessions(id, project_id, environment_id) ON DELETE RESTRICT,
    FOREIGN KEY(operation_id, project_id, environment_id)
        REFERENCES edit_operations(id, project_id, environment_id)
        DEFERRABLE INITIALLY DEFERRED,
    CHECK(
      (operation_id IS NULL AND operation_group_id IS NULL)
      OR
      (operation_id IS NOT NULL AND operation_group_id IS NOT NULL AND session_id IS NOT NULL)
    )
);

CREATE INDEX idx_command_receipts_project_completed
ON command_receipts(project_id, environment_id, completed_at DESC);

CREATE INDEX idx_command_receipts_session_completed
ON command_receipts(session_id, completed_at DESC)
WHERE session_id IS NOT NULL;

-- Mutating commands create their receipt first, then the primary EditOperation,
-- in the same SQLite transaction. Additional operations in the same group use
-- command_id=NULL and share operation_group_id.
CREATE TRIGGER trg_edit_operation_requires_command_receipt
BEFORE INSERT ON edit_operations
WHEN NEW.command_id IS NOT NULL
BEGIN
    SELECT CASE WHEN NOT EXISTS (
        SELECT 1 FROM command_receipts r
        WHERE r.environment_id=NEW.environment_id
          AND r.project_id=NEW.project_id
          AND r.command_id=NEW.command_id
          AND r.session_id=NEW.session_id
          AND r.transaction_id=NEW.transaction_id
          AND r.operation_group_id=NEW.operation_group_id
          AND r.operation_id=NEW.id
    ) THEN RAISE(ABORT,'primary edit operation requires matching command receipt') END;
END;

-- If the referenced operation already exists (e.g. when importing a receipt),
-- it must already be the matching primary operation. During the normal
-- receipt-first write protocol the deferred FK allows the operation to be
-- inserted later in the same transaction; the operation trigger above validates it.
CREATE TRIGGER trg_command_receipt_existing_operation_match
BEFORE INSERT ON command_receipts
WHEN NEW.operation_id IS NOT NULL
 AND EXISTS (SELECT 1 FROM edit_operations e WHERE e.id=NEW.operation_id)
BEGIN
    SELECT CASE WHEN NOT EXISTS (
        SELECT 1 FROM edit_operations e
        WHERE e.id=NEW.operation_id
          AND e.environment_id=NEW.environment_id
          AND e.project_id=NEW.project_id
          AND e.session_id=NEW.session_id
          AND e.command_id=NEW.command_id
          AND e.transaction_id=NEW.transaction_id
          AND e.operation_group_id=NEW.operation_group_id
    ) THEN RAISE(ABORT,'receipt must reference matching primary command operation') END;
END;

CREATE TRIGGER trg_command_receipt_immutable_update
BEFORE UPDATE ON command_receipts
BEGIN
    SELECT RAISE(ABORT,'command receipt is immutable');
END;

CREATE TRIGGER trg_command_receipt_immutable_delete
BEFORE DELETE ON command_receipts
BEGIN
    SELECT RAISE(ABORT,'command receipt is immutable');
END;

CREATE TRIGGER trg_edit_operation_command_binding_immutable
BEFORE UPDATE OF command_id, operation_group_id, transaction_id, session_id,
                 project_id, environment_id ON edit_operations
WHEN OLD.command_id IS NOT NEW.command_id
  OR OLD.operation_group_id IS NOT NEW.operation_group_id
  OR OLD.transaction_id IS NOT NEW.transaction_id
  OR OLD.session_id IS NOT NEW.session_id
  OR OLD.project_id IS NOT NEW.project_id
  OR OLD.environment_id IS NOT NEW.environment_id
BEGIN
    SELECT RAISE(ABORT,'command-bound operation identity is immutable');
END;
