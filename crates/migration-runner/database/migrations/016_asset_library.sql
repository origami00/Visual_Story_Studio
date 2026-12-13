-- 005 assets remain the sole inventory of project files. Library rows describe
-- the user's asset identity and immutable versions of those file rows.
ALTER TABLE projects ADD COLUMN asset_library_revision INTEGER NOT NULL DEFAULT 0
    CHECK(asset_library_revision BETWEEN 0 AND 9007199254740991);

CREATE TABLE asset_library_items (
    asset_id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    title TEXT NOT NULL CHECK(length(trim(title)) BETWEEN 1 AND 256),
    description TEXT NOT NULL DEFAULT '' CHECK(length(description)<=20000),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    UNIQUE(asset_id,project_id),
    FOREIGN KEY(asset_id,project_id) REFERENCES assets(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;

CREATE TABLE asset_library_versions (
    id TEXT PRIMARY KEY NOT NULL,
    asset_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    file_asset_id TEXT NOT NULL,
    version_no INTEGER NOT NULL CHECK(version_no BETWEEN 1 AND 9007199254740991),
    source_name TEXT NOT NULL CHECK(length(trim(source_name)) BETWEEN 1 AND 256),
    width INTEGER CHECK(width BETWEEN 1 AND 8192),
    height INTEGER CHECK(height BETWEEN 1 AND 8192),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    CHECK((width IS NULL)=(height IS NULL)),
    UNIQUE(id,asset_id,project_id),
    UNIQUE(asset_id,version_no),
    UNIQUE(asset_id,file_asset_id),
    FOREIGN KEY(asset_id,project_id) REFERENCES asset_library_items(asset_id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(file_asset_id,project_id) REFERENCES assets(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_asset_library_versions_file ON asset_library_versions(file_asset_id,project_id);

INSERT INTO asset_library_items(asset_id,project_id,title,created_at,updated_at)
SELECT id,project_id,substr(trim(file_name),1,256),created_at,updated_at FROM assets WHERE deleted_at IS NULL;
INSERT INTO asset_library_versions(id,asset_id,project_id,file_asset_id,version_no,source_name,created_at)
SELECT id,id,project_id,id,1,substr(trim(file_name),1,256),created_at FROM assets WHERE deleted_at IS NULL;

CREATE TABLE asset_work_links (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    asset_id TEXT NOT NULL,
    work_id TEXT NOT NULL,
    usage_role TEXT NOT NULL CHECK(length(trim(usage_role)) BETWEEN 1 AND 100),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    FOREIGN KEY(asset_id,project_id) REFERENCES asset_library_items(asset_id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(work_id,project_id) REFERENCES works(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX idx_asset_work_active ON asset_work_links(asset_id,work_id,usage_role) WHERE deleted_at IS NULL;

CREATE TABLE asset_document_links (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    asset_id TEXT NOT NULL,
    work_id TEXT NOT NULL,
    document_id TEXT NOT NULL,
    usage_role TEXT NOT NULL CHECK(length(trim(usage_role)) BETWEEN 1 AND 100),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    FOREIGN KEY(asset_id,project_id) REFERENCES asset_library_items(asset_id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(work_id,project_id) REFERENCES works(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(document_id,work_id) REFERENCES documents(id,work_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX idx_asset_document_active ON asset_document_links(asset_id,document_id,usage_role) WHERE deleted_at IS NULL;

CREATE TRIGGER trg_asset_version_no_update BEFORE UPDATE ON asset_library_versions
BEGIN SELECT RAISE(ABORT,'asset versions are immutable'); END;
CREATE TRIGGER trg_asset_version_no_delete BEFORE DELETE ON asset_library_versions
BEGIN SELECT RAISE(ABORT,'asset versions are retained'); END;
CREATE TRIGGER trg_asset_version_bytes_keep_identity BEFORE UPDATE ON assets
WHEN EXISTS(SELECT 1 FROM asset_library_versions WHERE file_asset_id=OLD.id AND project_id=OLD.project_id)
AND (NEW.id IS NOT OLD.id OR NEW.project_id IS NOT OLD.project_id OR NEW.relative_path IS NOT OLD.relative_path
 OR NEW.asset_type IS NOT OLD.asset_type OR NEW.mime_type IS NOT OLD.mime_type OR NEW.file_size IS NOT OLD.file_size
 OR NEW.hash IS NOT OLD.hash OR NEW.deleted_at IS NOT OLD.deleted_at)
BEGIN SELECT RAISE(ABORT,'asset version file identity is immutable'); END;
