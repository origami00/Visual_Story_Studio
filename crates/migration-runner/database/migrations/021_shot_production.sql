-- Production order and editorial duration are independent of the layout of an
-- 018 board. Source links survive card removal and keep the original identity.
ALTER TABLE works ADD COLUMN shot_list_revision INTEGER NOT NULL DEFAULT 0
    CHECK(shot_list_revision BETWEEN 0 AND 9007199254740991);
CREATE TABLE production_shots (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    work_id TEXT NOT NULL,
    title TEXT NOT NULL CHECK(length(trim(title)) BETWEEN 1 AND 150),
    source_type TEXT NOT NULL CHECK(source_type IN ('original','node','board')),
    node_id TEXT,
    source_board_id TEXT,
    source_item_id TEXT,
    duration_ms INTEGER CHECK(duration_ms BETWEEN 1 AND 9007199254740991),
    production_status TEXT NOT NULL CHECK(production_status IN ('draft','planned','filmed','approved')),
    brief_json TEXT NOT NULL CHECK(json_valid(brief_json) AND json_type(brief_json)='object'),
    sort_order INTEGER NOT NULL CHECK(sort_order>=0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER,
    CHECK((source_type='original' AND node_id IS NULL AND source_board_id IS NULL AND source_item_id IS NULL)
        OR (source_type='node' AND node_id IS NOT NULL AND source_board_id IS NULL AND source_item_id IS NULL)
        OR (source_type='board' AND source_board_id IS NOT NULL AND source_item_id IS NOT NULL)),
    UNIQUE(id,project_id),
    FOREIGN KEY(work_id,project_id) REFERENCES works(id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(node_id,work_id) REFERENCES story_nodes(id,work_id) ON DELETE RESTRICT,
    FOREIGN KEY(source_board_id,project_id) REFERENCES visual_boards(id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(source_item_id,source_board_id) REFERENCES board_items(id,board_id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX idx_production_shot_order ON production_shots(work_id,sort_order) WHERE deleted_at IS NULL;
CREATE TRIGGER trg_production_shot_register AFTER INSERT ON production_shots BEGIN
    INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
    VALUES('production_shot',NEW.id,NEW.project_id,'active',NEW.created_at,NEW.updated_at);
END;
CREATE TRIGGER trg_production_shot_identity BEFORE UPDATE OF id,work_id,project_id ON production_shots
WHEN NEW.id IS NOT OLD.id OR NEW.work_id IS NOT OLD.work_id OR NEW.project_id IS NOT OLD.project_id
BEGIN SELECT RAISE(ABORT,'production shot identity is immutable'); END;
CREATE TRIGGER trg_production_shot_source_insert BEFORE INSERT ON production_shots
WHEN NEW.source_type='board' AND NOT EXISTS(SELECT 1 FROM visual_boards
    WHERE id=NEW.source_board_id AND project_id=NEW.project_id AND (work_id=NEW.work_id OR work_id IS NULL))
BEGIN SELECT RAISE(ABORT,'foreign production board'); END;
CREATE TRIGGER trg_production_shot_source_update BEFORE UPDATE OF source_type,source_board_id,source_item_id ON production_shots
WHEN NEW.source_type='board' AND NOT EXISTS(SELECT 1 FROM visual_boards
    WHERE id=NEW.source_board_id AND project_id=NEW.project_id AND (work_id=NEW.work_id OR work_id IS NULL))
BEGIN SELECT RAISE(ABORT,'foreign production board'); END;
CREATE TRIGGER trg_production_shot_lifecycle AFTER UPDATE OF deleted_at,updated_at ON production_shots BEGIN
    UPDATE revision_subjects SET lifecycle_state=CASE WHEN NEW.deleted_at IS NULL THEN 'active' ELSE 'archived' END,
    updated_at=NEW.updated_at WHERE subject_type='production_shot' AND subject_id=NEW.id AND project_id=NEW.project_id;
END;

CREATE TABLE shot_asset_pins (
    shot_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    asset_id TEXT NOT NULL,
    version_id TEXT NOT NULL,
    usage_role TEXT NOT NULL CHECK(length(trim(usage_role)) BETWEEN 1 AND 64),
    sort_order INTEGER NOT NULL CHECK(sort_order>=0),
    PRIMARY KEY(shot_id,version_id,usage_role),
    UNIQUE(shot_id,sort_order),
    FOREIGN KEY(shot_id,project_id) REFERENCES production_shots(id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(version_id,asset_id,project_id) REFERENCES asset_library_versions(id,asset_id,project_id) ON DELETE RESTRICT
) STRICT;
