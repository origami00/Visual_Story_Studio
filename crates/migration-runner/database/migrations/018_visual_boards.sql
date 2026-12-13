-- Project boards are shared across works. A node pin always belongs to the
-- board's work. An image pin addresses an immutable library version from 016.
ALTER TABLE projects ADD COLUMN board_graph_revision INTEGER NOT NULL DEFAULT 0
    CHECK(board_graph_revision BETWEEN 0 AND 9007199254740991);

CREATE TABLE visual_boards (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT,
    work_id TEXT,
    title TEXT NOT NULL CHECK(length(trim(title)) BETWEEN 1 AND 150),
    board_type TEXT NOT NULL CHECK(board_type IN ('storyboard','moodboard')),
    settings_json TEXT NOT NULL CHECK(json_valid(settings_json) AND json_type(settings_json)='object'),
    status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','archived')),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>=1),
    UNIQUE(id,project_id),
    FOREIGN KEY(work_id,project_id) REFERENCES works(id,project_id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_boards_scope ON visual_boards(project_id,work_id,status);
CREATE TRIGGER trg_boards_register AFTER INSERT ON visual_boards BEGIN
    INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
    VALUES('visual_board',NEW.id,NEW.project_id,NEW.status,NEW.created_at,NEW.updated_at);
END;
CREATE TRIGGER trg_boards_keep_scope BEFORE UPDATE OF id,project_id,work_id ON visual_boards
WHEN NEW.id IS NOT OLD.id OR NEW.project_id IS NOT OLD.project_id OR NEW.work_id IS NOT OLD.work_id
BEGIN SELECT RAISE(ABORT,'board scope is immutable'); END;
CREATE TRIGGER trg_boards_subject AFTER UPDATE ON visual_boards BEGIN
    UPDATE revision_subjects SET lifecycle_state=NEW.status,updated_at=NEW.updated_at
    WHERE subject_type='visual_board' AND subject_id=NEW.id AND project_id=NEW.project_id;
END;
CREATE TRIGGER trg_boards_retain BEFORE DELETE ON visual_boards
BEGIN SELECT RAISE(ABORT,'board history is retained'); END;

CREATE TABLE board_items (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    board_id TEXT NOT NULL,
    work_id TEXT,
    node_id TEXT,
    asset_id TEXT,
    asset_version_id TEXT,
    -- Unbound notes and shots refer to the owning board. Explicit pins retain
    -- typed, scope-checked identities even when both a node and image are set.
    target_type TEXT GENERATED ALWAYS AS (CASE WHEN node_id IS NOT NULL THEN 'story_node'
        WHEN asset_id IS NOT NULL THEN 'asset' ELSE 'visual_board' END) VIRTUAL,
    target_id TEXT GENERATED ALWAYS AS (coalesce(node_id,asset_id,board_id)) VIRTUAL,
    x INTEGER NOT NULL CHECK(abs(x)<=100000),
    y INTEGER NOT NULL CHECK(abs(y)<=100000),
    width INTEGER NOT NULL CHECK(width BETWEEN 120 AND 1000),
    height INTEGER NOT NULL CHECK(height BETWEEN 72 AND 800),
    z_index INTEGER NOT NULL CHECK(z_index>=0),
    display_json TEXT NOT NULL CHECK(json_valid(display_json) AND json_type(display_json)='object'),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER,
    CHECK(node_id IS NULL OR work_id IS NOT NULL),
    CHECK((asset_id IS NULL)=(asset_version_id IS NULL)),
    UNIQUE(id,board_id),
    FOREIGN KEY(board_id,project_id) REFERENCES visual_boards(id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(node_id,work_id) REFERENCES story_nodes(id,work_id) ON DELETE RESTRICT,
    FOREIGN KEY(asset_version_id,asset_id,project_id) REFERENCES asset_library_versions(id,asset_id,project_id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX idx_board_item_order ON board_items(board_id,z_index) WHERE deleted_at IS NULL;
CREATE TRIGGER trg_board_item_scope BEFORE INSERT ON board_items
WHEN NOT EXISTS(SELECT 1 FROM visual_boards WHERE id=NEW.board_id AND work_id IS NEW.work_id AND project_id=NEW.project_id)
BEGIN SELECT RAISE(ABORT,'board item scope mismatch'); END;
CREATE TRIGGER trg_board_item_identity BEFORE UPDATE OF id,board_id,work_id,project_id ON board_items
WHEN NEW.id IS NOT OLD.id OR NEW.board_id IS NOT OLD.board_id OR NEW.work_id IS NOT OLD.work_id OR NEW.project_id IS NOT OLD.project_id
BEGIN SELECT RAISE(ABORT,'board item scope is immutable'); END;

CREATE TABLE board_connections (
    id TEXT PRIMARY KEY NOT NULL,
    board_id TEXT NOT NULL REFERENCES visual_boards(id) ON DELETE RESTRICT,
    source_item_id TEXT NOT NULL,
    target_item_id TEXT NOT NULL,
    connection_type TEXT NOT NULL CHECK(length(trim(connection_type)) BETWEEN 1 AND 64),
    label TEXT NOT NULL CHECK(length(label)<=150),
    style_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(style_json) AND json_type(style_json)='object'),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER,
    CHECK(source_item_id<>target_item_id),
    FOREIGN KEY(source_item_id,board_id) REFERENCES board_items(id,board_id) ON DELETE RESTRICT,
    FOREIGN KEY(target_item_id,board_id) REFERENCES board_items(id,board_id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_board_edges ON board_connections(board_id,deleted_at);
