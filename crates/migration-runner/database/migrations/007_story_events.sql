-- Development 007, D04 (ADR-002). No manuscript or story node is required to
-- own a canonical fact. The counter serializes edits to the project graph.
ALTER TABLE projects ADD COLUMN event_graph_revision INTEGER NOT NULL DEFAULT 0
    CHECK(typeof(event_graph_revision)='integer' AND event_graph_revision BETWEEN 0 AND 9007199254740991);

CREATE TABLE story_events (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    title TEXT NOT NULL CHECK(length(trim(title)) BETWEEN 1 AND 150),
    description TEXT NOT NULL DEFAULT '' CHECK(length(description)<=20000),
    event_category TEXT NOT NULL CHECK(length(trim(event_category)) BETWEEN 1 AND 64),
    narrative_functions_json TEXT NOT NULL DEFAULT '[]'
        CHECK(json_valid(narrative_functions_json) AND json_type(narrative_functions_json)='array'
              AND json_array_length(narrative_functions_json)<=32),
    importance INTEGER NOT NULL DEFAULT 3 CHECK(importance BETWEEN 1 AND 5),
    status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('draft','active','archived')),
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json) AND json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(id,project_id)
) STRICT;
CREATE INDEX idx_events_project_status ON story_events(project_id,status,deleted_at);
CREATE INDEX idx_events_category ON story_events(project_id,event_category);

CREATE TABLE event_work_links (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    event_id TEXT NOT NULL,
    work_id TEXT NOT NULL,
    usage_role TEXT NOT NULL CHECK(usage_role IN ('primary','referenced','adapted','background','custom')),
    adaptation_note TEXT NOT NULL DEFAULT '' CHECK(length(adaptation_note)<=20000),
    status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','archived')),
    sort_order INTEGER NOT NULL DEFAULT 0,
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json) AND json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    UNIQUE(id,project_id,event_id,work_id),
    UNIQUE(event_id,work_id),
    FOREIGN KEY(event_id,project_id) REFERENCES story_events(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(work_id,project_id) REFERENCES works(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_event_links_work ON event_work_links(work_id,status);
CREATE INDEX idx_event_links_order ON event_work_links(project_id,work_id,sort_order);

-- Closed paths are valid. An edge is not a temporal ordering constraint.
CREATE TABLE event_relations (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    source_event_id TEXT NOT NULL,
    target_event_id TEXT NOT NULL,
    relation_type TEXT NOT NULL CHECK(length(trim(relation_type)) BETWEEN 1 AND 64),
    description TEXT NOT NULL DEFAULT '' CHECK(length(description)<=20000),
    is_canonical INTEGER NOT NULL CHECK(is_canonical IN (0,1)),
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json) AND json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    CHECK(source_event_id<>target_event_id),
    UNIQUE(id,project_id),
    FOREIGN KEY(source_event_id,project_id) REFERENCES story_events(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(target_event_id,project_id) REFERENCES story_events(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_event_relations_source ON event_relations(source_event_id,relation_type);
CREATE INDEX idx_event_relations_target ON event_relations(target_event_id,relation_type);
CREATE INDEX idx_event_relations_project ON event_relations(project_id,deleted_at);

CREATE TRIGGER trg_event_register_subject AFTER INSERT ON story_events BEGIN
    INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
    VALUES('story_event',NEW.id,NEW.project_id,
        CASE WHEN NEW.deleted_at IS NOT NULL THEN 'deleted' WHEN NEW.status='archived' THEN 'archived' ELSE 'active' END,
        NEW.created_at,NEW.updated_at);
END;
CREATE TRIGGER trg_event_keep_identity BEFORE UPDATE OF id,project_id ON story_events
WHEN NEW.id IS NOT OLD.id OR NEW.project_id IS NOT OLD.project_id BEGIN
    SELECT RAISE(ABORT,'canonical event identity is immutable');
END;
CREATE TRIGGER trg_event_subject_state AFTER UPDATE OF status,deleted_at,updated_at ON story_events BEGIN
    UPDATE revision_subjects SET lifecycle_state=CASE WHEN NEW.deleted_at IS NOT NULL THEN 'deleted'
        WHEN NEW.status='archived' THEN 'archived' ELSE 'active' END,updated_at=NEW.updated_at
    WHERE subject_type='story_event' AND subject_id=NEW.id AND project_id=NEW.project_id;
END;
CREATE TRIGGER trg_event_keep_fact BEFORE DELETE ON story_events BEGIN
    SELECT RAISE(ABORT,'canonical event history must be preserved');
END;
