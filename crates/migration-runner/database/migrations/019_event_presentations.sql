-- D04 dictionary 5.3/5.5, ADR-002/003/010, and typed D02 character usage.
-- Additive; register centrally after approved 007/008/009 migrations. Execute
-- with foreign_keys=ON, recursive_triggers=ON inside BEGIN IMMEDIATE.
-- Failed DDL rolls back. Once used, retain rows and immutable D10 snapshots;
-- never silently downgrade, reassign a presentation or delete its event fact.
ALTER TABLE projects ADD COLUMN story_usage_revision INTEGER NOT NULL DEFAULT 0
    CHECK(typeof(story_usage_revision)='integer' AND story_usage_revision BETWEEN 0 AND 9007199254740991);
CREATE UNIQUE INDEX uq_character_work_link_full_scope
    ON character_work_links(id,project_id,character_id,work_id);

CREATE TABLE event_presentations (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    event_work_link_id TEXT NOT NULL,
    event_id TEXT NOT NULL,
    work_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    presentation_type TEXT NOT NULL CHECK(length(trim(presentation_type)) BETWEEN 1 AND 64),
    viewpoint_character_id TEXT,
    reveal_order INTEGER NOT NULL DEFAULT 0 CHECK(reveal_order BETWEEN 0 AND 9007199254740991),
    is_primary INTEGER NOT NULL DEFAULT 0 CHECK(is_primary IN (0,1)),
    description TEXT NOT NULL DEFAULT '',
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json) AND json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(id,project_id),
    FOREIGN KEY(event_work_link_id,project_id,event_id,work_id)
        REFERENCES event_work_links(id,project_id,event_id,work_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(node_id,work_id) REFERENCES story_nodes(id,work_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(work_id,project_id) REFERENCES works(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(viewpoint_character_id,project_id) REFERENCES characters(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
-- No pair uniqueness: one event may have several distinct presentations in
-- the same node; saving an ID set must never collapse these authored records.
CREATE INDEX idx_event_presentations_event_order ON event_presentations(event_id,reveal_order,deleted_at);
CREATE INDEX idx_event_presentations_node ON event_presentations(node_id,deleted_at);
CREATE INDEX idx_event_presentations_work_event ON event_presentations(work_id,event_id,deleted_at);
CREATE INDEX idx_event_presentations_viewpoint ON event_presentations(viewpoint_character_id) WHERE viewpoint_character_id IS NOT NULL;

CREATE TABLE inciting_incident_profiles (
    event_id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    protagonist_id TEXT NOT NULL,
    initial_equilibrium TEXT NOT NULL DEFAULT '',
    disruption TEXT NOT NULL DEFAULT '',
    new_desire TEXT NOT NULL DEFAULT '',
    dramatic_question TEXT NOT NULL DEFAULT '',
    initial_obstacle TEXT NOT NULL DEFAULT '',
    life_change_description TEXT NOT NULL DEFAULT '',
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json) AND json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(event_id,project_id),
    FOREIGN KEY(event_id,project_id) REFERENCES story_events(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(protagonist_id,project_id) REFERENCES characters(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_inciting_profiles_protagonist ON inciting_incident_profiles(protagonist_id,deleted_at);

CREATE TABLE story_node_character_links (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    work_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    character_work_link_id TEXT NOT NULL,
    character_id TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json) AND json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(id,project_id),
    FOREIGN KEY(character_work_link_id,project_id,character_id,work_id)
        REFERENCES character_work_links(id,project_id,character_id,work_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(node_id,work_id) REFERENCES story_nodes(id,work_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(work_id,project_id) REFERENCES works(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX uq_story_node_character_active ON story_node_character_links(node_id,character_id) WHERE deleted_at IS NULL;
CREATE INDEX idx_story_node_characters_work ON story_node_character_links(work_id,deleted_at);
CREATE INDEX idx_story_node_characters_person ON story_node_character_links(character_id,deleted_at);

CREATE TRIGGER trg_event_presentation_identity BEFORE UPDATE OF id,project_id,event_work_link_id,event_id,work_id,node_id ON event_presentations
WHEN NEW.id IS NOT OLD.id OR NEW.project_id IS NOT OLD.project_id OR NEW.event_work_link_id IS NOT OLD.event_work_link_id
  OR NEW.event_id IS NOT OLD.event_id OR NEW.work_id IS NOT OLD.work_id OR NEW.node_id IS NOT OLD.node_id
BEGIN SELECT RAISE(ABORT,'presentation identity cannot be reassigned'); END;
CREATE TRIGGER trg_event_presentation_insert_scope BEFORE INSERT ON event_presentations WHEN NEW.deleted_at IS NULL BEGIN
    SELECT CASE WHEN NOT EXISTS (
        SELECT 1 FROM event_work_links l JOIN story_events e ON e.id=l.event_id AND e.project_id=l.project_id
        JOIN works w ON w.id=l.work_id AND w.project_id=l.project_id JOIN story_nodes n ON n.id=NEW.node_id AND n.work_id=w.id
        WHERE l.id=NEW.event_work_link_id AND l.project_id=NEW.project_id AND l.event_id=NEW.event_id AND l.work_id=NEW.work_id
          AND l.status='active' AND e.deleted_at IS NULL AND e.status<>'archived' AND w.deleted_at IS NULL AND w.archived_at IS NULL AND n.deleted_at IS NULL
    ) OR (NEW.viewpoint_character_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM characters c
        WHERE c.id=NEW.viewpoint_character_id AND c.project_id=NEW.project_id AND c.deleted_at IS NULL AND c.status<>'archived'))
    THEN RAISE(ABORT,'presentation requires active same-scope identities') END;
END;
CREATE TRIGGER trg_event_presentation_update_scope BEFORE UPDATE ON event_presentations WHEN NEW.deleted_at IS NULL BEGIN
    SELECT CASE WHEN NOT EXISTS (
        SELECT 1 FROM event_work_links l JOIN story_events e ON e.id=l.event_id AND e.project_id=l.project_id
        JOIN works w ON w.id=l.work_id AND w.project_id=l.project_id JOIN story_nodes n ON n.id=NEW.node_id AND n.work_id=w.id
        WHERE l.id=NEW.event_work_link_id AND l.project_id=NEW.project_id AND l.event_id=NEW.event_id AND l.work_id=NEW.work_id
          AND l.status='active' AND e.deleted_at IS NULL AND e.status<>'archived' AND w.deleted_at IS NULL AND w.archived_at IS NULL AND n.deleted_at IS NULL
    ) OR (NEW.viewpoint_character_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM characters c
        WHERE c.id=NEW.viewpoint_character_id AND c.project_id=NEW.project_id AND c.deleted_at IS NULL AND c.status<>'archived'))
    THEN RAISE(ABORT,'presentation requires active same-scope identities') END;
END;
CREATE TRIGGER trg_event_presentation_keep_history BEFORE DELETE ON event_presentations
BEGIN SELECT RAISE(ABORT,'terminate presentations explicitly; preserve their identity'); END;

CREATE TRIGGER trg_inciting_profile_identity BEFORE UPDATE OF event_id,project_id ON inciting_incident_profiles
WHEN NEW.event_id IS NOT OLD.event_id OR NEW.project_id IS NOT OLD.project_id
BEGIN SELECT RAISE(ABORT,'incident profile identity cannot be reassigned'); END;
CREATE TRIGGER trg_inciting_profile_insert_scope BEFORE INSERT ON inciting_incident_profiles WHEN NEW.deleted_at IS NULL BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM story_events e JOIN characters c ON c.project_id=e.project_id
        WHERE e.id=NEW.event_id AND c.id=NEW.protagonist_id AND e.project_id=NEW.project_id AND e.deleted_at IS NULL AND e.status<>'archived'
          AND c.deleted_at IS NULL AND c.status<>'archived') THEN RAISE(ABORT,'incident profile identities must share an active project') END;
END;
CREATE TRIGGER trg_inciting_profile_update_scope BEFORE UPDATE ON inciting_incident_profiles WHEN NEW.deleted_at IS NULL BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM story_events e JOIN characters c ON c.project_id=e.project_id
        WHERE e.id=NEW.event_id AND c.id=NEW.protagonist_id AND e.project_id=NEW.project_id AND e.deleted_at IS NULL AND e.status<>'archived'
          AND c.deleted_at IS NULL AND c.status<>'archived') THEN RAISE(ABORT,'incident profile identities must share an active project') END;
END;
CREATE TRIGGER trg_inciting_profile_keep_history BEFORE DELETE ON inciting_incident_profiles
BEGIN SELECT RAISE(ABORT,'archive incident profiles explicitly'); END;

CREATE TRIGGER trg_node_character_identity BEFORE UPDATE OF id,project_id,work_id,node_id,character_work_link_id,character_id ON story_node_character_links
WHEN NEW.id IS NOT OLD.id OR NEW.project_id IS NOT OLD.project_id OR NEW.work_id IS NOT OLD.work_id OR NEW.node_id IS NOT OLD.node_id
  OR NEW.character_work_link_id IS NOT OLD.character_work_link_id OR NEW.character_id IS NOT OLD.character_id
BEGIN SELECT RAISE(ABORT,'node character usage identity cannot be reassigned'); END;
CREATE TRIGGER trg_node_character_insert_scope BEFORE INSERT ON story_node_character_links WHEN NEW.deleted_at IS NULL BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM character_work_links l JOIN characters c ON c.id=l.character_id AND c.project_id=l.project_id
        JOIN works w ON w.id=l.work_id AND w.project_id=l.project_id JOIN story_nodes n ON n.id=NEW.node_id AND n.work_id=w.id
        WHERE l.id=NEW.character_work_link_id AND l.project_id=NEW.project_id AND l.character_id=NEW.character_id AND l.work_id=NEW.work_id
          AND l.status='active' AND c.deleted_at IS NULL AND c.status<>'archived' AND w.deleted_at IS NULL AND w.archived_at IS NULL AND n.deleted_at IS NULL)
    THEN RAISE(ABORT,'node character usage requires active same-work identities') END;
END;
CREATE TRIGGER trg_node_character_update_scope BEFORE UPDATE ON story_node_character_links WHEN NEW.deleted_at IS NULL BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM character_work_links l JOIN characters c ON c.id=l.character_id AND c.project_id=l.project_id
        JOIN works w ON w.id=l.work_id AND w.project_id=l.project_id JOIN story_nodes n ON n.id=NEW.node_id AND n.work_id=w.id
        WHERE l.id=NEW.character_work_link_id AND l.project_id=NEW.project_id AND l.character_id=NEW.character_id AND l.work_id=NEW.work_id
          AND l.status='active' AND c.deleted_at IS NULL AND c.status<>'archived' AND w.deleted_at IS NULL AND w.archived_at IS NULL AND n.deleted_at IS NULL)
    THEN RAISE(ABORT,'node character usage requires active same-work identities') END;
END;
CREATE TRIGGER trg_node_character_keep_history BEFORE DELETE ON story_node_character_links
BEGIN SELECT RAISE(ABORT,'terminate node character usage explicitly'); END;

CREATE TRIGGER trg_event_work_usage_dependencies BEFORE UPDATE OF status ON event_work_links
WHEN NEW.status<>'active' AND EXISTS(SELECT 1 FROM event_presentations p WHERE p.event_work_link_id=OLD.id AND p.deleted_at IS NULL)
BEGIN SELECT RAISE(ABORT,'event work usage still has live presentations'); END;
CREATE TRIGGER trg_character_work_usage_dependencies BEFORE UPDATE OF status ON character_work_links
WHEN NEW.status<>'active' AND (EXISTS(SELECT 1 FROM story_node_character_links l WHERE l.character_work_link_id=OLD.id AND l.deleted_at IS NULL)
    OR EXISTS(SELECT 1 FROM event_presentations p WHERE p.work_id=OLD.work_id AND p.viewpoint_character_id=OLD.character_id AND p.deleted_at IS NULL))
BEGIN SELECT RAISE(ABORT,'character work usage still has live scene dependencies'); END;
CREATE TRIGGER trg_event_canonical_usage_dependencies BEFORE UPDATE OF status,deleted_at ON story_events
WHEN (NEW.status='archived' OR NEW.deleted_at IS NOT NULL) AND
    (EXISTS(SELECT 1 FROM event_presentations p WHERE p.event_id=OLD.id AND p.deleted_at IS NULL)
     OR EXISTS(SELECT 1 FROM inciting_incident_profiles p WHERE p.event_id=OLD.id AND p.deleted_at IS NULL))
BEGIN SELECT RAISE(ABORT,'canonical event still has live narrative dependencies'); END;
CREATE TRIGGER trg_character_canonical_usage_dependencies BEFORE UPDATE OF status,deleted_at ON characters
WHEN (NEW.status='archived' OR NEW.deleted_at IS NOT NULL) AND
    (EXISTS(SELECT 1 FROM story_node_character_links l WHERE l.character_id=OLD.id AND l.deleted_at IS NULL)
     OR EXISTS(SELECT 1 FROM event_presentations p WHERE p.viewpoint_character_id=OLD.id AND p.deleted_at IS NULL)
     OR EXISTS(SELECT 1 FROM inciting_incident_profiles p WHERE p.protagonist_id=OLD.id AND p.deleted_at IS NULL))
BEGIN SELECT RAISE(ABORT,'canonical character still has live narrative dependencies'); END;
