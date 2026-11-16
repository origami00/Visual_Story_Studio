-- Visual Story Studio — P0-02 / D10 history subsystem migration
-- Target baseline: vss_p0_schema.sql as retrieved from Library on 2026-11-15.
-- SQLite 3.46.1; caller MUST set PRAGMA foreign_keys=ON and BEGIN IMMEDIATE.
-- Before executing, migration runner MUST create TEMP TABLE vss_migration_context
-- (singleton INTEGER PRIMARY KEY CHECK(singleton=1), environment_id TEXT NOT NULL)
-- and insert the actual installation environment. Do not guess this value.

-- The existing P0 revisions table uses entity_type/entity_id and lacks Project and
-- environment scope. We preserve every row, map its owner Project, then rebuild it.

DROP TABLE IF EXISTS temp._vss_legacy_revision_scope;
CREATE TEMP TABLE _vss_legacy_revision_scope AS
SELECT
    r.id,
    r.entity_type,
    r.entity_id,
    r.revision_number,
    r.transaction_id,
    r.checkpoint_type,
    r.operation_summary,
    r.snapshot_json,
    r.source,
    r.created_at,
    CASE
      WHEN r.entity_type = 'project' THEN r.entity_id
      WHEN r.entity_type = 'work' THEN w.project_id
      WHEN r.entity_type = 'story_node' THEN wn.project_id
      WHEN r.entity_type = 'content_variant' THEN vn.project_id
      WHEN r.entity_type = 'document' THEN dn.project_id
      ELSE NULL
    END AS project_id
FROM revisions r
LEFT JOIN works w
  ON r.entity_type = 'work' AND w.id = r.entity_id
LEFT JOIN story_nodes sn
  ON r.entity_type = 'story_node' AND sn.id = r.entity_id
LEFT JOIN works wn
  ON wn.id = sn.work_id
LEFT JOIN content_variants cv
  ON r.entity_type = 'content_variant' AND cv.id = r.entity_id
LEFT JOIN story_nodes vsn
  ON vsn.id = cv.node_id
LEFT JOIN works vn
  ON vn.id = vsn.work_id
LEFT JOIN documents d
  ON r.entity_type = 'document' AND d.id = r.entity_id
LEFT JOIN works dn
  ON dn.id = d.work_id;

-- Fail closed if a legacy Revision cannot be mapped to a known Project.
CREATE TEMP TABLE _vss_d10_assert(ok INTEGER NOT NULL CHECK(ok = 1));
INSERT INTO _vss_d10_assert(ok)
SELECT CASE WHEN
    EXISTS (SELECT 1 FROM temp.vss_migration_context WHERE singleton=1 AND length(trim(environment_id))>0)
    AND NOT EXISTS (SELECT 1 FROM temp._vss_legacy_revision_scope WHERE project_id IS NULL)
THEN 1 ELSE 0 END;
DROP TABLE temp._vss_d10_assert;

CREATE TABLE revision_subjects (
    subject_type TEXT NOT NULL CHECK(length(trim(subject_type)) > 0),
    subject_id TEXT NOT NULL CHECK(length(trim(subject_id)) > 0),
    project_id TEXT,
    lifecycle_state TEXT NOT NULL DEFAULT 'active'
      CHECK(lifecycle_state IN ('active','archived','deleted')),
    registered_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY(subject_type, subject_id),
    CHECK(
      (subject_type='project' AND project_id IS NULL)
      OR (subject_type<>'project' AND project_id IS NOT NULL)
    )
);
CREATE INDEX idx_revision_subjects_project_state
  ON revision_subjects(project_id, lifecycle_state);

-- Backfill registry rows from all current core entities, including soft-deleted rows.
INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
SELECT 'project', id, NULL,
       CASE WHEN deleted_at IS NULL THEN 'active' ELSE 'deleted' END,
       created_at, updated_at
FROM projects WHERE 1
ON CONFLICT(subject_type,subject_id) DO UPDATE SET
  project_id=excluded.project_id,
  lifecycle_state=excluded.lifecycle_state,
  updated_at=excluded.updated_at;

INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
SELECT 'work', id, project_id,
       CASE WHEN deleted_at IS NULL THEN 'active' ELSE 'deleted' END,
       created_at, updated_at
FROM works WHERE 1
ON CONFLICT(subject_type,subject_id) DO UPDATE SET
  project_id=excluded.project_id,
  lifecycle_state=excluded.lifecycle_state,
  updated_at=excluded.updated_at;

INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
SELECT 'story_node', n.id, w.project_id,
       CASE WHEN n.deleted_at IS NULL THEN 'active' ELSE 'deleted' END,
       n.created_at, n.updated_at
FROM story_nodes n JOIN works w ON w.id=n.work_id WHERE 1
ON CONFLICT(subject_type,subject_id) DO UPDATE SET
  project_id=excluded.project_id,
  lifecycle_state=excluded.lifecycle_state,
  updated_at=excluded.updated_at;

INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
SELECT 'content_variant', v.id, w.project_id,
       CASE WHEN v.deleted_at IS NULL THEN 'active' ELSE 'deleted' END,
       v.created_at, v.updated_at
FROM content_variants v
JOIN story_nodes n ON n.id=v.node_id
JOIN works w ON w.id=n.work_id WHERE 1
ON CONFLICT(subject_type,subject_id) DO UPDATE SET
  project_id=excluded.project_id,
  lifecycle_state=excluded.lifecycle_state,
  updated_at=excluded.updated_at;

-- Only Work-bound Documents have a determinable Project in the current P0 schema.
-- Unbound Documents remain non-revisionable until a future schema adds explicit project_id.
INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
SELECT 'document', d.id, w.project_id,
       CASE WHEN d.deleted_at IS NULL THEN 'active' ELSE 'deleted' END,
       d.created_at, d.updated_at
FROM documents d JOIN works w ON w.id=d.work_id WHERE 1
ON CONFLICT(subject_type,subject_id) DO UPDATE SET
  project_id=excluded.project_id,
  lifecycle_state=excluded.lifecycle_state,
  updated_at=excluded.updated_at;

-- Include any legacy target not already represented by current entity backfill.
INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
SELECT DISTINCT entity_type, entity_id,
       CASE WHEN entity_type='project' THEN NULL ELSE project_id END,
       'active', created_at, created_at
FROM temp._vss_legacy_revision_scope
WHERE entity_type<>'project'
ON CONFLICT(subject_type,subject_id) DO NOTHING;

ALTER TABLE revisions RENAME TO revisions_legacy_v1;

CREATE TABLE revisions (
    id TEXT PRIMARY KEY,
    environment_id TEXT NOT NULL CHECK(length(trim(environment_id))>0),
    project_id TEXT NOT NULL,
    subject_type TEXT NOT NULL,
    subject_id TEXT NOT NULL,
    revision_number INTEGER NOT NULL CHECK(revision_number>=1),
    parent_revision_id TEXT,
    transaction_id TEXT NOT NULL,
    revision_kind TEXT NOT NULL CHECK(revision_kind IN
      ('initial','manual','milestone','pre_restore','post_restore','import')),
    operation_summary TEXT,
    snapshot_scope TEXT NOT NULL DEFAULT 'entity'
      CHECK(snapshot_scope IN ('entity','aggregate')),
    snapshot_schema_version INTEGER NOT NULL DEFAULT 1 CHECK(snapshot_schema_version>=1),
    snapshot_json TEXT,
    snapshot_ref TEXT,
    snapshot_hash TEXT,
    integrity_status TEXT NOT NULL DEFAULT 'verified'
      CHECK(integrity_status IN ('verified','legacy_unverified')),
    source TEXT NOT NULL DEFAULT 'user',
    created_at INTEGER NOT NULL,
    UNIQUE(subject_type,subject_id,revision_number),
    FOREIGN KEY(project_id) REFERENCES projects(id) ON DELETE RESTRICT,
    FOREIGN KEY(subject_type,subject_id)
      REFERENCES revision_subjects(subject_type,subject_id) ON DELETE RESTRICT,
    FOREIGN KEY(parent_revision_id) REFERENCES revisions(id) ON DELETE RESTRICT,
    CHECK(
      (snapshot_json IS NOT NULL AND snapshot_ref IS NULL AND json_valid(snapshot_json))
      OR (snapshot_json IS NULL AND snapshot_ref IS NOT NULL AND length(trim(snapshot_ref))>0)
    ),
    CHECK(
      (integrity_status='verified' AND snapshot_hash IS NOT NULL AND length(snapshot_hash)=64)
      OR (integrity_status='legacy_unverified' AND snapshot_hash IS NULL)
    )
);
CREATE INDEX idx_revisions_subject_number
  ON revisions(subject_type,subject_id,revision_number DESC);
CREATE INDEX idx_revisions_project_created
  ON revisions(project_id,created_at DESC);
CREATE INDEX idx_revisions_transaction
  ON revisions(transaction_id);
CREATE INDEX idx_revisions_parent
  ON revisions(parent_revision_id);

INSERT INTO revisions(
    id,environment_id,project_id,subject_type,subject_id,revision_number,
    parent_revision_id,transaction_id,revision_kind,operation_summary,
    snapshot_scope,snapshot_schema_version,snapshot_json,snapshot_ref,
    snapshot_hash,integrity_status,source,created_at
)
SELECT
    old.id,
    (SELECT environment_id FROM temp.vss_migration_context WHERE singleton=1),
    scope.project_id,
    old.entity_type,
    old.entity_id,
    old.revision_number,
    NULL,
    COALESCE(old.transaction_id,'legacy:' || old.id),
    CASE old.checkpoint_type
      WHEN 'initial' THEN 'initial'
      WHEN 'manual' THEN 'manual'
      WHEN 'milestone' THEN 'milestone'
      WHEN 'pre_migration' THEN 'pre_restore'
      WHEN 'recovery' THEN 'post_restore'
      WHEN 'release' THEN 'milestone'
      ELSE 'import'
    END,
    old.operation_summary,
    'entity',1,old.snapshot_json,NULL,NULL,'legacy_unverified',
    COALESCE(old.source,'migration'),old.created_at
FROM revisions_legacy_v1 old
JOIN temp._vss_legacy_revision_scope scope ON scope.id=old.id;

DROP TABLE revisions_legacy_v1;
DROP TABLE temp._vss_legacy_revision_scope;

-- D10 EditSession: project-scoped editor session. Targets are concrete FK columns,
-- not a generic polymorphic target registry.
CREATE TABLE edit_sessions (
    id TEXT PRIMARY KEY,
    environment_id TEXT NOT NULL CHECK(length(trim(environment_id))>0),
    project_id TEXT NOT NULL,
    editor_type TEXT NOT NULL,
    document_id TEXT,
    variant_id TEXT,
    status TEXT NOT NULL DEFAULT 'open'
      CHECK(status IN ('open','paused','closed','abandoned')),
    started_at INTEGER NOT NULL,
    last_activity_at INTEGER NOT NULL,
    closed_at INTEGER,
    base_revision_id TEXT,
    lease_token TEXT,
    lease_expires_at INTEGER,
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>=1),
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json)),
    UNIQUE(id,project_id,environment_id),
    FOREIGN KEY(project_id) REFERENCES projects(id) ON DELETE RESTRICT,
    FOREIGN KEY(document_id) REFERENCES documents(id) ON DELETE RESTRICT,
    FOREIGN KEY(variant_id) REFERENCES content_variants(id) ON DELETE RESTRICT,
    FOREIGN KEY(base_revision_id) REFERENCES revisions(id) ON DELETE RESTRICT,
    CHECK(document_id IS NOT NULL OR variant_id IS NOT NULL),
    CHECK(
      (status IN ('open','paused') AND closed_at IS NULL)
      OR (status IN ('closed','abandoned') AND closed_at IS NOT NULL)
    ),
    CHECK((lease_token IS NULL)=(lease_expires_at IS NULL))
);
CREATE INDEX idx_edit_sessions_project_env_status_activity
  ON edit_sessions(project_id,environment_id,status,last_activity_at DESC);
CREATE INDEX idx_edit_sessions_document
  ON edit_sessions(document_id) WHERE document_id IS NOT NULL;
CREATE INDEX idx_edit_sessions_variant
  ON edit_sessions(variant_id) WHERE variant_id IS NOT NULL;
CREATE UNIQUE INDEX uq_edit_sessions_active_lease
  ON edit_sessions(environment_id,project_id,lease_token)
  WHERE lease_token IS NOT NULL AND status IN ('open','paused');

CREATE TRIGGER trg_edit_session_target_scope_insert
BEFORE INSERT ON edit_sessions
BEGIN
  SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM projects p WHERE p.id=NEW.project_id AND p.deleted_at IS NULL)
    THEN RAISE(ABORT,'edit session project must be active') END;
  SELECT CASE WHEN NEW.document_id IS NOT NULL AND NOT EXISTS(
    SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id
    WHERE d.id=NEW.document_id AND d.deleted_at IS NULL AND w.deleted_at IS NULL
      AND w.project_id=NEW.project_id
  ) THEN RAISE(ABORT,'edit session document must be active and belong to project') END;
  SELECT CASE WHEN NEW.variant_id IS NOT NULL AND NOT EXISTS(
    SELECT 1 FROM content_variants v
    JOIN story_nodes n ON n.id=v.node_id
    JOIN works w ON w.id=n.work_id
    WHERE v.id=NEW.variant_id AND v.deleted_at IS NULL
      AND n.deleted_at IS NULL AND w.deleted_at IS NULL
      AND w.project_id=NEW.project_id
  ) THEN RAISE(ABORT,'edit session variant must be active and belong to project') END;
  SELECT CASE WHEN NEW.document_id IS NOT NULL AND NEW.variant_id IS NOT NULL AND NOT EXISTS(
    SELECT 1 FROM documents d
    JOIN content_variants v ON v.id=NEW.variant_id
    JOIN story_nodes n ON n.id=v.node_id
    WHERE d.id=NEW.document_id AND d.work_id=n.work_id
  ) THEN RAISE(ABORT,'edit session document and variant must belong to same work') END;
END;

CREATE TRIGGER trg_edit_session_target_scope_update
BEFORE UPDATE OF project_id,document_id,variant_id ON edit_sessions
BEGIN
  SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM projects p WHERE p.id=NEW.project_id AND p.deleted_at IS NULL)
    THEN RAISE(ABORT,'edit session project must be active') END;
  SELECT CASE WHEN NEW.document_id IS NOT NULL AND NOT EXISTS(
    SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id
    WHERE d.id=NEW.document_id AND d.deleted_at IS NULL AND w.deleted_at IS NULL
      AND w.project_id=NEW.project_id
  ) THEN RAISE(ABORT,'edit session document must be active and belong to project') END;
  SELECT CASE WHEN NEW.variant_id IS NOT NULL AND NOT EXISTS(
    SELECT 1 FROM content_variants v
    JOIN story_nodes n ON n.id=v.node_id
    JOIN works w ON w.id=n.work_id
    WHERE v.id=NEW.variant_id AND v.deleted_at IS NULL
      AND n.deleted_at IS NULL AND w.deleted_at IS NULL
      AND w.project_id=NEW.project_id
  ) THEN RAISE(ABORT,'edit session variant must be active and belong to project') END;
  SELECT CASE WHEN NEW.document_id IS NOT NULL AND NEW.variant_id IS NOT NULL AND NOT EXISTS(
    SELECT 1 FROM documents d
    JOIN content_variants v ON v.id=NEW.variant_id
    JOIN story_nodes n ON n.id=v.node_id
    WHERE d.id=NEW.document_id AND d.work_id=n.work_id
  ) THEN RAISE(ABORT,'edit session document and variant must belong to same work') END;
END;

CREATE TRIGGER trg_edit_session_base_revision_scope
BEFORE INSERT ON edit_sessions
WHEN NEW.base_revision_id IS NOT NULL
BEGIN
  SELECT CASE WHEN NOT EXISTS(
    SELECT 1 FROM revisions r WHERE r.id=NEW.base_revision_id
      AND r.project_id=NEW.project_id AND r.environment_id=NEW.environment_id
  ) THEN RAISE(ABORT,'base revision must belong to same project and environment') END;
END;

CREATE TRIGGER trg_edit_session_base_revision_scope_update
BEFORE UPDATE OF base_revision_id ON edit_sessions
WHEN NEW.base_revision_id IS NOT NULL
BEGIN
  SELECT CASE WHEN NOT EXISTS(
    SELECT 1 FROM revisions r WHERE r.id=NEW.base_revision_id
      AND r.project_id=NEW.project_id AND r.environment_id=NEW.environment_id
  ) THEN RAISE(ABORT,'base revision must belong to same project and environment') END;
END;

CREATE TRIGGER trg_edit_session_terminal_status
BEFORE UPDATE OF status ON edit_sessions
WHEN OLD.status IN ('closed','abandoned') AND NEW.status<>OLD.status
BEGIN
  SELECT RAISE(ABORT,'terminal edit session cannot be reopened');
END;

CREATE TABLE edit_operations (
    id TEXT PRIMARY KEY,
    environment_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    transaction_id TEXT NOT NULL,
    operation_group_id TEXT NOT NULL,
    sequence_no INTEGER NOT NULL CHECK(sequence_no>=1),
    target_type TEXT NOT NULL,
    target_id TEXT NOT NULL,
    operation_type TEXT NOT NULL,
    operation_data_json TEXT NOT NULL CHECK(json_valid(operation_data_json)),
    inverse_data_json TEXT CHECK(inverse_data_json IS NULL OR json_valid(inverse_data_json)),
    status TEXT NOT NULL DEFAULT 'applied'
      CHECK(status IN ('applied','undone','redo_applied','superseded')),
    source TEXT NOT NULL DEFAULT 'user' CHECK(source IN ('user','codex','system','migration')),
    command_id TEXT,
    created_at INTEGER NOT NULL,
    UNIQUE(session_id,sequence_no),
    UNIQUE(id,project_id,environment_id),
    UNIQUE(environment_id,project_id,command_id),
    FOREIGN KEY(session_id,project_id,environment_id)
      REFERENCES edit_sessions(id,project_id,environment_id) ON DELETE RESTRICT
);
CREATE INDEX idx_edit_operations_group_sequence
  ON edit_operations(session_id,operation_group_id,sequence_no);
CREATE INDEX idx_edit_operations_project_transaction
  ON edit_operations(project_id,transaction_id);
CREATE INDEX idx_edit_operations_target_created
  ON edit_operations(target_type,target_id,created_at DESC);

CREATE TRIGGER trg_edit_operation_session_open_insert
BEFORE INSERT ON edit_operations
BEGIN
  SELECT CASE WHEN NOT EXISTS(
    SELECT 1 FROM edit_sessions s
    WHERE s.id=NEW.session_id AND s.project_id=NEW.project_id
      AND s.environment_id=NEW.environment_id AND s.status='open'
  ) THEN RAISE(ABORT,'edit operation requires an open session in same project/environment') END;
END;

CREATE TRIGGER trg_edit_operation_group_consistency
BEFORE INSERT ON edit_operations
WHEN EXISTS(
  SELECT 1 FROM edit_operations prior
  WHERE prior.session_id=NEW.session_id AND prior.operation_group_id=NEW.operation_group_id
    AND (prior.transaction_id<>NEW.transaction_id OR prior.project_id<>NEW.project_id
      OR prior.environment_id<>NEW.environment_id)
)
BEGIN
  SELECT RAISE(ABORT,'operation group must share transaction, project and environment');
END;

CREATE TRIGGER trg_edit_operation_sequence_monotonic
BEFORE INSERT ON edit_operations
WHEN NEW.sequence_no<>COALESCE((SELECT MAX(sequence_no)+1 FROM edit_operations WHERE session_id=NEW.session_id),1)
BEGIN
  SELECT RAISE(ABORT,'edit operation sequence must increase by one');
END;

CREATE TABLE save_checkpoints (
    id TEXT PRIMARY KEY,
    environment_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    checkpoint_no INTEGER NOT NULL CHECK(checkpoint_no>=1),
    entity_type TEXT NOT NULL CHECK(entity_type IN ('document','content_variant')),
    entity_id TEXT NOT NULL,
    base_revision INTEGER NOT NULL DEFAULT 1 CHECK(base_revision>=1),
    last_operation_sequence INTEGER NOT NULL DEFAULT 0 CHECK(last_operation_sequence>=0),
    buffer_json TEXT,
    buffer_ref TEXT,
    buffer_hash TEXT NOT NULL CHECK(length(buffer_hash)=64),
    payload_schema_version INTEGER NOT NULL DEFAULT 1 CHECK(payload_schema_version>=1),
    status TEXT NOT NULL DEFAULT 'available'
      CHECK(status IN ('available','consumed','discarded','expired')),
    idempotency_key TEXT,
    recovery_transaction_id TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    consumed_at INTEGER,
    UNIQUE(session_id,checkpoint_no),
    UNIQUE(environment_id,project_id,idempotency_key),
    FOREIGN KEY(session_id,project_id,environment_id)
      REFERENCES edit_sessions(id,project_id,environment_id) ON DELETE RESTRICT,
    CHECK(
      (buffer_json IS NOT NULL AND buffer_ref IS NULL AND json_valid(buffer_json))
      OR (buffer_json IS NULL AND buffer_ref IS NOT NULL AND length(trim(buffer_ref))>0)
    ),
    CHECK(
      (status='consumed' AND consumed_at IS NOT NULL AND recovery_transaction_id IS NOT NULL)
      OR (status<>'consumed' AND consumed_at IS NULL)
    )
);
CREATE INDEX idx_save_checkpoints_session_status_created
  ON save_checkpoints(session_id,status,created_at DESC);
CREATE INDEX idx_save_checkpoints_project_env_created
  ON save_checkpoints(project_id,environment_id,created_at DESC);

CREATE TRIGGER trg_checkpoint_sequence_monotonic
BEFORE INSERT ON save_checkpoints
WHEN NEW.checkpoint_no<>COALESCE((SELECT MAX(checkpoint_no)+1 FROM save_checkpoints WHERE session_id=NEW.session_id),1)
BEGIN
  SELECT RAISE(ABORT,'checkpoint_no must increase by one within session');
END;

CREATE TRIGGER trg_checkpoint_target_matches_session_insert
BEFORE INSERT ON save_checkpoints
BEGIN
  SELECT CASE WHEN NOT EXISTS(
    SELECT 1 FROM edit_sessions s
    WHERE s.id=NEW.session_id AND s.project_id=NEW.project_id
      AND s.environment_id=NEW.environment_id AND s.status='open'
      AND ((NEW.entity_type='document' AND s.document_id=NEW.entity_id)
        OR (NEW.entity_type='content_variant' AND s.variant_id=NEW.entity_id))
  ) THEN RAISE(ABORT,'checkpoint target must match an open session target') END;
END;

CREATE TRIGGER trg_checkpoint_state_transition
BEFORE UPDATE OF status ON save_checkpoints
WHEN NOT (
  OLD.status='available' AND NEW.status IN ('consumed','discarded','expired')
)
AND NEW.status<>OLD.status
BEGIN
  SELECT RAISE(ABORT,'invalid checkpoint status transition');
END;

CREATE TRIGGER trg_checkpoint_payload_immutable_after_consume
BEFORE UPDATE OF buffer_json,buffer_ref,buffer_hash,payload_schema_version,entity_type,entity_id
ON save_checkpoints
WHEN OLD.status='consumed'
BEGIN
  SELECT RAISE(ABORT,'consumed checkpoint payload is immutable');
END;

-- Revision target registration for the entities currently present in the P0 schema.
-- D04-D10 migrations must add equivalent typed registration/lifecycle triggers as
-- their real tables are introduced. No global entity_registry is created.
CREATE TRIGGER trg_revision_subject_project_insert
AFTER INSERT ON projects
BEGIN
  INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
  VALUES('project',NEW.id,NULL,CASE WHEN NEW.deleted_at IS NULL THEN 'active' ELSE 'deleted' END,NEW.created_at,NEW.updated_at)
  ON CONFLICT(subject_type,subject_id) DO UPDATE SET lifecycle_state=excluded.lifecycle_state,updated_at=excluded.updated_at;
END;
CREATE TRIGGER trg_revision_subject_project_lifecycle
AFTER UPDATE OF deleted_at ON projects
BEGIN
  UPDATE revision_subjects SET lifecycle_state=CASE WHEN NEW.deleted_at IS NULL THEN 'active' ELSE 'deleted' END,
    updated_at=NEW.updated_at WHERE subject_type='project' AND subject_id=NEW.id;
END;

CREATE TRIGGER trg_revision_subject_work_insert
AFTER INSERT ON works
BEGIN
  INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
  VALUES('work',NEW.id,NEW.project_id,CASE WHEN NEW.deleted_at IS NULL THEN 'active' ELSE 'deleted' END,NEW.created_at,NEW.updated_at)
  ON CONFLICT(subject_type,subject_id) DO UPDATE SET project_id=excluded.project_id,lifecycle_state=excluded.lifecycle_state,updated_at=excluded.updated_at;
END;
CREATE TRIGGER trg_revision_subject_work_lifecycle
AFTER UPDATE OF deleted_at ON works
BEGIN
  UPDATE revision_subjects SET lifecycle_state=CASE WHEN NEW.deleted_at IS NULL THEN 'active' ELSE 'deleted' END,
    updated_at=NEW.updated_at WHERE subject_type='work' AND subject_id=NEW.id;
END;

CREATE TRIGGER trg_revision_subject_story_node_insert
AFTER INSERT ON story_nodes
BEGIN
  INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
  SELECT 'story_node',NEW.id,w.project_id,CASE WHEN NEW.deleted_at IS NULL THEN 'active' ELSE 'deleted' END,NEW.created_at,NEW.updated_at
  FROM works w WHERE w.id=NEW.work_id
  ON CONFLICT(subject_type,subject_id) DO UPDATE SET project_id=excluded.project_id,lifecycle_state=excluded.lifecycle_state,updated_at=excluded.updated_at;
END;
CREATE TRIGGER trg_revision_subject_story_node_lifecycle
AFTER UPDATE OF deleted_at ON story_nodes
BEGIN
  UPDATE revision_subjects SET lifecycle_state=CASE WHEN NEW.deleted_at IS NULL THEN 'active' ELSE 'deleted' END,
    updated_at=NEW.updated_at WHERE subject_type='story_node' AND subject_id=NEW.id;
END;

CREATE TRIGGER trg_revision_subject_variant_insert
AFTER INSERT ON content_variants
BEGIN
  INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
  SELECT 'content_variant',NEW.id,w.project_id,CASE WHEN NEW.deleted_at IS NULL THEN 'active' ELSE 'deleted' END,NEW.created_at,NEW.updated_at
  FROM story_nodes n JOIN works w ON w.id=n.work_id WHERE n.id=NEW.node_id
  ON CONFLICT(subject_type,subject_id) DO UPDATE SET project_id=excluded.project_id,lifecycle_state=excluded.lifecycle_state,updated_at=excluded.updated_at;
END;
CREATE TRIGGER trg_revision_subject_variant_lifecycle
AFTER UPDATE OF deleted_at ON content_variants
BEGIN
  UPDATE revision_subjects SET lifecycle_state=CASE WHEN NEW.deleted_at IS NULL THEN 'active' ELSE 'deleted' END,
    updated_at=NEW.updated_at WHERE subject_type='content_variant' AND subject_id=NEW.id;
END;

CREATE TRIGGER trg_revision_subject_document_insert
AFTER INSERT ON documents
WHEN NEW.work_id IS NOT NULL
BEGIN
  INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
  SELECT 'document',NEW.id,w.project_id,CASE WHEN NEW.deleted_at IS NULL THEN 'active' ELSE 'deleted' END,NEW.created_at,NEW.updated_at
  FROM works w WHERE w.id=NEW.work_id
  ON CONFLICT(subject_type,subject_id) DO UPDATE SET project_id=excluded.project_id,lifecycle_state=excluded.lifecycle_state,updated_at=excluded.updated_at;
END;
CREATE TRIGGER trg_revision_subject_document_lifecycle
AFTER UPDATE OF deleted_at ON documents
WHEN NEW.work_id IS NOT NULL
BEGIN
  UPDATE revision_subjects SET lifecycle_state=CASE WHEN NEW.deleted_at IS NULL THEN 'active' ELSE 'deleted' END,
    updated_at=NEW.updated_at WHERE subject_type='document' AND subject_id=NEW.id;
END;

CREATE TRIGGER trg_revision_subject_document_unbind_guard
BEFORE UPDATE OF work_id ON documents
WHEN OLD.work_id IS NOT NULL AND NEW.work_id IS NULL
  AND EXISTS(SELECT 1 FROM revisions r WHERE r.subject_type='document' AND r.subject_id=OLD.id)
BEGIN
  SELECT RAISE(ABORT,'cannot unbind a document with revision history from its Work');
END;

CREATE TRIGGER trg_revision_subject_project_scope_immutable
BEFORE UPDATE OF project_id ON revision_subjects
WHEN NEW.project_id IS NOT OLD.project_id
  AND EXISTS(SELECT 1 FROM revisions r WHERE r.subject_type=OLD.subject_type AND r.subject_id=OLD.subject_id)
BEGIN
  SELECT RAISE(ABORT,'revision subject Project scope is immutable after history exists');
END;

CREATE TRIGGER trg_revision_subject_identity_immutable
BEFORE UPDATE OF subject_type,subject_id ON revision_subjects
BEGIN
  SELECT RAISE(ABORT,'revision subject identity is immutable');
END;

CREATE TRIGGER trg_revision_subject_work_project_update
AFTER UPDATE OF project_id ON works
WHEN NEW.project_id<>OLD.project_id
BEGIN
  UPDATE revision_subjects SET project_id=NEW.project_id,updated_at=NEW.updated_at
    WHERE subject_type='work' AND subject_id=NEW.id;
  UPDATE revision_subjects SET project_id=NEW.project_id,updated_at=NEW.updated_at
    WHERE subject_type='story_node' AND subject_id IN (SELECT id FROM story_nodes WHERE work_id=NEW.id);
  UPDATE revision_subjects SET project_id=NEW.project_id,updated_at=NEW.updated_at
    WHERE subject_type='content_variant' AND subject_id IN (
      SELECT v.id FROM content_variants v JOIN story_nodes n ON n.id=v.node_id WHERE n.work_id=NEW.id
    );
  UPDATE revision_subjects SET project_id=NEW.project_id,updated_at=NEW.updated_at
    WHERE subject_type='document' AND subject_id IN (SELECT id FROM documents WHERE work_id=NEW.id);
END;

CREATE TRIGGER trg_revision_subject_story_node_work_update
AFTER UPDATE OF work_id ON story_nodes
WHEN NEW.work_id<>OLD.work_id
BEGIN
  UPDATE revision_subjects SET project_id=(SELECT project_id FROM works WHERE id=NEW.work_id),updated_at=NEW.updated_at
    WHERE subject_type='story_node' AND subject_id=NEW.id;
  UPDATE revision_subjects SET project_id=(SELECT project_id FROM works WHERE id=NEW.work_id),updated_at=NEW.updated_at
    WHERE subject_type='content_variant' AND subject_id IN (SELECT id FROM content_variants WHERE node_id=NEW.id);
END;

CREATE TRIGGER trg_revision_subject_variant_node_update
AFTER UPDATE OF node_id ON content_variants
WHEN NEW.node_id<>OLD.node_id
BEGIN
  UPDATE revision_subjects SET project_id=(
    SELECT w.project_id FROM story_nodes n JOIN works w ON w.id=n.work_id WHERE n.id=NEW.node_id
  ),updated_at=NEW.updated_at
  WHERE subject_type='content_variant' AND subject_id=NEW.id;
END;

CREATE TRIGGER trg_revision_subject_document_work_update
AFTER UPDATE OF work_id ON documents
WHEN NEW.work_id IS NOT OLD.work_id
BEGIN
  DELETE FROM revision_subjects
    WHERE subject_type='document' AND subject_id=NEW.id AND NEW.work_id IS NULL
      AND NOT EXISTS(SELECT 1 FROM revisions r WHERE r.subject_type='document' AND r.subject_id=NEW.id);
  INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
    SELECT 'document',NEW.id,w.project_id,CASE WHEN NEW.deleted_at IS NULL THEN 'active' ELSE 'deleted' END,NEW.created_at,NEW.updated_at
    FROM works w WHERE w.id=NEW.work_id
    ON CONFLICT(subject_type,subject_id) DO UPDATE SET project_id=excluded.project_id,lifecycle_state=excluded.lifecycle_state,updated_at=excluded.updated_at;
END;

CREATE TRIGGER trg_revision_subject_delete_guard
BEFORE DELETE ON revision_subjects
WHEN EXISTS(SELECT 1 FROM revisions r WHERE r.subject_type=OLD.subject_type AND r.subject_id=OLD.subject_id)
BEGIN
  SELECT RAISE(ABORT,'revision subject is retained while revisions exist');
END;

CREATE TRIGGER trg_revision_validate_insert
BEFORE INSERT ON revisions
BEGIN
  SELECT CASE WHEN NEW.integrity_status<>'verified' OR NEW.snapshot_hash IS NULL OR length(NEW.snapshot_hash)<>64
    THEN RAISE(ABORT,'new revision requires verified SHA-256 snapshot hash') END;
  SELECT CASE WHEN NOT EXISTS(
    SELECT 1 FROM projects p WHERE p.id=NEW.project_id AND p.deleted_at IS NULL
  ) THEN RAISE(ABORT,'revision project must be active') END;
  SELECT CASE WHEN NEW.subject_type='work' AND NOT EXISTS(
    SELECT 1 FROM works w WHERE w.id=NEW.subject_id AND w.project_id=NEW.project_id AND w.deleted_at IS NULL
  ) THEN RAISE(ABORT,'revision Work target must be active') END;
  SELECT CASE WHEN NEW.subject_type='story_node' AND NOT EXISTS(
    SELECT 1 FROM story_nodes n JOIN works w ON w.id=n.work_id
    WHERE n.id=NEW.subject_id AND w.project_id=NEW.project_id
      AND n.deleted_at IS NULL AND w.deleted_at IS NULL
  ) THEN RAISE(ABORT,'revision StoryNode target and Work must be active') END;
  SELECT CASE WHEN NEW.subject_type='content_variant' AND NOT EXISTS(
    SELECT 1 FROM content_variants v JOIN story_nodes n ON n.id=v.node_id JOIN works w ON w.id=n.work_id
    WHERE v.id=NEW.subject_id AND w.project_id=NEW.project_id
      AND v.deleted_at IS NULL AND n.deleted_at IS NULL AND w.deleted_at IS NULL
  ) THEN RAISE(ABORT,'revision ContentVariant target and ancestors must be active') END;
  SELECT CASE WHEN NEW.subject_type='document' AND NOT EXISTS(
    SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id
    WHERE d.id=NEW.subject_id AND w.project_id=NEW.project_id
      AND d.deleted_at IS NULL AND w.deleted_at IS NULL
  ) THEN RAISE(ABORT,'revision Document target and Work must be active and project-bound') END;
  SELECT CASE WHEN NOT EXISTS(
    SELECT 1 FROM revision_subjects s
    WHERE s.subject_type=NEW.subject_type AND s.subject_id=NEW.subject_id
      AND s.lifecycle_state='active'
      AND ((NEW.subject_type='project' AND NEW.subject_id=NEW.project_id AND s.project_id IS NULL)
        OR (NEW.subject_type<>'project' AND s.project_id=NEW.project_id))
  ) THEN RAISE(ABORT,'revision subject is missing, inactive, or belongs to another project') END;
  SELECT CASE WHEN NEW.revision_number <> COALESCE((
    SELECT MAX(r.revision_number)+1 FROM revisions r
    WHERE r.subject_type=NEW.subject_type AND r.subject_id=NEW.subject_id
  ),1) THEN RAISE(ABORT,'revision_number must increase monotonically by one') END;
  SELECT CASE WHEN NEW.parent_revision_id IS NOT NULL AND NOT EXISTS(
    SELECT 1 FROM revisions p WHERE p.id=NEW.parent_revision_id
      AND p.subject_type=NEW.subject_type AND p.subject_id=NEW.subject_id
      AND p.project_id=NEW.project_id AND p.environment_id=NEW.environment_id
  ) THEN RAISE(ABORT,'parent revision must belong to same subject, project and environment') END;
END;

-- Legacy snapshots are immutable except for one controlled SHA-256 verification
-- transition. The application computes the real digest and performs this update.
CREATE TRIGGER trg_revision_immutable_update
BEFORE UPDATE ON revisions
WHEN NOT (
  OLD.integrity_status='legacy_unverified'
  AND NEW.integrity_status='verified'
  AND OLD.snapshot_hash IS NULL
  AND NEW.snapshot_hash IS NOT NULL AND length(NEW.snapshot_hash)=64
  AND NEW.id IS OLD.id
  AND NEW.environment_id IS OLD.environment_id
  AND NEW.project_id IS OLD.project_id
  AND NEW.subject_type IS OLD.subject_type
  AND NEW.subject_id IS OLD.subject_id
  AND NEW.revision_number IS OLD.revision_number
  AND NEW.parent_revision_id IS OLD.parent_revision_id
  AND NEW.transaction_id IS OLD.transaction_id
  AND NEW.revision_kind IS OLD.revision_kind
  AND NEW.operation_summary IS OLD.operation_summary
  AND NEW.snapshot_scope IS OLD.snapshot_scope
  AND NEW.snapshot_schema_version IS OLD.snapshot_schema_version
  AND NEW.snapshot_json IS OLD.snapshot_json
  AND NEW.snapshot_ref IS OLD.snapshot_ref
  AND NEW.source IS OLD.source
  AND NEW.created_at IS OLD.created_at
)
BEGIN
  SELECT RAISE(ABORT,'revision is immutable; only legacy snapshot hash verification is permitted');
END;
CREATE TRIGGER trg_revision_no_delete
BEFORE DELETE ON revisions
BEGIN
  SELECT RAISE(ABORT,'revision history is append-only');
END;

-- Migration runner records schema_migrations(version=2, checksum, applied_at,
-- environment/app version) only after this script and post-migration checks succeed.
