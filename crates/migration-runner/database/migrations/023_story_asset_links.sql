-- ADR-006. Keep 016 logical references intact. New references address a
-- particular immutable file version and one typed project-owned target.
-- Unlinking retires the relationship. It never mutates the file or its owner.

CREATE TABLE asset_story_node_links (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    asset_id TEXT NOT NULL,
    version_id TEXT NOT NULL,
    work_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    target_revision INTEGER NOT NULL CHECK(target_revision BETWEEN 1 AND 9007199254740991),
    usage_role TEXT NOT NULL CHECK(length(trim(usage_role)) BETWEEN 1 AND 100),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    FOREIGN KEY(version_id,asset_id,project_id) REFERENCES asset_library_versions(id,asset_id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(work_id,project_id) REFERENCES works(id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(node_id,work_id) REFERENCES story_nodes(id,work_id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX uq_asset_story_node_links ON asset_story_node_links(asset_id,version_id,node_id,usage_role) WHERE deleted_at IS NULL;
CREATE INDEX idx_asset_story_node_links_target ON asset_story_node_links(node_id,project_id,deleted_at);
CREATE INDEX idx_asset_story_node_links_version ON asset_story_node_links(version_id,asset_id,project_id);

CREATE TRIGGER trg_asset_story_node_links_no_retarget
BEFORE UPDATE ON asset_story_node_links
WHEN OLD.deleted_at IS NOT NULL OR NEW.deleted_at IS NULL OR NEW.id<>OLD.id
 OR NEW.project_id<>OLD.project_id OR NEW.asset_id<>OLD.asset_id OR NEW.version_id<>OLD.version_id
 OR NEW.node_id<>OLD.node_id OR NEW.work_id<>OLD.work_id OR NEW.target_revision<>OLD.target_revision
 OR NEW.usage_role<>OLD.usage_role OR NEW.created_at<>OLD.created_at
BEGIN SELECT RAISE(ABORT,'only explicit relationship retirement is allowed'); END;
CREATE TRIGGER trg_asset_story_node_links_retain BEFORE DELETE ON asset_story_node_links
BEGIN SELECT RAISE(ABORT,'asset link evidence is retained'); END;

CREATE TABLE asset_story_event_links (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    asset_id TEXT NOT NULL,
    version_id TEXT NOT NULL,
    event_id TEXT NOT NULL,
    target_revision INTEGER NOT NULL CHECK(target_revision BETWEEN 1 AND 9007199254740991),
    usage_role TEXT NOT NULL CHECK(length(trim(usage_role)) BETWEEN 1 AND 100),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    FOREIGN KEY(version_id,asset_id,project_id) REFERENCES asset_library_versions(id,asset_id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(event_id,project_id) REFERENCES story_events(id,project_id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX uq_asset_story_event_links ON asset_story_event_links(asset_id,version_id,event_id,usage_role) WHERE deleted_at IS NULL;
CREATE INDEX idx_asset_story_event_links_target ON asset_story_event_links(event_id,project_id,deleted_at);
CREATE INDEX idx_asset_story_event_links_version ON asset_story_event_links(version_id,asset_id,project_id);

CREATE TRIGGER trg_asset_story_event_links_no_retarget
BEFORE UPDATE ON asset_story_event_links
WHEN OLD.deleted_at IS NOT NULL OR NEW.deleted_at IS NULL OR NEW.id<>OLD.id
 OR NEW.project_id<>OLD.project_id OR NEW.asset_id<>OLD.asset_id OR NEW.version_id<>OLD.version_id
 OR NEW.event_id<>OLD.event_id OR NEW.target_revision<>OLD.target_revision
 OR NEW.usage_role<>OLD.usage_role OR NEW.created_at<>OLD.created_at
BEGIN SELECT RAISE(ABORT,'only explicit relationship retirement is allowed'); END;
CREATE TRIGGER trg_asset_story_event_links_retain BEFORE DELETE ON asset_story_event_links
BEGIN SELECT RAISE(ABORT,'asset link evidence is retained'); END;

CREATE TABLE asset_character_links (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    asset_id TEXT NOT NULL,
    version_id TEXT NOT NULL,
    character_id TEXT NOT NULL,
    target_revision INTEGER NOT NULL CHECK(target_revision BETWEEN 1 AND 9007199254740991),
    usage_role TEXT NOT NULL CHECK(length(trim(usage_role)) BETWEEN 1 AND 100),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    FOREIGN KEY(version_id,asset_id,project_id) REFERENCES asset_library_versions(id,asset_id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(character_id,project_id) REFERENCES characters(id,project_id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX uq_asset_character_links ON asset_character_links(asset_id,version_id,character_id,usage_role) WHERE deleted_at IS NULL;
CREATE INDEX idx_asset_character_links_target ON asset_character_links(character_id,project_id,deleted_at);
CREATE INDEX idx_asset_character_links_version ON asset_character_links(version_id,asset_id,project_id);

CREATE TRIGGER trg_asset_character_links_no_retarget
BEFORE UPDATE ON asset_character_links
WHEN OLD.deleted_at IS NOT NULL OR NEW.deleted_at IS NULL OR NEW.id<>OLD.id
 OR NEW.project_id<>OLD.project_id OR NEW.asset_id<>OLD.asset_id OR NEW.version_id<>OLD.version_id
 OR NEW.character_id<>OLD.character_id OR NEW.target_revision<>OLD.target_revision
 OR NEW.usage_role<>OLD.usage_role OR NEW.created_at<>OLD.created_at
BEGIN SELECT RAISE(ABORT,'only explicit relationship retirement is allowed'); END;
CREATE TRIGGER trg_asset_character_links_retain BEFORE DELETE ON asset_character_links
BEGIN SELECT RAISE(ABORT,'asset link evidence is retained'); END;

CREATE TABLE asset_lore_entity_links (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    asset_id TEXT NOT NULL,
    version_id TEXT NOT NULL,
    lore_entity_id TEXT NOT NULL,
    target_revision INTEGER NOT NULL CHECK(target_revision BETWEEN 1 AND 9007199254740991),
    usage_role TEXT NOT NULL CHECK(length(trim(usage_role)) BETWEEN 1 AND 100),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    FOREIGN KEY(version_id,asset_id,project_id) REFERENCES asset_library_versions(id,asset_id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(lore_entity_id,project_id) REFERENCES lore_entities(id,project_id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX uq_asset_lore_entity_links ON asset_lore_entity_links(asset_id,version_id,lore_entity_id,usage_role) WHERE deleted_at IS NULL;
CREATE INDEX idx_asset_lore_entity_links_target ON asset_lore_entity_links(lore_entity_id,project_id,deleted_at);
CREATE INDEX idx_asset_lore_entity_links_version ON asset_lore_entity_links(version_id,asset_id,project_id);

CREATE TRIGGER trg_asset_lore_entity_links_no_retarget
BEFORE UPDATE ON asset_lore_entity_links
WHEN OLD.deleted_at IS NOT NULL OR NEW.deleted_at IS NULL OR NEW.id<>OLD.id
 OR NEW.project_id<>OLD.project_id OR NEW.asset_id<>OLD.asset_id OR NEW.version_id<>OLD.version_id
 OR NEW.lore_entity_id<>OLD.lore_entity_id OR NEW.target_revision<>OLD.target_revision
 OR NEW.usage_role<>OLD.usage_role OR NEW.created_at<>OLD.created_at
BEGIN SELECT RAISE(ABORT,'only explicit relationship retirement is allowed'); END;
CREATE TRIGGER trg_asset_lore_entity_links_retain BEFORE DELETE ON asset_lore_entity_links
BEGIN SELECT RAISE(ABORT,'asset link evidence is retained'); END;

CREATE TABLE asset_board_item_links (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    asset_id TEXT NOT NULL,
    version_id TEXT NOT NULL,
    board_id TEXT NOT NULL,
    board_item_id TEXT NOT NULL,
    target_revision INTEGER NOT NULL CHECK(target_revision BETWEEN 1 AND 9007199254740991),
    usage_role TEXT NOT NULL CHECK(length(trim(usage_role)) BETWEEN 1 AND 100),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    FOREIGN KEY(version_id,asset_id,project_id) REFERENCES asset_library_versions(id,asset_id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(board_id,project_id) REFERENCES visual_boards(id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(board_item_id,board_id) REFERENCES board_items(id,board_id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX uq_asset_board_item_links ON asset_board_item_links(asset_id,version_id,board_item_id,usage_role) WHERE deleted_at IS NULL;
CREATE INDEX idx_asset_board_item_links_target ON asset_board_item_links(board_item_id,project_id,deleted_at);
CREATE INDEX idx_asset_board_item_links_version ON asset_board_item_links(version_id,asset_id,project_id);

CREATE TRIGGER trg_asset_board_item_links_no_retarget
BEFORE UPDATE ON asset_board_item_links
WHEN OLD.deleted_at IS NOT NULL OR NEW.deleted_at IS NULL OR NEW.id<>OLD.id
 OR NEW.project_id<>OLD.project_id OR NEW.asset_id<>OLD.asset_id OR NEW.version_id<>OLD.version_id
 OR NEW.board_item_id<>OLD.board_item_id OR NEW.board_id<>OLD.board_id OR NEW.target_revision<>OLD.target_revision
 OR NEW.usage_role<>OLD.usage_role OR NEW.created_at<>OLD.created_at
BEGIN SELECT RAISE(ABORT,'only explicit relationship retirement is allowed'); END;
CREATE TRIGGER trg_asset_board_item_links_retain BEFORE DELETE ON asset_board_item_links
BEGIN SELECT RAISE(ABORT,'asset link evidence is retained'); END;
