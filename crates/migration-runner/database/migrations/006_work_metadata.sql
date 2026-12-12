-- Visual Story Studio D01/D02. Applied by the Development runner only.
-- Existing works stay active or deleted. Archiving is independent of deletion.
ALTER TABLE works ADD COLUMN archived_at INTEGER
    CHECK (archived_at IS NULL OR (typeof(archived_at)='integer' AND archived_at>=0 AND deleted_at IS NULL));
ALTER TABLE works ADD COLUMN description TEXT NOT NULL DEFAULT '';
ALTER TABLE works ADD COLUMN structure_template_id TEXT
    REFERENCES structure_templates(id) ON UPDATE RESTRICT ON DELETE RESTRICT;
ALTER TABLE works ADD COLUMN revision INTEGER NOT NULL DEFAULT 1
    CHECK (typeof(revision)='integer' AND revision>=1);
ALTER TABLE works ADD COLUMN metadata_json TEXT NOT NULL DEFAULT '{}'
    CHECK (json_valid(metadata_json) AND json_type(metadata_json)='object');
CREATE INDEX idx_works_activity ON works(project_id,archived_at,updated_at DESC,id) WHERE deleted_at IS NULL;
CREATE INDEX idx_works_template ON works(structure_template_id) WHERE structure_template_id IS NOT NULL;

-- A writer can never assign another project's template. A change of template
-- cannot silently reinterpret nodes, even when the old nodes are archived.
CREATE TRIGGER trg_work_template_insert
BEFORE INSERT ON works
WHEN NEW.structure_template_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM structure_templates t WHERE t.id=NEW.structure_template_id
    AND t.project_id=NEW.project_id AND t.deleted_at IS NULL AND t.status='active'
)
BEGIN
    SELECT RAISE(ABORT,'invalid work template');
END;

CREATE TRIGGER trg_work_template_update
BEFORE UPDATE OF structure_template_id,project_id ON works
BEGIN
    SELECT CASE WHEN NEW.structure_template_id IS NOT NULL AND NOT EXISTS (
        SELECT 1 FROM structure_templates t WHERE t.id=NEW.structure_template_id
        AND t.project_id=NEW.project_id AND t.deleted_at IS NULL AND t.status='active'
    ) THEN RAISE(ABORT,'invalid work template') END;
    SELECT CASE WHEN EXISTS (
        SELECT 1 FROM story_nodes n WHERE n.work_id=OLD.id
        AND n.template_id IS NOT NEW.structure_template_id
    ) THEN RAISE(ABORT,'cannot reinterpret story nodes') END;
END;

CREATE TRIGGER trg_template_preserve_work_scope
BEFORE UPDATE OF project_id,deleted_at ON structure_templates
WHEN EXISTS (
    SELECT 1 FROM works w WHERE w.structure_template_id=OLD.id
    AND (NEW.deleted_at IS NOT NULL OR NEW.project_id<>w.project_id)
)
BEGIN
    SELECT RAISE(ABORT,'template still assigned to a work');
END;

CREATE TRIGGER trg_node_bound_template_insert
BEFORE INSERT ON story_nodes
WHEN NOT EXISTS (
    SELECT 1 FROM works w WHERE w.id=NEW.work_id
    AND w.structure_template_id=NEW.template_id AND w.deleted_at IS NULL AND w.archived_at IS NULL
)
BEGIN
    SELECT RAISE(ABORT,'node requires active work and assigned template');
END;

CREATE TRIGGER trg_node_bound_template_update
BEFORE UPDATE OF work_id,template_id ON story_nodes
WHEN NOT EXISTS (
    SELECT 1 FROM works w WHERE w.id=NEW.work_id
    AND w.structure_template_id=NEW.template_id AND w.deleted_at IS NULL AND w.archived_at IS NULL
)
BEGIN
    SELECT RAISE(ABORT,'node requires active work and assigned template');
END;

-- Extend the existing D10 registration in this migration. Keeping the same
-- trigger names and replacing their bodies avoids any ordering dependency.
-- 002 itself stays byte-identical and earlier installations remain unchanged.
DROP TRIGGER trg_revision_subject_work_insert;
CREATE TRIGGER trg_revision_subject_work_insert
AFTER INSERT ON works
BEGIN
    INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
    VALUES('work',NEW.id,NEW.project_id,CASE
        WHEN NEW.deleted_at IS NOT NULL THEN 'deleted'
        WHEN NEW.archived_at IS NOT NULL THEN 'archived' ELSE 'active' END,NEW.created_at,NEW.updated_at)
    ON CONFLICT(subject_type,subject_id) DO UPDATE SET project_id=excluded.project_id,
        lifecycle_state=excluded.lifecycle_state,updated_at=excluded.updated_at;
END;

DROP TRIGGER trg_revision_subject_work_lifecycle;
CREATE TRIGGER trg_revision_subject_work_lifecycle
AFTER UPDATE OF archived_at,deleted_at ON works
BEGIN
    UPDATE revision_subjects SET lifecycle_state=CASE
        WHEN NEW.deleted_at IS NOT NULL THEN 'deleted'
        WHEN NEW.archived_at IS NOT NULL THEN 'archived' ELSE 'active' END,
        updated_at=NEW.updated_at
    WHERE subject_type='work' AND subject_id=NEW.id;
END;
