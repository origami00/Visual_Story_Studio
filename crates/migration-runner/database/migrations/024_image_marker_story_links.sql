-- ADR-006. A map marker may be reused across several works and events.
-- Retain every confirmed association and retire it without deleting a target.
-- The marker scope is independent of the raster version, so recalibration
-- preserves author-entered geography and all of its references.

CREATE TABLE image_marker_story_node_links (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    marker_id TEXT NOT NULL,
    map_id TEXT NOT NULL,
    work_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    target_revision INTEGER NOT NULL CHECK(target_revision BETWEEN 1 AND 9007199254740991),
    usage_role TEXT NOT NULL CHECK(length(trim(usage_role)) BETWEEN 1 AND 100),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    FOREIGN KEY(marker_id,map_id,project_id) REFERENCES image_map_markers(id,map_id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(work_id,project_id) REFERENCES works(id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(node_id,work_id) REFERENCES story_nodes(id,work_id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX uq_image_marker_story_node_links ON image_marker_story_node_links(marker_id,map_id,node_id,usage_role) WHERE deleted_at IS NULL;
CREATE INDEX idx_image_marker_story_node_links_target ON image_marker_story_node_links(node_id,project_id,deleted_at);
CREATE INDEX idx_image_marker_story_node_links_marker ON image_marker_story_node_links(marker_id,map_id,project_id);

CREATE TRIGGER trg_image_marker_story_node_links_no_retarget
BEFORE UPDATE ON image_marker_story_node_links
WHEN OLD.deleted_at IS NOT NULL OR NEW.deleted_at IS NULL OR NEW.id<>OLD.id
 OR NEW.project_id<>OLD.project_id OR NEW.marker_id<>OLD.marker_id OR NEW.map_id<>OLD.map_id
 OR NEW.node_id<>OLD.node_id OR NEW.work_id<>OLD.work_id OR NEW.target_revision<>OLD.target_revision
 OR NEW.usage_role<>OLD.usage_role OR NEW.created_at<>OLD.created_at
BEGIN SELECT RAISE(ABORT,'only explicit relationship retirement is allowed'); END;
CREATE TRIGGER trg_image_marker_story_node_links_retain BEFORE DELETE ON image_marker_story_node_links
BEGIN SELECT RAISE(ABORT,'geographic reference evidence is retained'); END;

CREATE TABLE image_marker_story_event_links (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    marker_id TEXT NOT NULL,
    map_id TEXT NOT NULL,
    event_id TEXT NOT NULL,
    target_revision INTEGER NOT NULL CHECK(target_revision BETWEEN 1 AND 9007199254740991),
    usage_role TEXT NOT NULL CHECK(length(trim(usage_role)) BETWEEN 1 AND 100),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    FOREIGN KEY(marker_id,map_id,project_id) REFERENCES image_map_markers(id,map_id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(event_id,project_id) REFERENCES story_events(id,project_id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX uq_image_marker_story_event_links ON image_marker_story_event_links(marker_id,map_id,event_id,usage_role) WHERE deleted_at IS NULL;
CREATE INDEX idx_image_marker_story_event_links_target ON image_marker_story_event_links(event_id,project_id,deleted_at);
CREATE INDEX idx_image_marker_story_event_links_marker ON image_marker_story_event_links(marker_id,map_id,project_id);

CREATE TRIGGER trg_image_marker_story_event_links_no_retarget
BEFORE UPDATE ON image_marker_story_event_links
WHEN OLD.deleted_at IS NOT NULL OR NEW.deleted_at IS NULL OR NEW.id<>OLD.id
 OR NEW.project_id<>OLD.project_id OR NEW.marker_id<>OLD.marker_id OR NEW.map_id<>OLD.map_id
 OR NEW.event_id<>OLD.event_id OR NEW.target_revision<>OLD.target_revision
 OR NEW.usage_role<>OLD.usage_role OR NEW.created_at<>OLD.created_at
BEGIN SELECT RAISE(ABORT,'only explicit relationship retirement is allowed'); END;
CREATE TRIGGER trg_image_marker_story_event_links_retain BEFORE DELETE ON image_marker_story_event_links
BEGIN SELECT RAISE(ABORT,'geographic reference evidence is retained'); END;

CREATE TABLE image_marker_character_links (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    marker_id TEXT NOT NULL,
    map_id TEXT NOT NULL,
    character_id TEXT NOT NULL,
    target_revision INTEGER NOT NULL CHECK(target_revision BETWEEN 1 AND 9007199254740991),
    usage_role TEXT NOT NULL CHECK(length(trim(usage_role)) BETWEEN 1 AND 100),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    FOREIGN KEY(marker_id,map_id,project_id) REFERENCES image_map_markers(id,map_id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(character_id,project_id) REFERENCES characters(id,project_id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX uq_image_marker_character_links ON image_marker_character_links(marker_id,map_id,character_id,usage_role) WHERE deleted_at IS NULL;
CREATE INDEX idx_image_marker_character_links_target ON image_marker_character_links(character_id,project_id,deleted_at);
CREATE INDEX idx_image_marker_character_links_marker ON image_marker_character_links(marker_id,map_id,project_id);

CREATE TRIGGER trg_image_marker_character_links_no_retarget
BEFORE UPDATE ON image_marker_character_links
WHEN OLD.deleted_at IS NOT NULL OR NEW.deleted_at IS NULL OR NEW.id<>OLD.id
 OR NEW.project_id<>OLD.project_id OR NEW.marker_id<>OLD.marker_id OR NEW.map_id<>OLD.map_id
 OR NEW.character_id<>OLD.character_id OR NEW.target_revision<>OLD.target_revision
 OR NEW.usage_role<>OLD.usage_role OR NEW.created_at<>OLD.created_at
BEGIN SELECT RAISE(ABORT,'only explicit relationship retirement is allowed'); END;
CREATE TRIGGER trg_image_marker_character_links_retain BEFORE DELETE ON image_marker_character_links
BEGIN SELECT RAISE(ABORT,'geographic reference evidence is retained'); END;
