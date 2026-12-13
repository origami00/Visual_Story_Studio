-- VSS P0-06-ANNOTATIONS. Additive physical implementation of Frozen V1.1
-- Comment / ContentAnchor + ADR-008/010. Requires the approved preceding
-- migrations, foreign_keys=ON, recursive_triggers=ON, BEGIN IMMEDIATE.
-- This first typed target is Document; no entity_registry/revision_subjects use.
CREATE TABLE comments (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT,
    target_entity_type TEXT NOT NULL CHECK(target_entity_type='document'),
    target_entity_id TEXT NOT NULL REFERENCES documents(id) ON DELETE RESTRICT,
    comment_type TEXT NOT NULL CHECK(comment_type IN
      ('bookmark','author_note','narrative_issue','logic_issue','continuity_issue','revision_request')),
    body TEXT NOT NULL CHECK(length(body)<=4096),
    status TEXT NOT NULL CHECK(status IN ('open','resolved','dismissed')),
    source TEXT NOT NULL CHECK(source='user'),
    author_id TEXT NOT NULL CHECK(length(author_id)=36),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(id,target_entity_id)
);
CREATE INDEX idx_comments_document ON comments(project_id,target_entity_id,status,updated_at);

CREATE TABLE content_anchors (
    id TEXT PRIMARY KEY,
    comment_id TEXT NOT NULL UNIQUE,
    document_id TEXT NOT NULL,
    document_item_id TEXT NOT NULL,
    content_block_id TEXT NOT NULL REFERENCES content_blocks(id) ON DELETE RESTRICT,
    anchor_type TEXT NOT NULL CHECK(anchor_type='text_range'),
    anchor_data_json TEXT NOT NULL CHECK(COALESCE(json_valid(anchor_data_json)
      AND json_type(anchor_data_json)='object'
      AND json_extract(anchor_data_json,'$.schema')=1
      AND json_type(anchor_data_json,'$.start')='integer'
      AND json_extract(anchor_data_json,'$.start')>=0
      AND json_type(anchor_data_json,'$.quote')='text'
      AND length(json_extract(anchor_data_json,'$.quote')) BETWEEN 1 AND 4096
      AND json_type(anchor_data_json,'$.prefix')='text'
      AND json_type(anchor_data_json,'$.suffix')='text'
      AND length(json_extract(anchor_data_json,'$.prefix'))<=96
      AND length(json_extract(anchor_data_json,'$.suffix'))<=96
      AND json_type(anchor_data_json,'$.block_revision')='integer'
      AND json_extract(anchor_data_json,'$.block_revision')>=1
      AND json_type(anchor_data_json,'$.body_sha256')='text'
      AND length(json_extract(anchor_data_json,'$.body_sha256'))=64,0)),
    fingerprint_sha256 TEXT NOT NULL CHECK(length(fingerprint_sha256)=64
      AND fingerprint_sha256 NOT GLOB '*[^0-9a-f]*'),
    status TEXT NOT NULL CHECK(status IN ('attached','orphaned')),
    context_snapshot TEXT NOT NULL CHECK(length(context_snapshot)<=4288),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    FOREIGN KEY(comment_id,document_id) REFERENCES comments(id,target_entity_id) ON DELETE RESTRICT,
    FOREIGN KEY(document_item_id,document_id) REFERENCES document_items(id,document_id) ON DELETE RESTRICT
);
CREATE INDEX idx_content_anchors_block ON content_anchors(content_block_id,status);
CREATE INDEX idx_content_anchors_document ON content_anchors(document_id,document_item_id);

CREATE TRIGGER trg_comments_scope_insert BEFORE INSERT ON comments
WHEN NOT EXISTS (SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id
  WHERE d.id=NEW.target_entity_id AND w.project_id=NEW.project_id
    AND d.deleted_at IS NULL AND w.deleted_at IS NULL)
BEGIN SELECT RAISE(ABORT,'Comment requires a live Document in its Project'); END;
CREATE TRIGGER trg_comments_scope_update BEFORE UPDATE ON comments
WHEN NEW.id IS NOT OLD.id OR NEW.project_id IS NOT OLD.project_id
  OR NEW.target_entity_type IS NOT OLD.target_entity_type OR NEW.target_entity_id IS NOT OLD.target_entity_id
  OR NEW.author_id IS NOT OLD.author_id OR NEW.source IS NOT OLD.source
  OR NEW.comment_type IS NOT OLD.comment_type OR NEW.created_at IS NOT OLD.created_at
  OR NEW.revision<>OLD.revision+1
BEGIN SELECT RAISE(ABORT,'Comment identity is immutable and revision must advance once'); END;
CREATE TRIGGER trg_comments_preserve_document_scope BEFORE UPDATE OF work_id ON documents
WHEN EXISTS (SELECT 1 FROM comments c WHERE c.target_entity_id=OLD.id
  AND c.project_id IS NOT (SELECT project_id FROM works WHERE id=NEW.work_id))
BEGIN SELECT RAISE(ABORT,'Document move would invalidate Comment Project scope'); END;
CREATE TRIGGER trg_comments_preserve_work_scope BEFORE UPDATE OF project_id ON works
WHEN EXISTS (SELECT 1 FROM comments c JOIN documents d ON d.id=c.target_entity_id
  WHERE d.work_id=OLD.id AND c.project_id IS NOT NEW.project_id)
BEGIN SELECT RAISE(ABORT,'Work move would invalidate Comment Project scope'); END;

CREATE TRIGGER trg_content_anchors_scope_insert BEFORE INSERT ON content_anchors
WHEN NOT EXISTS (SELECT 1 FROM content_blocks b WHERE b.id=NEW.content_block_id
  AND b.owner_document_id=NEW.document_id)
  OR (NEW.status='attached' AND NOT EXISTS (SELECT 1 FROM document_items i
    JOIN content_blocks b ON b.id=i.standalone_content_block_id
    WHERE i.id=NEW.document_item_id AND i.document_id=NEW.document_id
      AND b.id=NEW.content_block_id AND b.deleted_at IS NULL))
BEGIN SELECT RAISE(ABORT,'ContentAnchor requires its own Document placement and ContentBlock'); END;
CREATE TRIGGER trg_content_anchors_scope_update BEFORE UPDATE ON content_anchors
WHEN NEW.id IS NOT OLD.id OR NEW.comment_id IS NOT OLD.comment_id
  OR NEW.document_id IS NOT OLD.document_id OR NEW.anchor_type IS NOT OLD.anchor_type
  OR NEW.created_at IS NOT OLD.created_at OR NEW.revision<>OLD.revision+1
  OR NOT EXISTS (SELECT 1 FROM content_blocks b WHERE b.id=NEW.content_block_id
    AND b.owner_document_id=NEW.document_id)
  OR (NEW.status='attached' AND NOT EXISTS (SELECT 1 FROM document_items i
    JOIN content_blocks b ON b.id=i.standalone_content_block_id
    WHERE i.id=NEW.document_item_id AND i.document_id=NEW.document_id
      AND b.id=NEW.content_block_id AND b.deleted_at IS NULL))
BEGIN SELECT RAISE(ABORT,'ContentAnchor scope or revision conflict'); END;
CREATE TRIGGER trg_content_anchors_preserve_owner BEFORE UPDATE OF owner_document_id,owner_variant_id ON content_blocks
WHEN EXISTS (SELECT 1 FROM content_anchors a WHERE a.content_block_id=OLD.id
  AND a.document_id IS NOT NEW.owner_document_id)
BEGIN SELECT RAISE(ABORT,'ContentBlock owner change would invalidate a ContentAnchor'); END;

-- Dismiss/reattach are explicit commands; retained annotations are never erased.
CREATE TRIGGER trg_comments_no_delete BEFORE DELETE ON comments
BEGIN SELECT RAISE(ABORT,'Comments must be dismissed, not deleted'); END;
CREATE TRIGGER trg_content_anchors_no_delete BEFORE DELETE ON content_anchors
BEGIN SELECT RAISE(ABORT,'ContentAnchors must be retained as orphaned'); END;
