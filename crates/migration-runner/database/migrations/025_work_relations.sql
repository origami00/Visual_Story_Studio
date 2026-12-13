-- D01 WorkRelation. Editors choose the meaning of a directed link. Symmetric
-- or reciprocal relationships are permitted. Ending a link retains its identity.
CREATE TABLE work_relations (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    source_work_id TEXT NOT NULL,
    target_work_id TEXT NOT NULL,
    relation_type TEXT NOT NULL CHECK(length(trim(relation_type)) BETWEEN 1 AND 100),
    description TEXT NOT NULL DEFAULT '' CHECK(length(description)<=4000),
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_type(metadata_json)='object'),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at AND deleted_at<=updated_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    CHECK(source_work_id<>target_work_id),
    UNIQUE(id,project_id),
    FOREIGN KEY(source_work_id,project_id) REFERENCES works(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(target_work_id,project_id) REFERENCES works(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX uq_work_relation_active ON work_relations(source_work_id,target_work_id,relation_type)
    WHERE deleted_at IS NULL;
CREATE INDEX idx_work_relation_source ON work_relations(source_work_id,relation_type);
CREATE INDEX idx_work_relation_target ON work_relations(target_work_id,relation_type);
CREATE INDEX idx_work_relations_project ON work_relations(project_id,deleted_at,id);

CREATE TRIGGER trg_work_relation_identity
BEFORE UPDATE ON work_relations
WHEN NEW.id<>OLD.id OR NEW.project_id<>OLD.project_id OR NEW.source_work_id<>OLD.source_work_id
 OR NEW.target_work_id<>OLD.target_work_id OR NEW.created_at<>OLD.created_at
 OR NEW.revision<>OLD.revision+1 OR NEW.updated_at<=OLD.updated_at
BEGIN SELECT RAISE(ABORT,'WORK_RELATION_CONFLICT'); END;
