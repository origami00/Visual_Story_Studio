CREATE TABLE assets (
    id TEXT PRIMARY KEY NOT NULL CHECK (
        length(id)=36 AND length(replace(id,'-',''))=32 AND
        substr(id,9,1)='-' AND substr(id,14,1)='-' AND
        substr(id,19,1)='-' AND substr(id,24,1)='-' AND
        replace(id,'-','') NOT GLOB '*[^0-9a-f]*'
    ),
    project_id TEXT NOT NULL REFERENCES projects(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    asset_type TEXT NOT NULL CHECK(length(trim(asset_type))>0),
    file_name TEXT NOT NULL CHECK(length(trim(file_name))>0),
    relative_path TEXT NOT NULL COLLATE NOCASE CHECK(substr(relative_path,1,7)='assets/'),
    mime_type TEXT NOT NULL CHECK(length(trim(mime_type))>0),
    file_size INTEGER NOT NULL CHECK(file_size>=0),
    hash TEXT NOT NULL CHECK(length(hash)=64 AND hash NOT GLOB '*[^0-9a-f]*'),
    availability_status TEXT NOT NULL CHECK(
        availability_status IN ('available','missing','hash_mismatch','unverified')
    ),
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json)),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>=1),
    UNIQUE(id,project_id),
    UNIQUE(project_id,relative_path)
) STRICT;


CREATE INDEX idx_assets_project_type_availability
    ON assets(project_id, asset_type, availability_status);
CREATE INDEX idx_assets_project_hash ON assets(project_id, hash);
CREATE INDEX idx_assets_relative_path ON assets(relative_path);
