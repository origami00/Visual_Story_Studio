-- Extend the atlas geometry vocabulary inside the existing Runner transaction.
-- All four original triggers and the lookup index are recreated after the data copy.
CREATE TABLE atlas_features_v022 (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    atlas_id TEXT NOT NULL,
    generation_id TEXT,
    lore_entity_id TEXT,
    feature_type TEXT NOT NULL CONSTRAINT atlas_feature_type CHECK(feature_type IN ('continent','island','shoreline','lake','river','road','terrain','boundary')),
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 200),
    description TEXT NOT NULL DEFAULT '',
    vertices_json TEXT NOT NULL CHECK(json_type(vertices_json)='array' AND json_array_length(vertices_json) BETWEEN 2 AND 512),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    archived_at INTEGER CHECK(archived_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(id,project_id),
    CONSTRAINT atlas_area_vertices CHECK(feature_type NOT IN ('continent','island','lake','terrain') OR json_array_length(vertices_json)>=3),
    FOREIGN KEY(atlas_id,project_id) REFERENCES map_atlases(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(generation_id,atlas_id,project_id) REFERENCES atlas_generations(id,atlas_id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(lore_entity_id,project_id) REFERENCES lore_entities(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
-- Copy the original rows before installing registration triggers. Their D10 subjects,
-- revisions, operations, receipts and registered generation IDs already exist.
INSERT INTO atlas_features_v022 (
    id,project_id,atlas_id,generation_id,lore_entity_id,feature_type,name,description,
    vertices_json,created_at,updated_at,archived_at,revision
)
SELECT id,project_id,atlas_id,generation_id,lore_entity_id,feature_type,name,description,
       vertices_json,created_at,updated_at,archived_at,revision
FROM atlas_features;

DROP TABLE atlas_features;
ALTER TABLE atlas_features_v022 RENAME TO atlas_features;

CREATE INDEX idx_atlas_features_project ON atlas_features(project_id,atlas_id,feature_type,archived_at);

CREATE TRIGGER trg_atlas_feature_register AFTER INSERT ON atlas_features
BEGIN
    INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
    VALUES('atlas_feature',NEW.id,NEW.project_id,CASE WHEN NEW.archived_at IS NULL THEN 'active' ELSE 'archived' END,
        NEW.created_at,NEW.updated_at);
END;

CREATE TRIGGER trg_atlas_feature_state AFTER UPDATE OF archived_at,updated_at ON atlas_features
BEGIN
    UPDATE revision_subjects SET lifecycle_state=CASE WHEN NEW.archived_at IS NULL THEN 'active' ELSE 'archived' END,
        updated_at=NEW.updated_at
    WHERE subject_type='atlas_feature' AND subject_id=NEW.id AND project_id=NEW.project_id;
END;

CREATE TRIGGER trg_atlas_feature_keep_identity BEFORE UPDATE OF id,project_id,atlas_id,generation_id ON atlas_features
WHEN NEW.id IS NOT OLD.id OR NEW.project_id IS NOT OLD.project_id OR NEW.atlas_id IS NOT OLD.atlas_id
  OR NEW.generation_id IS NOT OLD.generation_id
BEGIN
    SELECT RAISE(ABORT,'atlas feature identity and generation are immutable');
END;

CREATE TRIGGER trg_atlas_feature_keep_history BEFORE DELETE ON atlas_features
BEGIN
    SELECT RAISE(ABORT,'atlas feature history must be retained');
END;
