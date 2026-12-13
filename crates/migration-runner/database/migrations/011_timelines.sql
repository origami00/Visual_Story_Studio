-- Development 011. D05, ADR-004 and ADR-005. The graph has its own edit version.
ALTER TABLE projects ADD COLUMN timeline_graph_revision INTEGER NOT NULL DEFAULT 0
    CHECK(timeline_graph_revision BETWEEN 0 AND 9007199254740991);

CREATE TABLE timelines (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    world_id TEXT NOT NULL,
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 150),
    description TEXT NOT NULL DEFAULT '' CHECK(length(description)<=20000),
    timeline_type TEXT NOT NULL DEFAULT 'custom',
    parent_timeline_id TEXT,
    branch_event_id TEXT,
    time_model TEXT NOT NULL CHECK(time_model IN ('linear','branching','self_consistent_loop','paradoxical','custom')),
    status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('draft','active','archived')),
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json) AND json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(id,project_id),
    UNIQUE(id,world_id,project_id),
    CHECK(parent_timeline_id IS NULL OR parent_timeline_id<>id),
    FOREIGN KEY(world_id,project_id) REFERENCES worlds(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(parent_timeline_id,world_id,project_id) REFERENCES timelines(id,world_id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(branch_event_id,project_id) REFERENCES story_events(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_timelines_world ON timelines(world_id,status,deleted_at);
CREATE INDEX idx_timelines_parent ON timelines(parent_timeline_id);
CREATE INDEX idx_timelines_event ON timelines(branch_event_id);

CREATE TABLE calendars (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    world_id TEXT,
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 150),
    epoch_definition_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(epoch_definition_json) AND json_type(epoch_definition_json)='object'),
    unit_definition_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(unit_definition_json) AND json_type(unit_definition_json)='object'),
    conversion_rules_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(conversion_rules_json) AND json_type(conversion_rules_json)='object'),
    schema_version INTEGER NOT NULL DEFAULT 1 CHECK(schema_version>=1),
    status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('draft','active','archived')),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    UNIQUE(id,project_id),
    FOREIGN KEY(world_id,project_id) REFERENCES worlds(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;

CREATE TABLE event_times (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    event_id TEXT NOT NULL,
    timeline_id TEXT NOT NULL,
    start_value_json TEXT CHECK(start_value_json IS NULL OR (json_valid(start_value_json) AND json_type(start_value_json)='object')),
    end_value_json TEXT CHECK(end_value_json IS NULL OR (json_valid(end_value_json) AND json_type(end_value_json)='object')),
    time_precision TEXT NOT NULL CHECK(time_precision IN ('exact','approximate','relative','unknown')),
    calendar_id TEXT,
    local_time_label TEXT NOT NULL DEFAULT '' CHECK(length(local_time_label)<=2000),
    time_role TEXT NOT NULL DEFAULT 'occurs',
    sort_key INTEGER CHECK(sort_key BETWEEN -9007199254740991 AND 9007199254740991),
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json) AND json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    CHECK(time_precision<>'unknown' OR (start_value_json IS NULL AND end_value_json IS NULL AND sort_key IS NULL)),
    CHECK(end_value_json IS NULL OR start_value_json IS NOT NULL),
    UNIQUE(id,timeline_id,event_id,project_id),
    FOREIGN KEY(event_id,project_id) REFERENCES story_events(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(timeline_id,project_id) REFERENCES timelines(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(calendar_id,project_id) REFERENCES calendars(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_event_times_event ON event_times(event_id,timeline_id,deleted_at);
CREATE INDEX idx_event_times_timeline ON event_times(timeline_id,calendar_id,sort_key);

CREATE TABLE time_relations (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    source_event_id TEXT NOT NULL,
    target_event_id TEXT NOT NULL,
    timeline_id TEXT,
    relation_type TEXT NOT NULL CHECK(relation_type IN ('before','after','simultaneous','overlaps','loops_to','travels_to','branches_to','merges_into')),
    description TEXT NOT NULL DEFAULT '' CHECK(length(description)<=20000),
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json) AND json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    CHECK(source_event_id<>target_event_id OR relation_type IN ('loops_to','travels_to')),
    FOREIGN KEY(source_event_id,project_id) REFERENCES story_events(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(target_event_id,project_id) REFERENCES story_events(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(timeline_id,project_id) REFERENCES timelines(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_time_relations_source ON time_relations(source_event_id,relation_type);
CREATE INDEX idx_time_relations_target ON time_relations(target_event_id,relation_type);
CREATE INDEX idx_time_relations_timeline ON time_relations(timeline_id,deleted_at);

CREATE TABLE timeline_transfers (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    source_world_id TEXT NOT NULL,
    source_timeline_id TEXT NOT NULL,
    target_world_id TEXT NOT NULL,
    target_timeline_id TEXT NOT NULL,
    trigger_event_id TEXT NOT NULL,
    transfer_type TEXT NOT NULL CHECK(length(trim(transfer_type)) BETWEEN 1 AND 64),
    source_event_time_id TEXT,
    target_event_time_id TEXT,
    description TEXT NOT NULL DEFAULT '' CHECK(length(description)<=20000),
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json) AND json_type(metadata_json)='object'),
    status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('draft','active','archived')),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    FOREIGN KEY(source_timeline_id,source_world_id,project_id) REFERENCES timelines(id,world_id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(target_timeline_id,target_world_id,project_id) REFERENCES timelines(id,world_id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(trigger_event_id,project_id) REFERENCES story_events(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(source_event_time_id,source_timeline_id,trigger_event_id,project_id) REFERENCES event_times(id,timeline_id,event_id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(target_event_time_id,target_timeline_id,trigger_event_id,project_id) REFERENCES event_times(id,timeline_id,event_id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_transfers_source ON timeline_transfers(source_timeline_id,created_at);
CREATE INDEX idx_transfers_target ON timeline_transfers(target_timeline_id,created_at);
CREATE INDEX idx_transfers_trigger ON timeline_transfers(trigger_event_id,deleted_at);

CREATE TABLE causal_loops (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 150),
    loop_type TEXT NOT NULL CHECK(loop_type IN ('self_consistent','bootstrap','paradox','unresolved','custom')),
    description TEXT NOT NULL DEFAULT '' CHECK(length(description)<=20000),
    consistency_status TEXT NOT NULL DEFAULT 'unresolved',
    origin_status TEXT NOT NULL DEFAULT 'unresolved',
    rules_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(rules_json) AND json_type(rules_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(id,project_id)
) STRICT;
CREATE INDEX idx_causal_loops_consistency ON causal_loops(project_id,consistency_status);

CREATE TABLE causal_loop_events (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    loop_id TEXT NOT NULL,
    event_id TEXT NOT NULL,
    sequence_order INTEGER NOT NULL CHECK(sequence_order>=0),
    loop_role TEXT NOT NULL DEFAULT '' CHECK(length(loop_role)<=64),
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json) AND json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    FOREIGN KEY(loop_id,project_id) REFERENCES causal_loops(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(event_id,project_id) REFERENCES story_events(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX idx_causal_loop_events_order ON causal_loop_events(loop_id,sequence_order) WHERE deleted_at IS NULL;
CREATE INDEX idx_causal_loop_events_event ON causal_loop_events(event_id,deleted_at);

CREATE TABLE temporal_rules (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    rule_scope TEXT NOT NULL CHECK(rule_scope IN ('project','world','timeline')),
    world_id TEXT,
    timeline_id TEXT,
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 150),
    description TEXT NOT NULL DEFAULT '' CHECK(length(description)<=20000),
    conditions_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(conditions_json) AND json_type(conditions_json)='object'),
    consequences_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(consequences_json) AND json_type(consequences_json)='object'),
    status TEXT NOT NULL DEFAULT 'draft' CHECK(status IN ('draft','active','archived','unresolved')),
    priority INTEGER NOT NULL DEFAULT 0,
    schema_version INTEGER NOT NULL DEFAULT 1 CHECK(schema_version>=1),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    CHECK((rule_scope='project' AND world_id IS NULL AND timeline_id IS NULL)
       OR (rule_scope='world' AND world_id IS NOT NULL AND timeline_id IS NULL)
       OR (rule_scope='timeline' AND world_id IS NULL AND timeline_id IS NOT NULL)),
    FOREIGN KEY(world_id,project_id) REFERENCES worlds(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(timeline_id,project_id) REFERENCES timelines(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_temporal_rules_scope ON temporal_rules(project_id,rule_scope,status);
CREATE INDEX idx_temporal_rules_world ON temporal_rules(world_id);
CREATE INDEX idx_temporal_rules_timeline ON temporal_rules(timeline_id);

CREATE TRIGGER trg_timeline_keep_identity BEFORE UPDATE OF id,project_id,world_id ON timelines
WHEN NEW.id IS NOT OLD.id OR NEW.project_id IS NOT OLD.project_id OR NEW.world_id IS NOT OLD.world_id BEGIN
    SELECT RAISE(ABORT,'timeline identity and world are immutable');
END;
CREATE TRIGGER trg_timeline_parent_cycle BEFORE UPDATE OF parent_timeline_id ON timelines
WHEN NEW.parent_timeline_id IS NOT NULL BEGIN
    SELECT RAISE(ABORT,'timeline parent cycle') WHERE EXISTS (
        WITH RECURSIVE ancestors(id) AS (
            SELECT NEW.parent_timeline_id
            UNION SELECT t.parent_timeline_id FROM timelines t JOIN ancestors a ON a.id=t.id
            WHERE t.parent_timeline_id IS NOT NULL
        )
        SELECT 1 FROM ancestors WHERE id=NEW.id
    );
END;
CREATE TRIGGER trg_story_event_keep_temporal_facts BEFORE UPDATE OF deleted_at ON story_events
WHEN OLD.deleted_at IS NULL AND NEW.deleted_at IS NOT NULL AND (
    EXISTS(SELECT 1 FROM timelines WHERE branch_event_id=OLD.id AND deleted_at IS NULL)
    OR EXISTS(SELECT 1 FROM event_times WHERE event_id=OLD.id AND deleted_at IS NULL)
    OR EXISTS(SELECT 1 FROM time_relations WHERE (source_event_id=OLD.id OR target_event_id=OLD.id) AND deleted_at IS NULL)
    OR EXISTS(SELECT 1 FROM timeline_transfers WHERE trigger_event_id=OLD.id AND deleted_at IS NULL)
    OR EXISTS(SELECT 1 FROM causal_loop_events WHERE event_id=OLD.id AND deleted_at IS NULL)
) BEGIN
    SELECT RAISE(ABORT,'story event has active temporal references');
END;
CREATE TRIGGER trg_world_keep_temporal_facts BEFORE UPDATE OF deleted_at ON worlds
WHEN OLD.deleted_at IS NULL AND NEW.deleted_at IS NOT NULL AND (
    EXISTS(SELECT 1 FROM timelines WHERE world_id=OLD.id AND deleted_at IS NULL)
    OR EXISTS(SELECT 1 FROM calendars WHERE world_id=OLD.id AND status<>'archived')
    OR EXISTS(SELECT 1 FROM temporal_rules WHERE world_id=OLD.id AND deleted_at IS NULL)
) BEGIN
    SELECT RAISE(ABORT,'world has active temporal references');
END;
