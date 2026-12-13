-- Development D06, Frozen Entity Catalog 7.4–7.6. Facts and Work analysis have separate lifecycles.
ALTER TABLE projects ADD COLUMN character_arc_graph_revision INTEGER NOT NULL DEFAULT 0
    CHECK(character_arc_graph_revision BETWEEN 0 AND 9007199254740991);

-- An empty set leaves the Project-level character unrestricted. Scope changes
-- constrain newly recorded facts without redacting older observations.
CREATE TABLE character_world_scopes (
    project_id TEXT NOT NULL,
    character_id TEXT NOT NULL,
    world_id TEXT NOT NULL,
    PRIMARY KEY(character_id,world_id),
    FOREIGN KEY(character_id,project_id) REFERENCES characters(id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(world_id,project_id) REFERENCES worlds(id,project_id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_character_world_scope_world ON character_world_scopes(world_id);

CREATE TABLE character_states (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    character_id TEXT NOT NULL,
    state_category TEXT NOT NULL CHECK(length(trim(state_category)) BETWEEN 1 AND 100),
    state_name TEXT NOT NULL CHECK(length(trim(state_name)) BETWEEN 1 AND 150),
    description TEXT NOT NULL DEFAULT '' CHECK(length(description)<=20000),
    value_type TEXT NOT NULL CHECK(value_type IN ('string','number','integer','boolean','object','array')),
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json) AND json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    UNIQUE(id,character_id,project_id),
    FOREIGN KEY(character_id,project_id) REFERENCES characters(id,project_id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX idx_character_state_definition ON character_states(character_id,state_category,state_name)
    WHERE deleted_at IS NULL;

CREATE TABLE state_changes (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    event_id TEXT NOT NULL,
    character_id TEXT NOT NULL,
    state_id TEXT NOT NULL,
    before_value_json TEXT NOT NULL CHECK(json_valid(before_value_json)),
    after_value_json TEXT NOT NULL CHECK(json_valid(after_value_json)),
    change_description TEXT NOT NULL DEFAULT '' CHECK(length(change_description)<=20000),
    importance INTEGER NOT NULL CHECK(importance BETWEEN 1 AND 5),
    effective_event_time_id TEXT,
    effective_timeline_id TEXT,
    transfer_id TEXT REFERENCES timeline_transfers(id) ON DELETE RESTRICT,
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    CHECK(json_type(before_value_json)<>'null' OR json_type(after_value_json)<>'null'),
    CHECK((effective_event_time_id IS NULL)=(effective_timeline_id IS NULL)),
    CHECK(transfer_id IS NULL OR effective_event_time_id IS NOT NULL),
    FOREIGN KEY(event_id,project_id) REFERENCES story_events(id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(state_id,character_id,project_id) REFERENCES character_states(id,character_id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(effective_event_time_id,effective_timeline_id,event_id,project_id)
        REFERENCES event_times(id,timeline_id,event_id,project_id) ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_state_changes_event ON state_changes(event_id);
CREATE INDEX idx_state_changes_character ON state_changes(character_id,state_id,created_at);
CREATE INDEX idx_state_changes_time ON state_changes(effective_event_time_id);
CREATE INDEX idx_state_changes_transfer ON state_changes(transfer_id);

CREATE TABLE character_arcs (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    character_id TEXT NOT NULL,
    work_id TEXT NOT NULL,
    initial_state TEXT NOT NULL DEFAULT '' CHECK(length(initial_state)<=20000),
    core_belief TEXT NOT NULL DEFAULT '' CHECK(length(core_belief)<=20000),
    central_conflict TEXT NOT NULL DEFAULT '' CHECK(length(central_conflict)<=20000),
    transformation_direction TEXT NOT NULL DEFAULT '' CHECK(length(transformation_direction)<=20000),
    final_state TEXT NOT NULL DEFAULT '' CHECK(length(final_state)<=20000),
    arc_type TEXT NOT NULL CHECK(length(trim(arc_type)) BETWEEN 1 AND 64),
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json) AND json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    FOREIGN KEY(character_id,project_id) REFERENCES characters(id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY(work_id,project_id) REFERENCES works(id,project_id) ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX idx_character_arc_work ON character_arcs(work_id,character_id) WHERE deleted_at IS NULL;

CREATE TRIGGER trg_character_state_definition BEFORE UPDATE ON character_states
WHEN OLD.id IS NOT NEW.id OR OLD.project_id IS NOT NEW.project_id OR OLD.character_id IS NOT NEW.character_id
  OR ((OLD.value_type IS NOT NEW.value_type OR NEW.deleted_at IS NOT OLD.deleted_at)
      AND EXISTS(SELECT 1 FROM state_changes WHERE state_id=OLD.id))
BEGIN
    SELECT RAISE(ABORT,'historical state definition cannot be retyped or removed');
END;
CREATE TRIGGER trg_character_state_type BEFORE INSERT ON state_changes BEGIN
    SELECT RAISE(ABORT,'state value type or scope is invalid') WHERE NOT EXISTS (
        SELECT 1 FROM character_states s JOIN characters c ON c.id=s.character_id AND c.project_id=s.project_id
        JOIN story_events e ON e.id=NEW.event_id AND e.project_id=NEW.project_id
        WHERE s.id=NEW.state_id AND s.character_id=NEW.character_id AND s.project_id=NEW.project_id
          AND s.deleted_at IS NULL AND c.deleted_at IS NULL AND e.deleted_at IS NULL
          AND CASE json_type(NEW.before_value_json)
              WHEN 'null' THEN 1 WHEN 'text' THEN s.value_type='string'
              WHEN 'integer' THEN s.value_type IN ('integer','number') WHEN 'real' THEN s.value_type='number'
              WHEN 'true' THEN s.value_type='boolean' WHEN 'false' THEN s.value_type='boolean'
              ELSE s.value_type=json_type(NEW.before_value_json) END
          AND CASE json_type(NEW.after_value_json)
              WHEN 'null' THEN 1 WHEN 'text' THEN s.value_type='string'
              WHEN 'integer' THEN s.value_type IN ('integer','number') WHEN 'real' THEN s.value_type='number'
              WHEN 'true' THEN s.value_type='boolean' WHEN 'false' THEN s.value_type='boolean'
              ELSE s.value_type=json_type(NEW.after_value_json) END
    );
END;
CREATE TRIGGER trg_character_state_location BEFORE INSERT ON state_changes
WHEN NEW.effective_event_time_id IS NOT NULL BEGIN
    SELECT RAISE(ABORT,'character location or transfer is not authorized') WHERE NOT EXISTS (
        SELECT 1 FROM event_times p JOIN timelines t ON t.id=p.timeline_id AND t.project_id=p.project_id
        WHERE p.id=NEW.effective_event_time_id AND p.event_id=NEW.event_id AND p.project_id=NEW.project_id
          AND p.timeline_id=NEW.effective_timeline_id AND p.deleted_at IS NULL AND t.deleted_at IS NULL
          AND (NOT EXISTS(SELECT 1 FROM character_world_scopes q WHERE q.character_id=NEW.character_id)
            OR EXISTS(SELECT 1 FROM character_world_scopes q WHERE q.character_id=NEW.character_id AND q.world_id=t.world_id))
          AND (NEW.transfer_id IS NULL OR EXISTS(
              SELECT 1 FROM timeline_transfers tt
              WHERE tt.id=NEW.transfer_id AND tt.project_id=NEW.project_id AND tt.trigger_event_id=NEW.event_id
                AND tt.target_event_time_id=p.id AND tt.target_timeline_id=t.id AND tt.deleted_at IS NULL
                AND (NOT EXISTS(SELECT 1 FROM character_world_scopes q WHERE q.character_id=NEW.character_id)
                  OR EXISTS(SELECT 1 FROM character_world_scopes q WHERE q.character_id=NEW.character_id AND q.world_id=tt.source_world_id))
          ))
    );
END;
CREATE TRIGGER trg_state_change_no_update BEFORE UPDATE ON state_changes BEGIN
    SELECT RAISE(ABORT,'state changes are append-only');
END;
CREATE TRIGGER trg_state_change_no_delete BEFORE DELETE ON state_changes BEGIN
    SELECT RAISE(ABORT,'state changes are append-only');
END;

CREATE TRIGGER trg_character_arc_subject AFTER INSERT ON character_arcs BEGIN
    INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
    VALUES('character_arc',NEW.id,NEW.project_id,'active',NEW.created_at,NEW.updated_at);
END;
CREATE TRIGGER trg_character_arc_subject_state AFTER UPDATE OF deleted_at,updated_at ON character_arcs BEGIN
    UPDATE revision_subjects SET lifecycle_state=CASE WHEN NEW.deleted_at IS NULL THEN 'active' ELSE 'deleted' END,
        updated_at=NEW.updated_at WHERE subject_type='character_arc' AND subject_id=NEW.id AND project_id=NEW.project_id;
END;
CREATE TRIGGER trg_character_arc_keep_identity BEFORE UPDATE OF id,project_id,character_id,work_id ON character_arcs
WHEN OLD.id IS NOT NEW.id OR OLD.project_id IS NOT NEW.project_id OR OLD.character_id IS NOT NEW.character_id OR OLD.work_id IS NOT NEW.work_id BEGIN
    SELECT RAISE(ABORT,'character arc identity is immutable');
END;
CREATE TRIGGER trg_character_arc_keep_history BEFORE DELETE ON character_arcs BEGIN
    SELECT RAISE(ABORT,'character arc history must be preserved');
END;

CREATE TRIGGER trg_character_keep_state_history BEFORE UPDATE OF deleted_at ON characters
WHEN NEW.deleted_at IS NOT NULL AND OLD.deleted_at IS NULL AND (
    EXISTS(SELECT 1 FROM character_states WHERE character_id=OLD.id AND deleted_at IS NULL)
    OR EXISTS(SELECT 1 FROM state_changes WHERE character_id=OLD.id)
    OR EXISTS(SELECT 1 FROM character_arcs WHERE character_id=OLD.id AND deleted_at IS NULL)
) BEGIN SELECT RAISE(ABORT,'character has state or arc history'); END;
CREATE TRIGGER trg_story_event_keep_state_changes BEFORE UPDATE OF deleted_at ON story_events
WHEN NEW.deleted_at IS NOT NULL AND OLD.deleted_at IS NULL
AND EXISTS(SELECT 1 FROM state_changes WHERE event_id=OLD.id)
BEGIN SELECT RAISE(ABORT,'event has state changes'); END;
CREATE TRIGGER trg_event_time_keep_state_changes BEFORE UPDATE OF deleted_at ON event_times
WHEN NEW.deleted_at IS NOT NULL AND OLD.deleted_at IS NULL
AND EXISTS(SELECT 1 FROM state_changes WHERE effective_event_time_id=OLD.id)
BEGIN SELECT RAISE(ABORT,'event time has state changes'); END;
CREATE TRIGGER trg_transfer_keep_state_changes BEFORE UPDATE ON timeline_transfers
WHEN (NEW.deleted_at IS NOT OLD.deleted_at OR NEW.trigger_event_id IS NOT OLD.trigger_event_id
    OR NEW.target_event_time_id IS NOT OLD.target_event_time_id OR NEW.target_timeline_id IS NOT OLD.target_timeline_id
    OR NEW.source_event_time_id IS NOT OLD.source_event_time_id OR NEW.source_timeline_id IS NOT OLD.source_timeline_id)
AND EXISTS(SELECT 1 FROM state_changes WHERE transfer_id=OLD.id)
BEGIN SELECT RAISE(ABORT,'transfer has state changes'); END;
