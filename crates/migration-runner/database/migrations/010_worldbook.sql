-- Development D05 World and D07 Lore. Scope follows ADR-003; no work owns a fact.
CREATE TABLE worlds (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 200),
    description TEXT NOT NULL DEFAULT '',
    world_type TEXT NOT NULL CHECK(world_type IN ('main','parallel','alternate','pocket','custom')),
    parent_world_id TEXT,
    time_rules_json TEXT NOT NULL DEFAULT '{}' CHECK(json_type(time_rules_json)='object'),
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_type(metadata_json)='object'),
    status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('draft','active','archived')),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(id, project_id),
    CHECK(parent_world_id IS NULL OR parent_world_id<>id),
    FOREIGN KEY(parent_world_id,project_id) REFERENCES worlds(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_worlds_project_status ON worlds(project_id,world_type,status);
CREATE INDEX idx_worlds_parent ON worlds(parent_world_id,project_id);

CREATE TRIGGER trg_world_keep_identity BEFORE UPDATE OF id,project_id ON worlds
WHEN NEW.id IS NOT OLD.id OR NEW.project_id IS NOT OLD.project_id
BEGIN
    SELECT RAISE(ABORT, 'world identity is immutable');
END;

CREATE TRIGGER trg_world_hierarchy_insert BEFORE INSERT ON worlds
WHEN NEW.parent_world_id IS NOT NULL
BEGIN
    SELECT CASE WHEN EXISTS(
        WITH RECURSIVE ancestors(id) AS (
            SELECT NEW.parent_world_id
            UNION
            SELECT w.parent_world_id FROM worlds w JOIN ancestors a ON a.id=w.id
            WHERE w.project_id=NEW.project_id AND w.parent_world_id IS NOT NULL
        )
        SELECT 1 FROM ancestors WHERE id=NEW.id
    ) THEN RAISE(ABORT, 'world hierarchy cannot form a cycle') END;
END;

CREATE TRIGGER trg_world_hierarchy_update BEFORE UPDATE OF parent_world_id ON worlds
WHEN NEW.parent_world_id IS NOT NULL
BEGIN
    SELECT CASE WHEN EXISTS(
        WITH RECURSIVE ancestors(id) AS (
            SELECT NEW.parent_world_id
            UNION
            SELECT w.parent_world_id FROM worlds w JOIN ancestors a ON a.id=w.id
            WHERE w.project_id=NEW.project_id AND w.parent_world_id IS NOT NULL
        )
        SELECT 1 FROM ancestors WHERE id=NEW.id
    ) THEN RAISE(ABORT, 'world hierarchy cannot form a cycle') END;
END;

CREATE TABLE lore_entities (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    world_id TEXT,
    entity_type TEXT NOT NULL CHECK(length(trim(entity_type)) BETWEEN 1 AND 200),
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 200),
    description TEXT NOT NULL DEFAULT '',
    profile_document_id TEXT,
    profile_document_work_id TEXT,
    cover_asset_id TEXT,
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_type(metadata_json)='object'),
    status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('draft','active','archived')),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(id, project_id),
    CHECK((profile_document_id IS NULL)=(profile_document_work_id IS NULL)),
    FOREIGN KEY(world_id,project_id) REFERENCES worlds(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(profile_document_id,profile_document_work_id) REFERENCES documents(id,work_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(profile_document_work_id,project_id) REFERENCES works(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(cover_asset_id,project_id) REFERENCES assets(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_lore_project_type ON lore_entities(project_id,entity_type,status);
CREATE INDEX idx_lore_world_type ON lore_entities(world_id,entity_type);
CREATE INDEX idx_lore_project_name ON lore_entities(project_id,name);

CREATE TRIGGER trg_lore_register_subject AFTER INSERT ON lore_entities
BEGIN
    INSERT INTO revision_subjects(subject_type,subject_id,project_id,lifecycle_state,registered_at,updated_at)
    VALUES('lore_entity',NEW.id,NEW.project_id,CASE
        WHEN NEW.deleted_at IS NOT NULL THEN 'deleted'
        WHEN NEW.status='archived' THEN 'archived' ELSE 'active' END,NEW.created_at,NEW.updated_at);
END;

CREATE TRIGGER trg_lore_subject_state AFTER UPDATE OF status,deleted_at,updated_at ON lore_entities
BEGIN
    UPDATE revision_subjects SET lifecycle_state=CASE WHEN NEW.deleted_at IS NOT NULL THEN 'deleted'
        WHEN NEW.status='archived' THEN 'archived' ELSE 'active' END,updated_at=NEW.updated_at
    WHERE subject_type='lore_entity' AND subject_id=NEW.id AND project_id=NEW.project_id;
END;

CREATE TRIGGER trg_lore_keep_identity BEFORE UPDATE OF id,project_id ON lore_entities
WHEN NEW.id IS NOT OLD.id OR NEW.project_id IS NOT OLD.project_id
BEGIN
    SELECT RAISE(ABORT, 'canonical lore identity is immutable');
END;

CREATE TRIGGER trg_lore_keep_history BEFORE DELETE ON lore_entities
BEGIN
    SELECT RAISE(ABORT, 'canonical lore history must be preserved');
END;

CREATE TABLE lore_relations (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    source_entity_id TEXT NOT NULL,
    target_entity_id TEXT NOT NULL,
    relation_type TEXT NOT NULL CHECK(length(trim(relation_type)) BETWEEN 1 AND 200),
    description TEXT NOT NULL DEFAULT '',
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','archived')),
    UNIQUE(id,project_id),
    CHECK(source_entity_id<>target_entity_id),
    FOREIGN KEY(source_entity_id,project_id) REFERENCES lore_entities(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(target_entity_id,project_id) REFERENCES lore_entities(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_lore_relations_project ON lore_relations(project_id,status);
CREATE INDEX idx_lore_relations_source ON lore_relations(source_entity_id,relation_type);
CREATE INDEX idx_lore_relations_target ON lore_relations(target_entity_id,relation_type);

-- Pending review is a separate workflow record. A confirmed or rejected proposal
-- remains available for audit; only confirmation mutates its canonical target.
CREATE TABLE lore_proposals (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    entity_id TEXT,
    base_revision INTEGER CHECK(base_revision BETWEEN 1 AND 9007199254740991),
    world_id TEXT,
    fields_json TEXT NOT NULL CHECK(json_type(fields_json)='object'),
    stage TEXT NOT NULL DEFAULT 'proposal' CHECK(stage IN ('proposal','pending','confirmed','rejected')),
    resolved_entity_id TEXT,
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(id,project_id),
    CHECK((entity_id IS NULL)=(base_revision IS NULL)),
    CHECK((stage='confirmed')=(resolved_entity_id IS NOT NULL)),
    CHECK(resolved_entity_id IS NULL OR entity_id IS NULL OR resolved_entity_id=entity_id),
    CHECK(json_extract(fields_json,'$.worldId') IS world_id),
    FOREIGN KEY(entity_id,project_id) REFERENCES lore_entities(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(resolved_entity_id,project_id) REFERENCES lore_entities(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(world_id,project_id) REFERENCES worlds(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_lore_proposals_project ON lore_proposals(project_id,stage,created_at);
CREATE INDEX idx_lore_proposals_entity ON lore_proposals(entity_id,project_id);

CREATE TRIGGER trg_lore_proposals_transition BEFORE UPDATE ON lore_proposals
WHEN OLD.id IS NOT NEW.id OR OLD.project_id IS NOT NEW.project_id
  OR OLD.entity_id IS NOT NEW.entity_id OR OLD.base_revision IS NOT NEW.base_revision
  OR OLD.world_id IS NOT NEW.world_id OR OLD.fields_json IS NOT NEW.fields_json
  OR OLD.created_at IS NOT NEW.created_at OR NEW.revision<>OLD.revision+1
  OR NOT ((OLD.stage='proposal' AND NEW.stage IN ('pending','rejected'))
       OR (OLD.stage='pending' AND NEW.stage IN ('confirmed','rejected')))
BEGIN
    SELECT RAISE(ABORT, 'invalid lore proposal transition');
END;

CREATE TRIGGER trg_lore_proposals_keep_history BEFORE DELETE ON lore_proposals
BEGIN
    SELECT RAISE(ABORT, 'lore proposal history must be preserved');
END;

-- Typed usage endpoints have real foreign keys and stable linkage IDs.

CREATE TABLE lore_work_usages (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    lore_entity_id TEXT NOT NULL,
    work_id TEXT NOT NULL,
    usage_role TEXT NOT NULL CHECK(length(trim(usage_role)) BETWEEN 1 AND 200),
    alias TEXT NOT NULL DEFAULT '',
    context_note TEXT NOT NULL DEFAULT '',
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    FOREIGN KEY(lore_entity_id,project_id) REFERENCES lore_entities(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(work_id,project_id) REFERENCES works(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_lore_work_usages_entity ON lore_work_usages(project_id,lore_entity_id);
CREATE INDEX idx_lore_work_usages_target ON lore_work_usages(work_id,project_id);

CREATE TABLE lore_story_node_usages (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    lore_entity_id TEXT NOT NULL,
    node_id TEXT NOT NULL,
    work_id TEXT NOT NULL,
    usage_role TEXT NOT NULL CHECK(length(trim(usage_role)) BETWEEN 1 AND 200),
    alias TEXT NOT NULL DEFAULT '',
    context_note TEXT NOT NULL DEFAULT '',
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    FOREIGN KEY(lore_entity_id,project_id) REFERENCES lore_entities(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(node_id,work_id) REFERENCES story_nodes(id,work_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(work_id,project_id) REFERENCES works(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_lore_story_node_usages_entity ON lore_story_node_usages(project_id,lore_entity_id);
CREATE INDEX idx_lore_story_node_usages_target ON lore_story_node_usages(node_id,project_id);

CREATE TABLE lore_story_event_usages (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    lore_entity_id TEXT NOT NULL,
    event_id TEXT NOT NULL,
    usage_role TEXT NOT NULL CHECK(length(trim(usage_role)) BETWEEN 1 AND 200),
    alias TEXT NOT NULL DEFAULT '',
    context_note TEXT NOT NULL DEFAULT '',
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    FOREIGN KEY(lore_entity_id,project_id) REFERENCES lore_entities(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(event_id,project_id) REFERENCES story_events(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_lore_story_event_usages_entity ON lore_story_event_usages(project_id,lore_entity_id);
CREATE INDEX idx_lore_story_event_usages_target ON lore_story_event_usages(event_id,project_id);

CREATE TABLE lore_document_usages (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    lore_entity_id TEXT NOT NULL,
    document_id TEXT NOT NULL,
    work_id TEXT NOT NULL,
    usage_role TEXT NOT NULL CHECK(length(trim(usage_role)) BETWEEN 1 AND 200),
    alias TEXT NOT NULL DEFAULT '',
    context_note TEXT NOT NULL DEFAULT '',
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    FOREIGN KEY(lore_entity_id,project_id) REFERENCES lore_entities(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(document_id,work_id) REFERENCES documents(id,work_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(work_id,project_id) REFERENCES works(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_lore_document_usages_entity ON lore_document_usages(project_id,lore_entity_id);
CREATE INDEX idx_lore_document_usages_target ON lore_document_usages(document_id,project_id);

CREATE TABLE lore_character_usages (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    lore_entity_id TEXT NOT NULL,
    character_id TEXT NOT NULL,
    usage_role TEXT NOT NULL CHECK(length(trim(usage_role)) BETWEEN 1 AND 200),
    alias TEXT NOT NULL DEFAULT '',
    context_note TEXT NOT NULL DEFAULT '',
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    FOREIGN KEY(lore_entity_id,project_id) REFERENCES lore_entities(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(character_id,project_id) REFERENCES characters(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_lore_character_usages_entity ON lore_character_usages(project_id,lore_entity_id);
CREATE INDEX idx_lore_character_usages_target ON lore_character_usages(character_id,project_id);
