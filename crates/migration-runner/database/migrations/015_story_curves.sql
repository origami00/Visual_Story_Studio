-- D08: frozen entity dictionary 9 / global architecture 12.4.
-- Coordinator registers this version after approved 006+ migrations. Execute
-- with foreign_keys=ON, recursive_triggers=ON inside BEGIN IMMEDIATE.
-- This is additive DDL. Failure rolls back; after user sampling, recovery must
-- preserve curve rows and immutable snapshots instead of silently downgrading.
ALTER TABLE projects ADD COLUMN curve_revision INTEGER NOT NULL DEFAULT 0
    CHECK(typeof(curve_revision)='integer' AND curve_revision BETWEEN 0 AND 9007199254740991);

CREATE TABLE curve_definitions (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    template_id TEXT,
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 120),
    metric_type TEXT NOT NULL CHECK(length(trim(metric_type)) BETWEEN 1 AND 64),
    description TEXT NOT NULL DEFAULT '',
    scale_min REAL NOT NULL CHECK(scale_min BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308),
    scale_max REAL NOT NULL CHECK(scale_max BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308),
    aggregation_method TEXT NOT NULL CHECK(aggregation_method IN ('mean','weighted_mean','min','max')),
    direction TEXT NOT NULL CHECK(direction IN ('higher','lower','neutral')),
    applicable_level_types_json TEXT NOT NULL DEFAULT '["container","terminal"]'
        CHECK(json_valid(applicable_level_types_json) AND json_type(applicable_level_types_json)='array'
              AND json_array_length(applicable_level_types_json) BETWEEN 1 AND 2),
    is_system INTEGER NOT NULL DEFAULT 0 CHECK(is_system IN (0,1)),
    settings_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(settings_json) AND json_type(settings_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    CHECK(scale_min<scale_max),
    UNIQUE(id,project_id),
    FOREIGN KEY(project_id) REFERENCES projects(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(template_id,project_id) REFERENCES structure_templates(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_curve_definitions_metric ON curve_definitions(project_id,metric_type,deleted_at);
CREATE UNIQUE INDEX uq_curve_definition_global_name ON curve_definitions(project_id,name)
    WHERE template_id IS NULL AND deleted_at IS NULL;
CREATE UNIQUE INDEX uq_curve_definition_template_name ON curve_definitions(project_id,template_id,name)
    WHERE template_id IS NOT NULL AND deleted_at IS NULL;

CREATE TABLE curve_series (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    work_id TEXT NOT NULL,
    parent_node_id TEXT NOT NULL,
    curve_definition_id TEXT NOT NULL,
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 120),
    settings_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(settings_json) AND json_type(settings_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(id,work_id),
    UNIQUE(id,project_id),
    FOREIGN KEY(work_id,project_id) REFERENCES works(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(parent_node_id,work_id) REFERENCES story_nodes(id,work_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(curve_definition_id,project_id) REFERENCES curve_definitions(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX uq_curve_series_name ON curve_series(work_id,parent_node_id,curve_definition_id,name)
    WHERE deleted_at IS NULL;
CREATE INDEX idx_curve_series_parent ON curve_series(work_id,parent_node_id,deleted_at);
CREATE INDEX idx_curve_series_definition ON curve_series(curve_definition_id);

CREATE TABLE curve_points (
    id TEXT PRIMARY KEY NOT NULL,
    series_id TEXT NOT NULL,
    work_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    value REAL NOT NULL CHECK(value BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308),
    weight REAL NOT NULL DEFAULT 1 CHECK(weight>0 AND weight<=1.7976931348623157e308),
    source_type TEXT NOT NULL CHECK(source_type IN ('manual','derived','imported')),
    locked INTEGER NOT NULL DEFAULT 0 CHECK(locked IN (0,1)),
    annotation TEXT NOT NULL DEFAULT '',
    is_turning_point INTEGER NOT NULL DEFAULT 0 CHECK(is_turning_point IN (0,1)),
    -- An automatic candidate never replaces an authored score. The effective
    -- value remains in value; its separately retained candidate and provenance
    -- can be inspected even when the manual value is locked.
    derived_value REAL CHECK(derived_value BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308),
    derivation_json TEXT CHECK(json_valid(derivation_json) AND json_type(derivation_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    CHECK((derived_value IS NULL)=(derivation_json IS NULL)),
    CHECK(source_type<>'derived' OR (locked=0 AND derived_value IS NOT NULL AND value=derived_value)),
    UNIQUE(series_id,node_id),
    FOREIGN KEY(series_id,work_id) REFERENCES curve_series(id,work_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(node_id,work_id) REFERENCES story_nodes(id,work_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_curve_points_node ON curve_points(node_id);

CREATE TRIGGER trg_curve_series_scope_insert BEFORE INSERT ON curve_series BEGIN
    SELECT CASE WHEN NOT EXISTS (
        SELECT 1 FROM works w JOIN story_nodes n ON n.work_id=w.id
        JOIN curve_definitions d ON d.project_id=w.project_id
        WHERE w.id=NEW.work_id AND w.project_id=NEW.project_id AND w.deleted_at IS NULL
          AND n.id=NEW.parent_node_id AND d.id=NEW.curve_definition_id AND d.deleted_at IS NULL
          AND (d.template_id IS NULL OR d.template_id=n.template_id)
    ) THEN RAISE(ABORT,'curve series scope mismatch') END;
END;
CREATE TRIGGER trg_curve_series_scope_update BEFORE UPDATE OF project_id,work_id,parent_node_id,curve_definition_id ON curve_series BEGIN
    SELECT CASE WHEN NOT EXISTS (
        SELECT 1 FROM works w JOIN story_nodes n ON n.work_id=w.id
        JOIN curve_definitions d ON d.project_id=w.project_id
        WHERE w.id=NEW.work_id AND w.project_id=NEW.project_id AND w.deleted_at IS NULL
          AND n.id=NEW.parent_node_id AND d.id=NEW.curve_definition_id AND d.deleted_at IS NULL
          AND (d.template_id IS NULL OR d.template_id=n.template_id)
    ) OR EXISTS (
        SELECT 1 FROM curve_points p JOIN story_nodes n ON n.id=p.node_id
        WHERE p.series_id=OLD.id AND (n.parent_id IS NOT NEW.parent_node_id OR n.work_id<>NEW.work_id)
    ) THEN RAISE(ABORT,'curve series scope mismatch') END;
END;

CREATE TRIGGER trg_curve_point_scope_insert BEFORE INSERT ON curve_points BEGIN
    SELECT CASE WHEN NOT EXISTS (
        SELECT 1 FROM curve_series s JOIN curve_definitions d ON d.id=s.curve_definition_id
        JOIN story_nodes n ON n.work_id=s.work_id AND n.parent_id=s.parent_node_id
        JOIN structure_levels l ON l.id=n.level_id AND l.template_id=n.template_id
        WHERE s.id=NEW.series_id AND s.work_id=NEW.work_id AND n.id=NEW.node_id
          AND NEW.value BETWEEN d.scale_min AND d.scale_max
          AND (NEW.derived_value IS NULL OR NEW.derived_value BETWEEN d.scale_min AND d.scale_max)
          AND EXISTS(SELECT 1 FROM json_each(d.applicable_level_types_json) WHERE value=l.node_type)
    ) THEN RAISE(ABORT,'curve point must sample an in-range direct child') END;
END;
CREATE TRIGGER trg_curve_point_scope_update BEFORE UPDATE OF series_id,work_id,node_id,value,derived_value ON curve_points BEGIN
    SELECT CASE WHEN NOT EXISTS (
        SELECT 1 FROM curve_series s JOIN curve_definitions d ON d.id=s.curve_definition_id
        JOIN story_nodes n ON n.work_id=s.work_id AND n.parent_id=s.parent_node_id
        JOIN structure_levels l ON l.id=n.level_id AND l.template_id=n.template_id
        WHERE s.id=NEW.series_id AND s.work_id=NEW.work_id AND n.id=NEW.node_id
          AND NEW.value BETWEEN d.scale_min AND d.scale_max
          AND (NEW.derived_value IS NULL OR NEW.derived_value BETWEEN d.scale_min AND d.scale_max)
          AND EXISTS(SELECT 1 FROM json_each(d.applicable_level_types_json) WHERE value=l.node_type)
    ) THEN RAISE(ABORT,'curve point must sample an in-range direct child') END;
END;

CREATE TRIGGER trg_curve_definition_preserve_samples BEFORE UPDATE OF project_id,template_id,scale_min,scale_max,applicable_level_types_json ON curve_definitions BEGIN
    SELECT CASE WHEN EXISTS (
        SELECT 1 FROM curve_series s JOIN story_nodes parent ON parent.id=s.parent_node_id
        WHERE s.curve_definition_id=OLD.id AND (s.project_id<>NEW.project_id
          OR (NEW.template_id IS NOT NULL AND NEW.template_id<>parent.template_id))
    ) OR EXISTS (
        SELECT 1 FROM curve_points p JOIN curve_series s ON s.id=p.series_id
        JOIN story_nodes n ON n.id=p.node_id JOIN structure_levels l ON l.id=n.level_id
        WHERE s.curve_definition_id=OLD.id AND (p.value NOT BETWEEN NEW.scale_min AND NEW.scale_max
          OR (p.derived_value IS NOT NULL AND p.derived_value NOT BETWEEN NEW.scale_min AND NEW.scale_max)
          OR NOT EXISTS(SELECT 1 FROM json_each(NEW.applicable_level_types_json) WHERE value=l.node_type))
    ) THEN RAISE(ABORT,'curve definition change would invalidate existing samples') END;
END;

CREATE TRIGGER trg_curve_preserve_node_scope BEFORE UPDATE OF parent_id,work_id,template_id,level_id ON story_nodes BEGIN
    SELECT CASE WHEN EXISTS (
        SELECT 1 FROM curve_points p JOIN curve_series s ON s.id=p.series_id
        JOIN curve_definitions d ON d.id=s.curve_definition_id JOIN structure_levels l ON l.id=NEW.level_id
        WHERE p.node_id=OLD.id AND (NEW.work_id<>p.work_id OR NEW.parent_id IS NOT s.parent_node_id
          OR (d.template_id IS NOT NULL AND NEW.template_id<>d.template_id)
          OR NOT EXISTS(SELECT 1 FROM json_each(d.applicable_level_types_json) WHERE value=l.node_type))
    ) OR EXISTS (
        SELECT 1 FROM curve_series s JOIN curve_definitions d ON d.id=s.curve_definition_id
        WHERE s.parent_node_id=OLD.id AND (NEW.work_id<>s.work_id
          OR (d.template_id IS NOT NULL AND NEW.template_id<>d.template_id))
    ) THEN RAISE(ABORT,'remove curve samples before changing node ownership or parent') END;
END;

-- Lifecycle operations must handle their owned samples before hiding the
-- owning definition/series. Preserve history rather than creating an unreadable
-- live projection with visible points and an invisible owner.
CREATE TRIGGER trg_curve_definition_archive_guard BEFORE UPDATE OF deleted_at ON curve_definitions
WHEN NEW.deleted_at IS NOT NULL AND EXISTS(SELECT 1 FROM curve_series WHERE curve_definition_id=OLD.id AND deleted_at IS NULL)
BEGIN SELECT RAISE(ABORT,'curve definition still has active series'); END;
CREATE TRIGGER trg_curve_series_archive_guard BEFORE UPDATE OF deleted_at ON curve_series
WHEN NEW.deleted_at IS NOT NULL AND EXISTS(SELECT 1 FROM curve_points WHERE series_id=OLD.id)
BEGIN SELECT RAISE(ABORT,'remove curve samples before archiving their series'); END;
CREATE TRIGGER trg_curve_template_scope_guard BEFORE UPDATE OF project_id,deleted_at ON structure_templates
WHEN EXISTS(SELECT 1 FROM curve_definitions d WHERE d.template_id=OLD.id AND d.deleted_at IS NULL
    AND (NEW.project_id<>d.project_id OR NEW.deleted_at IS NOT NULL))
BEGIN SELECT RAISE(ABORT,'template still owns active curve definitions'); END;
