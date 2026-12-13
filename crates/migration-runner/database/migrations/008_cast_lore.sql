-- D06. Apply through the migration runner after D04 canonical events.
-- This adds tables to the project database. Existing project rows need no backfill.

CREATE TABLE characters (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT,
    name TEXT NOT NULL CHECK(length(trim(name)) > 0),
    character_type TEXT NOT NULL CHECK(length(trim(character_type)) > 0),
    description TEXT NOT NULL DEFAULT '',
    profile_document_id TEXT,
    profile_document_work_id TEXT,
    cover_asset_id TEXT,
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_type(metadata_json) = 'object'),
    status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('draft', 'active', 'archived')),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL CHECK(updated_at >= created_at),
    deleted_at INTEGER CHECK(deleted_at >= created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    CHECK((profile_document_id IS NULL) = (profile_document_work_id IS NULL)),
    UNIQUE(id, project_id),
    FOREIGN KEY(profile_document_id, profile_document_work_id) REFERENCES documents(id, work_id) ON DELETE RESTRICT,
    FOREIGN KEY(profile_document_work_id, project_id) REFERENCES works(id, project_id) ON DELETE RESTRICT,
    FOREIGN KEY(cover_asset_id, project_id) REFERENCES assets(id, project_id) ON DELETE RESTRICT
) STRICT;

CREATE INDEX idx_characters_project_status ON characters(project_id, status, deleted_at);
CREATE INDEX idx_characters_project_name ON characters(project_id, name);
CREATE INDEX idx_characters_profile_document ON characters(profile_document_id, profile_document_work_id)
    WHERE profile_document_id IS NOT NULL;
CREATE INDEX idx_characters_cover_asset ON characters(cover_asset_id, project_id) WHERE cover_asset_id IS NOT NULL;

CREATE TABLE character_work_links (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    character_id TEXT NOT NULL,
    work_id TEXT NOT NULL,
    usage_role TEXT NOT NULL CHECK(length(trim(usage_role)) > 0),
    display_name TEXT CHECK(length(trim(display_name)) > 0),
    role_description TEXT NOT NULL DEFAULT '',
    local_profile_override_json TEXT NOT NULL DEFAULT '{}' CHECK(json_type(local_profile_override_json) = 'object'),
    status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active', 'archived')),
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_type(metadata_json) = 'object'),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL CHECK(updated_at >= created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(character_id, work_id),
    UNIQUE(id, project_id),
    FOREIGN KEY(character_id, project_id) REFERENCES characters(id, project_id) ON DELETE RESTRICT,
    FOREIGN KEY(work_id, project_id) REFERENCES works(id, project_id) ON DELETE RESTRICT
) STRICT;

CREATE INDEX idx_character_work_links_work_status ON character_work_links(work_id, status);
CREATE INDEX idx_character_work_links_project ON character_work_links(project_id);

-- An optional start is inclusive; a recorded end is exclusive. The boundaries
-- name events, without implying an ordering for incomparable event times.
CREATE TABLE character_relations (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    source_character_id TEXT NOT NULL,
    target_character_id TEXT NOT NULL,
    relation_type TEXT NOT NULL CHECK(length(trim(relation_type)) > 0),
    description TEXT NOT NULL DEFAULT '',
    valid_from_event_id TEXT,
    valid_to_event_id TEXT,
    status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active', 'ended')),
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_type(metadata_json) = 'object'),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL CHECK(updated_at >= created_at),
    UNIQUE(id, project_id),
    CHECK(source_character_id <> target_character_id),
    CHECK((status = 'ended') = (valid_to_event_id IS NOT NULL)),
    CHECK(valid_from_event_id IS NULL OR valid_to_event_id IS NULL OR valid_from_event_id <> valid_to_event_id),
    FOREIGN KEY(source_character_id, project_id) REFERENCES characters(id, project_id) ON DELETE RESTRICT,
    FOREIGN KEY(target_character_id, project_id) REFERENCES characters(id, project_id) ON DELETE RESTRICT,
    FOREIGN KEY(valid_from_event_id, project_id) REFERENCES story_events(id, project_id) ON DELETE RESTRICT,
    FOREIGN KEY(valid_to_event_id, project_id) REFERENCES story_events(id, project_id) ON DELETE RESTRICT
) STRICT;

CREATE INDEX idx_character_relations_project ON character_relations(project_id);
CREATE INDEX idx_character_relations_source ON character_relations(source_character_id, relation_type);
CREATE INDEX idx_character_relations_target ON character_relations(target_character_id, relation_type);
CREATE INDEX idx_character_relations_start ON character_relations(valid_from_event_id) WHERE valid_from_event_id IS NOT NULL;
CREATE INDEX idx_character_relations_end ON character_relations(valid_to_event_id) WHERE valid_to_event_id IS NOT NULL;

CREATE TRIGGER trg_character_relation_preserve_facts
BEFORE UPDATE ON character_relations
WHEN OLD.id IS NOT NEW.id
  OR OLD.project_id IS NOT NEW.project_id
  OR OLD.source_character_id IS NOT NEW.source_character_id
  OR OLD.target_character_id IS NOT NEW.target_character_id
  OR OLD.relation_type IS NOT NEW.relation_type
  OR OLD.description IS NOT NEW.description
  OR OLD.valid_from_event_id IS NOT NEW.valid_from_event_id
  OR OLD.created_at IS NOT NEW.created_at
  OR (OLD.status = 'ended' AND (NEW.status IS NOT OLD.status OR NEW.valid_to_event_id IS NOT OLD.valid_to_event_id))
BEGIN
    SELECT RAISE(ABORT, 'character relation facts are immutable');
END;

CREATE TRIGGER trg_character_register_subject
AFTER INSERT ON characters
BEGIN
    INSERT INTO revision_subjects(subject_type, subject_id, project_id, lifecycle_state, registered_at, updated_at)
    VALUES('character', NEW.id, NEW.project_id, CASE
        WHEN NEW.deleted_at IS NOT NULL THEN 'deleted'
        WHEN NEW.status = 'archived' THEN 'archived' ELSE 'active' END, NEW.created_at, NEW.updated_at);
END;

CREATE TRIGGER trg_character_subject_state
AFTER UPDATE OF status, deleted_at, updated_at ON characters
BEGIN
    UPDATE revision_subjects SET lifecycle_state=CASE
        WHEN NEW.deleted_at IS NOT NULL THEN 'deleted'
        WHEN NEW.status = 'archived' THEN 'archived' ELSE 'active' END, updated_at=NEW.updated_at
    WHERE subject_type='character' AND subject_id=NEW.id AND project_id=NEW.project_id;
END;

CREATE TRIGGER trg_character_keep_identity
BEFORE UPDATE OF id, project_id ON characters
WHEN NEW.id IS NOT OLD.id OR NEW.project_id IS NOT OLD.project_id
BEGIN
    SELECT RAISE(ABORT, 'canonical character identity is immutable');
END;

CREATE TRIGGER trg_character_keep_history
BEFORE DELETE ON characters
BEGIN
    SELECT RAISE(ABORT, 'canonical character history must be preserved');
END;

CREATE TRIGGER trg_character_work_link_keep_identity
BEFORE UPDATE OF id, project_id, character_id, work_id ON character_work_links
WHEN NEW.id IS NOT OLD.id OR NEW.project_id IS NOT OLD.project_id
  OR NEW.character_id IS NOT OLD.character_id OR NEW.work_id IS NOT OLD.work_id
BEGIN
    SELECT RAISE(ABORT, 'character appearance identity is immutable');
END;

CREATE TRIGGER trg_character_work_link_keep_history
BEFORE DELETE ON character_work_links
BEGIN
    SELECT RAISE(ABORT, 'character appearance history must be preserved');
END;

CREATE TRIGGER trg_character_relation_keep_history
BEFORE DELETE ON character_relations
BEGIN
    SELECT RAISE(ABORT, 'character relation history must be preserved');
END;
