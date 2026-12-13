-- Visual Story Studio D02 / frozen entity dictionary 3.4 StoryNodeRelation.
-- Coordinator registers this version after 006_work_metadata and later approved
-- migrations. Execute with foreign_keys=ON inside BEGIN IMMEDIATE.
-- No legacy rows are rewritten; an interrupted DDL transaction rolls back.
-- After relationships have been created, recovery must preserve this table and
-- its history. Do not silently downgrade or drop it when opening with an old app.
CREATE TABLE story_node_relations (
    id TEXT PRIMARY KEY CHECK(length(trim(id)) > 0),
    work_id TEXT NOT NULL,
    source_node_id TEXT NOT NULL,
    target_node_id TEXT NOT NULL,
    relation_type TEXT NOT NULL CHECK(length(trim(relation_type)) > 0),
    description TEXT NOT NULL DEFAULT '',
    metadata_json TEXT NOT NULL DEFAULT '{}'
        CHECK(json_valid(metadata_json) AND json_type(metadata_json)='object'),
    revision INTEGER NOT NULL DEFAULT 1
        CHECK(typeof(revision)='integer' AND revision>=1),
    created_at INTEGER NOT NULL CHECK(typeof(created_at)='integer' AND created_at>=0),
    updated_at INTEGER NOT NULL CHECK(typeof(updated_at)='integer' AND updated_at>=created_at),
    deleted_at INTEGER
        CHECK(deleted_at IS NULL OR (typeof(deleted_at)='integer' AND deleted_at>=created_at)),
    CHECK(source_node_id <> target_node_id),
    UNIQUE(id,work_id),
    FOREIGN KEY(work_id) REFERENCES works(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(source_node_id,work_id) REFERENCES story_nodes(id,work_id)
        ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(target_node_id,work_id) REFERENCES story_nodes(id,work_id)
        ON UPDATE RESTRICT ON DELETE RESTRICT
);

-- Several notes may share a semantic edge. Each note keeps its own stable ID
-- in native scene metadata; reopening one note must not remove another note.
CREATE UNIQUE INDEX uq_story_node_relations_active_pair
ON story_node_relations(work_id,source_node_id,target_node_id,relation_type)
WHERE deleted_at IS NULL;
CREATE INDEX idx_story_node_relations_source_type
ON story_node_relations(source_node_id,relation_type,deleted_at);
CREATE INDEX idx_story_node_relations_target_type
ON story_node_relations(target_node_id,relation_type,deleted_at);
CREATE INDEX idx_story_node_relations_work
ON story_node_relations(work_id,deleted_at,id);
