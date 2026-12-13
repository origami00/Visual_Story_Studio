-- P1-06 advanced atlas. Keep vectors on their original map frame and image version.
CREATE TABLE map_atlases (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    map_id TEXT NOT NULL,
    world_id TEXT,
    asset_id TEXT NOT NULL,
    asset_version_id TEXT NOT NULL,
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 200),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    UNIQUE(id,project_id),
    UNIQUE(map_id,asset_version_id),
    FOREIGN KEY(map_id,project_id) REFERENCES image_maps(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(world_id,project_id) REFERENCES worlds(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(asset_version_id,asset_id,project_id) REFERENCES asset_library_versions(id,asset_id,project_id)
        ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_atlases_project ON map_atlases(project_id,map_id);

CREATE TRIGGER trg_atlas_keep_frame BEFORE UPDATE OF id,project_id,map_id,world_id,asset_id,asset_version_id ON map_atlases
WHEN NEW.id IS NOT OLD.id OR NEW.project_id IS NOT OLD.project_id OR NEW.map_id IS NOT OLD.map_id
  OR NEW.world_id IS NOT OLD.world_id OR NEW.asset_id IS NOT OLD.asset_id OR NEW.asset_version_id IS NOT OLD.asset_version_id
BEGIN
    SELECT RAISE(ABORT,'atlas coordinate frame is immutable');
END;

CREATE TABLE atlas_generations (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    atlas_id TEXT NOT NULL,
    recipe_json TEXT NOT NULL CHECK(json_type(recipe_json)='object'),
    recipe_version INTEGER NOT NULL CHECK(recipe_version>=1),
    candidate_hash TEXT NOT NULL CHECK(length(candidate_hash)=64 AND candidate_hash NOT GLOB '*[^0-9a-f]*'),
    transaction_id TEXT NOT NULL,
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    UNIQUE(id,atlas_id,project_id),
    FOREIGN KEY(atlas_id,project_id) REFERENCES map_atlases(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_atlas_generations_project ON atlas_generations(project_id,atlas_id);

CREATE TABLE atlas_features (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    atlas_id TEXT NOT NULL,
    generation_id TEXT,
    lore_entity_id TEXT,
    feature_type TEXT NOT NULL CHECK(feature_type IN ('continent','island','shoreline','lake','river','road')),
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 200),
    description TEXT NOT NULL DEFAULT '',
    vertices_json TEXT NOT NULL CHECK(json_type(vertices_json)='array' AND json_array_length(vertices_json) BETWEEN 2 AND 512),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    archived_at INTEGER CHECK(archived_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(id,project_id),
    CHECK(feature_type NOT IN ('continent','island','lake') OR json_array_length(vertices_json)>=3),
    FOREIGN KEY(atlas_id,project_id) REFERENCES map_atlases(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(generation_id,atlas_id,project_id) REFERENCES atlas_generations(id,atlas_id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(lore_entity_id,project_id) REFERENCES lore_entities(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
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

CREATE TRIGGER trg_atlas_generation_keep_provenance BEFORE UPDATE ON atlas_generations
BEGIN
    SELECT RAISE(ABORT,'atlas generation provenance is immutable');
END;

CREATE TRIGGER trg_atlas_generation_keep_history BEFORE DELETE ON atlas_generations
BEGIN
    SELECT RAISE(ABORT,'atlas generation history must be retained');
END;
