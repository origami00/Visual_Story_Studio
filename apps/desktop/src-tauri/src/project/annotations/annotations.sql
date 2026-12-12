-- Additive fragment for the desktop project migration. No runtime DDL.
-- Other target types can have their own typed foreign keys. Document comments
-- always carry the owning Work and Project. No dependency on revision_subjects.
CREATE TABLE comments (
    id TEXT NOT NULL PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE RESTRICT,
    work_id TEXT,
    target_entity_type TEXT NOT NULL CHECK (length(target_entity_type) > 0),
    target_entity_id TEXT NOT NULL CHECK (length(target_entity_id) > 0),
    document_id TEXT GENERATED ALWAYS AS
        (CASE WHEN target_entity_type='document' THEN target_entity_id END) STORED,
    comment_type TEXT NOT NULL CHECK (length(comment_type) > 0),
    body TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('open','resolved','dismissed')),
    source TEXT NOT NULL CHECK (length(source) > 0),
    author_id TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision BETWEEN 1 AND 9007199254740991),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL CHECK (updated_at >= created_at),
    CHECK (target_entity_type <> 'document' OR work_id IS NOT NULL),
    FOREIGN KEY (work_id,project_id) REFERENCES works(id,project_id) ON DELETE RESTRICT,
    FOREIGN KEY (document_id,work_id) REFERENCES documents(id,work_id) ON DELETE RESTRICT,
    UNIQUE (id,document_id)
) STRICT;

CREATE INDEX idx_comments_target ON comments(project_id,target_entity_type,target_entity_id,status);
CREATE INDEX idx_comments_document ON comments(document_id,work_id);
CREATE INDEX idx_comments_work ON comments(work_id,project_id);

CREATE TABLE content_anchors (
    id TEXT NOT NULL PRIMARY KEY,
    comment_id TEXT NOT NULL REFERENCES comments(id) ON DELETE RESTRICT,
    content_block_id TEXT NOT NULL REFERENCES content_blocks(id) ON DELETE RESTRICT,
    document_id TEXT,
    document_item_id TEXT,
    block_revision INTEGER NOT NULL CHECK (block_revision BETWEEN 1 AND 9007199254740991),
    anchor_type TEXT NOT NULL CHECK (length(anchor_type) > 0),
    anchor_data_json TEXT NOT NULL CHECK (json_valid(anchor_data_json)),
    context_snapshot_json TEXT NOT NULL CHECK (json_valid(context_snapshot_json)),
    status TEXT NOT NULL CHECK (status IN ('active','orphaned')),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL CHECK (updated_at >= created_at),
    CHECK ((document_item_id IS NULL) = (document_id IS NULL)),
    CHECK (anchor_type NOT IN ('vss.bookmark.v1','vss.note.v1') OR document_id IS NOT NULL),
    FOREIGN KEY (comment_id,document_id) REFERENCES comments(id,document_id) ON DELETE RESTRICT,
    FOREIGN KEY (document_item_id,document_id) REFERENCES document_items(id,document_id) ON DELETE RESTRICT,
    FOREIGN KEY (content_block_id,document_id) REFERENCES content_blocks(id,owner_document_id) ON DELETE RESTRICT
) STRICT;

CREATE INDEX idx_anchors_comment ON content_anchors(comment_id,document_id);
CREATE INDEX idx_anchors_block ON content_anchors(content_block_id,document_id);
CREATE INDEX idx_anchors_placement ON content_anchors(document_item_id,document_id);
CREATE INDEX idx_anchors_document ON content_anchors(document_id,status);
CREATE UNIQUE INDEX idx_anchors_writer ON content_anchors(comment_id)
    WHERE anchor_type IN ('vss.bookmark.v1','vss.note.v1');
