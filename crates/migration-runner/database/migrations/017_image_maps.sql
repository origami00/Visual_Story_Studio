-- P1-06 image maps. Geometry is written in the pinned image's normalized frame.
CREATE TABLE image_maps (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    world_id TEXT,
    lore_entity_id TEXT,
    asset_id TEXT NOT NULL,
    asset_version_id TEXT NOT NULL,
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 200),
    description TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(id,project_id),
    FOREIGN KEY(world_id,project_id) REFERENCES worlds(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(lore_entity_id,project_id) REFERENCES lore_entities(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(asset_id,project_id) REFERENCES assets(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(asset_version_id,asset_id,project_id) REFERENCES asset_library_versions(id,asset_id,project_id)
        ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_image_maps_world ON image_maps(project_id,world_id);
CREATE INDEX idx_image_maps_asset ON image_maps(asset_id,project_id);

CREATE TABLE image_map_layers (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    map_id TEXT NOT NULL,
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 200),
    sort_order INTEGER NOT NULL CHECK(sort_order>=0),
    visible INTEGER NOT NULL DEFAULT 1 CHECK(visible IN (0,1)),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(id,map_id,project_id),
    UNIQUE(map_id,sort_order),
    FOREIGN KEY(map_id,project_id) REFERENCES image_maps(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_image_layers_project ON image_map_layers(project_id,map_id);

CREATE TABLE image_map_markers (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    map_id TEXT NOT NULL,
    layer_id TEXT NOT NULL,
    lore_entity_id TEXT,
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 200),
    note TEXT NOT NULL DEFAULT '',
    geometry_kind TEXT NOT NULL CHECK(geometry_kind IN ('point','line','area')),
    vertices_json TEXT NOT NULL CHECK(json_type(vertices_json)='array' AND json_array_length(vertices_json)<=512),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    archived_at INTEGER CHECK(archived_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(id,map_id,project_id),
    CHECK((geometry_kind='point' AND json_array_length(vertices_json)=1)
       OR (geometry_kind='line' AND json_array_length(vertices_json)>=2)
       OR (geometry_kind='area' AND json_array_length(vertices_json)>=3)),
    FOREIGN KEY(layer_id,map_id,project_id) REFERENCES image_map_layers(id,map_id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(map_id,project_id) REFERENCES image_maps(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(lore_entity_id,project_id) REFERENCES lore_entities(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_image_markers_layer ON image_map_markers(layer_id,archived_at);
CREATE INDEX idx_image_markers_lore ON image_map_markers(lore_entity_id,project_id) WHERE lore_entity_id IS NOT NULL;

CREATE TABLE image_map_calibrations (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    map_id TEXT NOT NULL,
    old_asset_id TEXT NOT NULL,
    old_asset_version_id TEXT NOT NULL,
    new_asset_id TEXT NOT NULL,
    new_asset_version_id TEXT NOT NULL,
    calibration_json TEXT NOT NULL CHECK(json_type(calibration_json)='object'),
    transaction_id TEXT NOT NULL,
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    CHECK(old_asset_version_id<>new_asset_version_id),
    FOREIGN KEY(map_id,project_id) REFERENCES image_maps(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(old_asset_version_id,old_asset_id,project_id) REFERENCES asset_library_versions(id,asset_id,project_id)
        ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(new_asset_version_id,new_asset_id,project_id) REFERENCES asset_library_versions(id,asset_id,project_id)
        ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_image_calibrations_map ON image_map_calibrations(map_id,created_at);

CREATE TRIGGER trg_image_calibrations_immutable BEFORE UPDATE ON image_map_calibrations
BEGIN
    SELECT RAISE(ABORT, 'image calibration is immutable');
END;

CREATE TRIGGER trg_image_calibrations_keep_history BEFORE DELETE ON image_map_calibrations
BEGIN
    SELECT RAISE(ABORT, 'image calibration history must be retained');
END;
