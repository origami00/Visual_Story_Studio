
PRAGMA foreign_keys = ON;

CREATE TABLE projects (
 id TEXT PRIMARY KEY, name TEXT NOT NULL CHECK(length(trim(name))>0),
 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, deleted_at INTEGER
);

CREATE TABLE works (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL, name TEXT NOT NULL,
 work_type TEXT NOT NULL DEFAULT 'novel', created_at INTEGER NOT NULL,
 updated_at INTEGER NOT NULL, deleted_at INTEGER,
 UNIQUE(id,project_id),
 FOREIGN KEY(project_id) REFERENCES projects(id) ON DELETE RESTRICT
);
CREATE INDEX idx_works_project ON works(project_id,deleted_at);

CREATE TABLE structure_templates (
 id TEXT PRIMARY KEY, project_id TEXT NOT NULL, name TEXT NOT NULL,
 description TEXT, version INTEGER NOT NULL DEFAULT 1 CHECK(version>=1),
 is_system INTEGER NOT NULL DEFAULT 0 CHECK(is_system IN(0,1)),
 status TEXT NOT NULL DEFAULT 'active' CHECK(status IN('active','archived')),
 settings_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(settings_json)),
 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, deleted_at INTEGER,
 UNIQUE(id,project_id),
 FOREIGN KEY(project_id) REFERENCES projects(id) ON DELETE RESTRICT
);
CREATE INDEX idx_templates_project_status ON structure_templates(project_id,status);

CREATE TABLE structure_levels (
 id TEXT PRIMARY KEY, template_id TEXT NOT NULL,
 level_index INTEGER NOT NULL CHECK(level_index>=0),
 level_name TEXT NOT NULL, node_type TEXT NOT NULL DEFAULT 'container'
   CHECK(node_type IN('container','terminal')),
 allow_text INTEGER NOT NULL DEFAULT 1 CHECK(allow_text IN(0,1)),
 allow_image INTEGER NOT NULL DEFAULT 0 CHECK(allow_image IN(0,1)),
 allow_video INTEGER NOT NULL DEFAULT 0 CHECK(allow_video IN(0,1)),
 allow_children INTEGER NOT NULL DEFAULT 1 CHECK(allow_children IN(0,1)),
 editor_template_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(editor_template_json)),
 allowed_block_types_json TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(allowed_block_types_json)),
 default_block_types_json TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(default_block_types_json)),
 allowed_editor_modes_json TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(allowed_editor_modes_json)),
 curve_enabled INTEGER NOT NULL DEFAULT 0 CHECK(curve_enabled IN(0,1)),
 settings_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(settings_json)),
 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
 CHECK(node_type<>'terminal' OR allow_children=0),
 UNIQUE(template_id,level_index), UNIQUE(template_id,level_name), UNIQUE(id,template_id),
 FOREIGN KEY(template_id) REFERENCES structure_templates(id) ON DELETE RESTRICT
);

CREATE TABLE story_nodes (
 id TEXT PRIMARY KEY, work_id TEXT NOT NULL, template_id TEXT NOT NULL,
 level_id TEXT NOT NULL, parent_id TEXT, title TEXT NOT NULL,
 summary TEXT, description TEXT, sort_order INTEGER NOT NULL DEFAULT 0,
 status TEXT NOT NULL DEFAULT 'draft', cover_asset_id TEXT,
 metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json)),
 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, deleted_at INTEGER,
 revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>=1),
 UNIQUE(id,work_id), UNIQUE(id,template_id),
 FOREIGN KEY(work_id) REFERENCES works(id) ON DELETE RESTRICT,
 FOREIGN KEY(template_id) REFERENCES structure_templates(id) ON DELETE RESTRICT,
 FOREIGN KEY(level_id,template_id) REFERENCES structure_levels(id,template_id) ON DELETE RESTRICT,
 FOREIGN KEY(parent_id,work_id) REFERENCES story_nodes(id,work_id) ON DELETE RESTRICT
);
CREATE INDEX idx_nodes_work_deleted ON story_nodes(work_id,deleted_at);
CREATE INDEX idx_nodes_parent_order ON story_nodes(parent_id,sort_order);
CREATE UNIQUE INDEX uq_nodes_root_order ON story_nodes(work_id,template_id,sort_order)
 WHERE parent_id IS NULL AND deleted_at IS NULL;
CREATE UNIQUE INDEX uq_nodes_child_order ON story_nodes(work_id,parent_id,sort_order)
 WHERE parent_id IS NOT NULL AND deleted_at IS NULL;

CREATE TRIGGER trg_node_validate_insert BEFORE INSERT ON story_nodes BEGIN
 SELECT CASE WHEN NOT EXISTS (
  SELECT 1 FROM works w JOIN structure_templates t ON t.id=NEW.template_id
  WHERE w.id=NEW.work_id AND w.project_id=t.project_id
 ) THEN RAISE(ABORT,'node work/template project mismatch') END;
 SELECT CASE WHEN NEW.parent_id IS NOT NULL AND NOT EXISTS (
  SELECT 1 FROM story_nodes p
  JOIN structure_levels pl ON pl.id=p.level_id
  JOIN structure_levels cl ON cl.id=NEW.level_id
  WHERE p.id=NEW.parent_id AND p.work_id=NEW.work_id
   AND p.template_id=NEW.template_id AND pl.allow_children=1
   AND cl.level_index=pl.level_index+1
 ) THEN RAISE(ABORT,'invalid node parent or level') END;
END;

CREATE TRIGGER trg_node_validate_update
BEFORE UPDATE OF work_id,template_id,level_id,parent_id ON story_nodes BEGIN
 SELECT CASE WHEN NEW.parent_id=NEW.id THEN RAISE(ABORT,'node cannot parent itself') END;
 SELECT CASE WHEN NEW.parent_id IS NOT NULL AND NOT EXISTS (
  SELECT 1 FROM story_nodes p
  JOIN structure_levels pl ON pl.id=p.level_id
  JOIN structure_levels cl ON cl.id=NEW.level_id
  WHERE p.id=NEW.parent_id AND p.work_id=NEW.work_id
   AND p.template_id=NEW.template_id AND pl.allow_children=1
   AND cl.level_index=pl.level_index+1
 ) THEN RAISE(ABORT,'invalid node parent or level') END;
 SELECT CASE WHEN EXISTS (
  WITH RECURSIVE descendants(id) AS (
   SELECT id FROM story_nodes WHERE parent_id=NEW.id
   UNION SELECT n.id FROM story_nodes n JOIN descendants d ON n.parent_id=d.id
  ) SELECT 1 FROM descendants WHERE id=NEW.parent_id
 ) THEN RAISE(ABORT,'story node cycle') END;
END;

CREATE TABLE content_variants (
 id TEXT PRIMARY KEY, node_id TEXT NOT NULL, name TEXT NOT NULL,
 variant_type TEXT NOT NULL DEFAULT 'novel', editor_type TEXT NOT NULL DEFAULT 'novel',
 status TEXT NOT NULL DEFAULT 'draft', description TEXT,
 is_primary INTEGER NOT NULL DEFAULT 0 CHECK(is_primary IN(0,1)),
 settings_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(settings_json)),
 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, deleted_at INTEGER,
 revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>=1),
 UNIQUE(id,node_id),
 FOREIGN KEY(node_id) REFERENCES story_nodes(id) ON DELETE RESTRICT
);
CREATE INDEX idx_variants_node_status ON content_variants(node_id,status);
CREATE UNIQUE INDEX uq_variant_primary ON content_variants(node_id)
 WHERE is_primary=1 AND deleted_at IS NULL;

CREATE TABLE variant_relations (
 id TEXT PRIMARY KEY, source_variant_id TEXT NOT NULL, target_variant_id TEXT NOT NULL,
 relation_type TEXT NOT NULL CHECK(relation_type IN
 ('derived_from','copied_from','translated_from','references','alternative_to','custom')),
 description TEXT, created_at INTEGER NOT NULL,
 CHECK(source_variant_id<>target_variant_id),
 UNIQUE(source_variant_id,target_variant_id,relation_type),
 FOREIGN KEY(source_variant_id) REFERENCES content_variants(id) ON DELETE RESTRICT,
 FOREIGN KEY(target_variant_id) REFERENCES content_variants(id) ON DELETE RESTRICT
);
CREATE INDEX idx_variant_rel_source ON variant_relations(source_variant_id);
CREATE INDEX idx_variant_rel_target ON variant_relations(target_variant_id);

CREATE TABLE content_block_types (
 type_key TEXT PRIMARY KEY, display_name TEXT NOT NULL, category TEXT NOT NULL DEFAULT 'text',
 is_container INTEGER NOT NULL DEFAULT 0 CHECK(is_container IN(0,1)),
 schema_version INTEGER NOT NULL DEFAULT 1 CHECK(schema_version>=1),
 schema_json TEXT CHECK(schema_json IS NULL OR json_valid(schema_json)),
 is_system INTEGER NOT NULL DEFAULT 0 CHECK(is_system IN(0,1)),
 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
);

CREATE TABLE documents (
 id TEXT PRIMARY KEY, work_id TEXT, title TEXT NOT NULL, document_type TEXT NOT NULL DEFAULT 'notes',
 format TEXT NOT NULL DEFAULT 'prose', editor_type TEXT NOT NULL DEFAULT 'novel',
 assembly_mode TEXT NOT NULL DEFAULT 'custom' CHECK(assembly_mode IN('automatic','custom')),
 status TEXT NOT NULL DEFAULT 'draft',
 settings_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(settings_json)),
 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, deleted_at INTEGER,
 revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>=1),
 UNIQUE(id,work_id),
 FOREIGN KEY(work_id) REFERENCES works(id) ON DELETE RESTRICT
);
CREATE INDEX idx_documents_work_status ON documents(work_id,status);

CREATE TABLE content_blocks (
 id TEXT PRIMARY KEY,
 origin_variant_id TEXT, origin_document_id TEXT,
 owner_variant_id TEXT, owner_document_id TEXT,
 block_type TEXT NOT NULL, content_json TEXT NOT NULL CHECK(json_valid(content_json)),
 metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json)),
 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, deleted_at INTEGER,
 revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>=1),
 CHECK((origin_variant_id IS NOT NULL)<>(origin_document_id IS NOT NULL)),
 CHECK((owner_variant_id IS NOT NULL)<>(owner_document_id IS NOT NULL)),
 UNIQUE(id,origin_variant_id), UNIQUE(id,origin_document_id),
 UNIQUE(id,owner_variant_id), UNIQUE(id,owner_document_id),
 FOREIGN KEY(origin_variant_id) REFERENCES content_variants(id) ON DELETE RESTRICT,
 FOREIGN KEY(origin_document_id) REFERENCES documents(id) ON DELETE RESTRICT,
 FOREIGN KEY(owner_variant_id) REFERENCES content_variants(id) ON DELETE RESTRICT,
 FOREIGN KEY(owner_document_id) REFERENCES documents(id) ON DELETE RESTRICT,
 FOREIGN KEY(block_type) REFERENCES content_block_types(type_key) ON DELETE RESTRICT
);
CREATE INDEX idx_blocks_origin_variant ON content_blocks(origin_variant_id);
CREATE INDEX idx_blocks_origin_document ON content_blocks(origin_document_id);
CREATE INDEX idx_blocks_owner_variant ON content_blocks(owner_variant_id);
CREATE INDEX idx_blocks_owner_document ON content_blocks(owner_document_id);

CREATE TRIGGER trg_block_origin_immutable
BEFORE UPDATE OF origin_variant_id,origin_document_id ON content_blocks
WHEN NEW.origin_variant_id IS NOT OLD.origin_variant_id
 OR NEW.origin_document_id IS NOT OLD.origin_document_id
BEGIN SELECT RAISE(ABORT,'origin identity is immutable'); END;


CREATE TRIGGER trg_block_initial_owner_matches_origin
BEFORE INSERT ON content_blocks
BEGIN
 SELECT CASE WHEN NEW.origin_variant_id IS NOT NULL
   AND NEW.owner_variant_id IS NOT NEW.origin_variant_id
   THEN RAISE(ABORT,'new variant-origin block must initially be owned by its origin variant') END;
 SELECT CASE WHEN NEW.origin_document_id IS NOT NULL
   AND NEW.owner_document_id IS NOT NEW.origin_document_id
   THEN RAISE(ABORT,'new document-origin block must initially be owned by its origin document') END;
END;

CREATE TABLE content_variant_items (
 id TEXT PRIMARY KEY, variant_id TEXT NOT NULL, content_block_id TEXT NOT NULL,
 parent_item_id TEXT, sort_order INTEGER NOT NULL DEFAULT 0,
 inclusion_mode TEXT NOT NULL CHECK(inclusion_mode IN('owned','reference')),
 display_settings_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(display_settings_json)),
 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
 revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>=1),
 UNIQUE(id,variant_id), UNIQUE(variant_id,content_block_id),
 FOREIGN KEY(variant_id) REFERENCES content_variants(id) ON DELETE RESTRICT,
 FOREIGN KEY(content_block_id) REFERENCES content_blocks(id) ON DELETE RESTRICT,
 FOREIGN KEY(parent_item_id,variant_id)
   REFERENCES content_variant_items(id,variant_id)
   ON UPDATE NO ACTION ON DELETE RESTRICT
   DEFERRABLE INITIALLY DEFERRED
);
CREATE UNIQUE INDEX uq_cvi_owned_block ON content_variant_items(content_block_id)
 WHERE inclusion_mode='owned';
CREATE UNIQUE INDEX uq_cvi_root_order ON content_variant_items(variant_id,sort_order)
 WHERE parent_item_id IS NULL;
CREATE UNIQUE INDEX uq_cvi_child_order ON content_variant_items(variant_id,parent_item_id,sort_order)
 WHERE parent_item_id IS NOT NULL;
CREATE INDEX idx_cvi_block ON content_variant_items(content_block_id);
CREATE INDEX idx_cvi_parent_order ON content_variant_items(variant_id,parent_item_id,sort_order);

CREATE TRIGGER trg_cvi_validate_insert BEFORE INSERT ON content_variant_items BEGIN
 SELECT CASE WHEN NOT EXISTS (
  SELECT 1 FROM content_blocks b WHERE b.id=NEW.content_block_id AND b.deleted_at IS NULL
   AND ((NEW.inclusion_mode='owned' AND b.owner_variant_id=NEW.variant_id AND b.owner_document_id IS NULL)
     OR (NEW.inclusion_mode='reference' AND b.owner_variant_id IS NOT NULL
         AND b.owner_variant_id<>NEW.variant_id AND b.owner_document_id IS NULL
         AND b.origin_variant_id IS NOT NULL))
 ) THEN RAISE(ABORT,'invalid owned/reference block ownership') END;
 SELECT CASE WHEN NEW.parent_item_id IS NOT NULL AND NOT EXISTS (
  SELECT 1 FROM content_variant_items p
  JOIN content_blocks pb ON pb.id=p.content_block_id
  JOIN content_block_types bt ON bt.type_key=pb.block_type
  WHERE p.id=NEW.parent_item_id AND p.variant_id=NEW.variant_id AND bt.is_container=1
 ) THEN RAISE(ABORT,'parent must be a container in same variant') END;
END;

CREATE TRIGGER trg_cvi_validate_update
BEFORE UPDATE OF variant_id,content_block_id,inclusion_mode,parent_item_id ON content_variant_items BEGIN
 SELECT CASE WHEN NOT EXISTS (
  SELECT 1 FROM content_blocks b WHERE b.id=NEW.content_block_id AND b.deleted_at IS NULL
   AND ((NEW.inclusion_mode='owned' AND b.owner_document_id IS NULL
          AND (b.owner_variant_id=NEW.variant_id
            OR (OLD.inclusion_mode='owned' AND NEW.variant_id<>OLD.variant_id
                AND b.owner_variant_id=OLD.variant_id)))
     OR (NEW.inclusion_mode='reference' AND b.owner_variant_id IS NOT NULL
         AND b.owner_variant_id<>NEW.variant_id AND b.owner_document_id IS NULL
         AND b.origin_variant_id IS NOT NULL))
 ) THEN RAISE(ABORT,'invalid owned/reference block ownership') END;
 SELECT CASE WHEN NEW.parent_item_id IS NOT NULL AND NOT EXISTS (
  SELECT 1 FROM content_variant_items p
  JOIN content_blocks pb ON pb.id=p.content_block_id
  JOIN content_block_types bt ON bt.type_key=pb.block_type
  WHERE p.id=NEW.parent_item_id AND p.variant_id=NEW.variant_id AND bt.is_container=1
 ) THEN RAISE(ABORT,'parent must be a container in same variant') END;
 SELECT CASE WHEN NEW.parent_item_id IS NOT NULL AND EXISTS (
  WITH RECURSIVE descendants(id) AS (
   SELECT id FROM content_variant_items WHERE parent_item_id=NEW.id AND variant_id=NEW.variant_id
   UNION SELECT c.id FROM content_variant_items c JOIN descendants d ON c.parent_item_id=d.id
    WHERE c.variant_id=NEW.variant_id
  ) SELECT 1 FROM descendants WHERE id=NEW.parent_item_id
 ) THEN RAISE(ABORT,'content container cycle') END;
 SELECT CASE WHEN NEW.variant_id<>OLD.variant_id AND OLD.inclusion_mode='owned'
  AND EXISTS(SELECT 1 FROM content_variant_items x
   WHERE x.content_block_id=OLD.content_block_id AND x.id<>OLD.id AND x.inclusion_mode='reference')
  THEN RAISE(ABORT,'resolve references before ownership migration') END;
END;

CREATE TRIGGER trg_cvi_after_owned_migration
AFTER UPDATE OF variant_id ON content_variant_items
WHEN OLD.variant_id<>NEW.variant_id AND NEW.inclusion_mode='owned' BEGIN
 UPDATE content_blocks SET owner_variant_id=NEW.variant_id,owner_document_id=NULL,
  updated_at=NEW.updated_at,revision=revision+1 WHERE id=NEW.content_block_id;
END;

CREATE TRIGGER trg_block_owner_guard
BEFORE UPDATE OF owner_variant_id,owner_document_id ON content_blocks BEGIN
 SELECT CASE WHEN NEW.owner_variant_id IS NOT NULL AND NOT EXISTS(
  SELECT 1 FROM content_variant_items c WHERE c.content_block_id=NEW.id
   AND c.variant_id=NEW.owner_variant_id AND c.inclusion_mode='owned'
 ) THEN RAISE(ABORT,'owner variant must match owned usage') END;
 SELECT CASE WHEN NEW.owner_document_id IS NOT NULL AND NOT EXISTS(
  SELECT 1 FROM document_items d WHERE d.standalone_content_block_id=NEW.id
   AND d.document_id=NEW.owner_document_id
 ) AND NEW.owner_document_id IS NOT OLD.owner_document_id
 THEN RAISE(ABORT,'owner document change requires placement') END;
END;

CREATE TRIGGER trg_block_soft_delete_guard
BEFORE UPDATE OF deleted_at ON content_blocks
WHEN OLD.deleted_at IS NULL AND NEW.deleted_at IS NOT NULL BEGIN
 SELECT CASE WHEN EXISTS(SELECT 1 FROM content_variant_items WHERE content_block_id=NEW.id)
  THEN RAISE(ABORT,'block still used by variant') END;
 SELECT CASE WHEN EXISTS(SELECT 1 FROM content_block_relations
  WHERE source_block_id=NEW.id OR target_block_id=NEW.id)
  THEN RAISE(ABORT,'block retained by lineage') END;
 SELECT CASE WHEN EXISTS(SELECT 1 FROM document_items WHERE standalone_content_block_id=NEW.id)
  THEN RAISE(ABORT,'block still placed in document') END;
END;

CREATE TABLE content_block_relations (
 id TEXT PRIMARY KEY, source_block_id TEXT NOT NULL, target_block_id TEXT NOT NULL,
 relation_type TEXT NOT NULL CHECK(relation_type IN
 ('copied_from','copy_on_write_from','split_from','merged_from','transformed_from')),
 operation_group_id TEXT NOT NULL, created_at INTEGER NOT NULL,
 metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json)),
 CHECK(source_block_id<>target_block_id),
 UNIQUE(source_block_id,target_block_id,relation_type,operation_group_id),
 FOREIGN KEY(source_block_id) REFERENCES content_blocks(id) ON DELETE RESTRICT,
 FOREIGN KEY(target_block_id) REFERENCES content_blocks(id) ON DELETE RESTRICT
);
CREATE INDEX idx_cbr_source ON content_block_relations(source_block_id,relation_type);
CREATE INDEX idx_cbr_target ON content_block_relations(target_block_id,relation_type);
CREATE INDEX idx_cbr_operation ON content_block_relations(operation_group_id);

CREATE TRIGGER trg_cbr_cycle_insert BEFORE INSERT ON content_block_relations BEGIN
 SELECT CASE WHEN EXISTS(
  WITH RECURSIVE reachable(id) AS (
   SELECT NEW.target_block_id
   UNION SELECT r.target_block_id FROM content_block_relations r
    JOIN reachable x ON r.source_block_id=x.id
  ) SELECT 1 FROM reachable WHERE id=NEW.source_block_id
 ) THEN RAISE(ABORT,'content lineage cycle') END;
END;
CREATE TRIGGER trg_cbr_append_only_update BEFORE UPDATE ON content_block_relations BEGIN
 SELECT RAISE(ABORT,'content lineage is append-only'); END;
CREATE TRIGGER trg_cbr_append_only_delete BEFORE DELETE ON content_block_relations BEGIN
 SELECT RAISE(ABORT,'content lineage cannot be deleted'); END;

CREATE TABLE document_node_links (
 id TEXT PRIMARY KEY, document_id TEXT NOT NULL, node_id TEXT NOT NULL,
 content_variant_id TEXT NOT NULL, display_order INTEGER NOT NULL DEFAULT 0,
 include_node_title INTEGER NOT NULL DEFAULT 1 CHECK(include_node_title IN(0,1)),
 inclusion_mode TEXT NOT NULL DEFAULT 'reference',
 metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json)),
 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
 UNIQUE(id,content_variant_id), UNIQUE(id,document_id,content_variant_id),
 FOREIGN KEY(document_id) REFERENCES documents(id) ON DELETE RESTRICT,
 FOREIGN KEY(content_variant_id,node_id) REFERENCES content_variants(id,node_id) ON DELETE RESTRICT
);
CREATE UNIQUE INDEX uq_dnl_document_order ON document_node_links(document_id,display_order);
CREATE INDEX idx_dnl_document_order ON document_node_links(document_id,display_order);
CREATE INDEX idx_dnl_node ON document_node_links(node_id);
CREATE INDEX idx_dnl_variant ON document_node_links(content_variant_id);

CREATE TABLE document_sections (
 id TEXT PRIMARY KEY, document_id TEXT NOT NULL, parent_section_id TEXT,
 title TEXT NOT NULL, sort_order INTEGER NOT NULL DEFAULT 0,
 metadata_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(metadata_json)),
 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
 UNIQUE(id,document_id),
 FOREIGN KEY(document_id) REFERENCES documents(id) ON DELETE RESTRICT,
 FOREIGN KEY(parent_section_id,document_id) REFERENCES document_sections(id,document_id) ON DELETE RESTRICT
);
CREATE UNIQUE INDEX uq_document_sections_root_order
ON document_sections(document_id,sort_order)
WHERE parent_section_id IS NULL;
CREATE UNIQUE INDEX uq_document_sections_child_order
ON document_sections(document_id,parent_section_id,sort_order)
WHERE parent_section_id IS NOT NULL;
CREATE INDEX idx_doc_sections_order ON document_sections(document_id,sort_order);

CREATE TABLE document_items (
 id TEXT PRIMARY KEY, document_id TEXT NOT NULL, section_id TEXT,
 item_type TEXT NOT NULL CHECK(item_type IN
 ('variant_content','node_title','standalone_content','display_only')),
 variant_id TEXT, content_variant_item_id TEXT, document_node_link_id TEXT,
 standalone_content_block_id TEXT, sort_order INTEGER NOT NULL DEFAULT 0,
 display_settings_json TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(display_settings_json)),
 created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
 UNIQUE(id,document_id),
 FOREIGN KEY(document_id) REFERENCES documents(id) ON DELETE RESTRICT,
 FOREIGN KEY(section_id,document_id) REFERENCES document_sections(id,document_id) ON DELETE RESTRICT,
 FOREIGN KEY(content_variant_item_id,variant_id)
  REFERENCES content_variant_items(id,variant_id) ON DELETE RESTRICT,
 FOREIGN KEY(document_node_link_id,document_id,variant_id)
  REFERENCES document_node_links(id,document_id,content_variant_id) ON DELETE RESTRICT,
 FOREIGN KEY(standalone_content_block_id,document_id)
  REFERENCES content_blocks(id,owner_document_id) ON DELETE RESTRICT,
 CHECK(
  (item_type='variant_content' AND variant_id IS NOT NULL AND content_variant_item_id IS NOT NULL
   AND document_node_link_id IS NOT NULL AND standalone_content_block_id IS NULL)
  OR (item_type='node_title' AND variant_id IS NOT NULL AND content_variant_item_id IS NULL
   AND document_node_link_id IS NOT NULL AND standalone_content_block_id IS NULL)
  OR (item_type='standalone_content' AND variant_id IS NULL AND content_variant_item_id IS NULL
   AND document_node_link_id IS NULL AND standalone_content_block_id IS NOT NULL)
  OR (item_type='display_only' AND variant_id IS NULL AND content_variant_item_id IS NULL
   AND document_node_link_id IS NULL AND standalone_content_block_id IS NULL)
 )
);
CREATE UNIQUE INDEX uq_document_items_root_order
ON document_items(document_id,sort_order)
WHERE section_id IS NULL;
CREATE UNIQUE INDEX uq_document_items_section_order
ON document_items(document_id,section_id,sort_order)
WHERE section_id IS NOT NULL;
CREATE INDEX idx_doc_items_order ON document_items(document_id,sort_order);
CREATE INDEX idx_doc_items_section_order ON document_items(document_id,section_id,sort_order);
CREATE INDEX idx_doc_items_variant_item ON document_items(content_variant_item_id);
CREATE INDEX idx_doc_items_node_link ON document_items(document_node_link_id);
CREATE INDEX idx_doc_items_standalone ON document_items(standalone_content_block_id);

CREATE TRIGGER trg_doc_item_validate_insert BEFORE INSERT ON document_items BEGIN
 SELECT CASE WHEN NEW.item_type='variant_content' AND NOT EXISTS(
  SELECT 1 FROM content_variant_items c JOIN content_blocks b ON b.id=c.content_block_id
  JOIN content_variants v ON v.id=c.variant_id
  JOIN document_node_links l ON l.id=NEW.document_node_link_id
   AND l.document_id=NEW.document_id AND l.content_variant_id=NEW.variant_id
  WHERE c.id=NEW.content_variant_item_id AND c.variant_id=NEW.variant_id
   AND b.deleted_at IS NULL AND v.deleted_at IS NULL
 ) THEN RAISE(ABORT,'document variant item source mismatch or inactive') END;
 SELECT CASE WHEN NEW.item_type='standalone_content' AND NOT EXISTS(
  SELECT 1 FROM content_blocks b WHERE b.id=NEW.standalone_content_block_id
   AND b.owner_document_id=NEW.document_id AND b.deleted_at IS NULL
 ) THEN RAISE(ABORT,'standalone block not owned by this document') END;
END;
CREATE TRIGGER trg_doc_item_validate_update
BEFORE UPDATE OF document_id,item_type,variant_id,content_variant_item_id,document_node_link_id,standalone_content_block_id
ON document_items BEGIN
 SELECT CASE WHEN NEW.item_type='variant_content' AND NOT EXISTS(
  SELECT 1 FROM content_variant_items c JOIN content_blocks b ON b.id=c.content_block_id
  JOIN content_variants v ON v.id=c.variant_id
  JOIN document_node_links l ON l.id=NEW.document_node_link_id
   AND l.document_id=NEW.document_id AND l.content_variant_id=NEW.variant_id
  WHERE c.id=NEW.content_variant_item_id AND c.variant_id=NEW.variant_id
   AND b.deleted_at IS NULL AND v.deleted_at IS NULL
 ) THEN RAISE(ABORT,'document variant item source mismatch or inactive') END;
 SELECT CASE WHEN NEW.item_type='standalone_content' AND NOT EXISTS(
  SELECT 1 FROM content_blocks b WHERE b.id=NEW.standalone_content_block_id
   AND b.owner_document_id=NEW.document_id AND b.deleted_at IS NULL
 ) THEN RAISE(ABORT,'standalone block not owned by this document') END;
END;

CREATE TABLE revisions (
 id TEXT PRIMARY KEY, entity_type TEXT NOT NULL, entity_id TEXT NOT NULL,
 revision_number INTEGER NOT NULL CHECK(revision_number>=1), transaction_id TEXT,
 checkpoint_type TEXT NOT NULL CHECK(checkpoint_type IN
 ('manual','milestone','pre_migration','recovery','release','initial')),
 operation_summary TEXT, snapshot_json TEXT NOT NULL CHECK(json_valid(snapshot_json)),
 source TEXT NOT NULL DEFAULT 'user', created_at INTEGER NOT NULL,
 UNIQUE(entity_type,entity_id,revision_number)
);
CREATE INDEX idx_revisions_entity_number ON revisions(entity_type,entity_id,revision_number DESC);

CREATE TABLE schema_migrations (
 version INTEGER PRIMARY KEY CHECK(version>=1), migration_name TEXT NOT NULL,
 checksum TEXT NOT NULL, applied_at INTEGER NOT NULL,
 execution_state TEXT NOT NULL CHECK(execution_state IN('applied','failed')),
 app_version TEXT, notes TEXT
);


-- ============================================================
-- StoryNode integrity hardening (P0-1)
-- Additive triggers supplement the initial insert/update guards.
-- ============================================================

-- The node's Work and StructureTemplate must belong to the same Project
-- on both INSERT and UPDATE.
CREATE TRIGGER trg_node_project_consistency_update
BEFORE UPDATE OF work_id, template_id ON story_nodes
BEGIN
  SELECT CASE WHEN NOT EXISTS (
    SELECT 1
    FROM works w
    JOIN structure_templates t ON t.id = NEW.template_id
    WHERE w.id = NEW.work_id
      AND w.project_id = t.project_id
  ) THEN RAISE(ABORT, 'story node work/template project mismatch') END;
END;

-- A node cannot be attached beneath a deleted parent.
CREATE TRIGGER trg_node_parent_live_insert
BEFORE INSERT ON story_nodes
WHEN NEW.parent_id IS NOT NULL
BEGIN
  SELECT CASE WHEN EXISTS (
    SELECT 1 FROM story_nodes p
    WHERE p.id = NEW.parent_id AND p.deleted_at IS NOT NULL
  ) THEN RAISE(ABORT, 'cannot create child under deleted parent') END;
END;

CREATE TRIGGER trg_node_parent_live_update
BEFORE UPDATE OF parent_id, deleted_at ON story_nodes
WHEN NEW.parent_id IS NOT NULL
BEGIN
  SELECT CASE WHEN EXISTS (
    SELECT 1 FROM story_nodes p
    WHERE p.id = NEW.parent_id AND p.deleted_at IS NOT NULL
  ) THEN RAISE(ABORT, 'cannot attach node under deleted parent') END;
END;

-- Changing a node's level/template/work must not invalidate existing children.
CREATE TRIGGER trg_node_preserve_children_update
BEFORE UPDATE OF work_id, template_id, level_id, deleted_at ON story_nodes
BEGIN
  SELECT CASE WHEN EXISTS (
    SELECT 1
    FROM story_nodes child
    JOIN structure_levels parent_level ON parent_level.id = NEW.level_id
    JOIN structure_levels child_level ON child_level.id = child.level_id
    WHERE child.parent_id = OLD.id
      AND (
        child.work_id <> NEW.work_id
        OR child.template_id <> NEW.template_id
        OR parent_level.allow_children <> 1
        OR child_level.level_index <> parent_level.level_index + 1
        OR (NEW.deleted_at IS NOT NULL AND child.deleted_at IS NULL)
      )
  ) THEN RAISE(ABORT, 'node change would invalidate existing children') END;
END;

-- A StructureLevel cannot be changed in a way that invalidates nodes
-- already assigned to it or their direct parent/child relationships.
CREATE TRIGGER trg_level_preserve_node_hierarchy_update
BEFORE UPDATE OF template_id, level_index, allow_children, node_type
ON structure_levels
BEGIN
  SELECT CASE WHEN EXISTS (
    SELECT 1
    FROM story_nodes n
    LEFT JOIN story_nodes p ON p.id = n.parent_id
    LEFT JOIN structure_levels pl ON pl.id = p.level_id
    WHERE n.level_id = OLD.id
      AND n.deleted_at IS NULL
      AND (
        (p.id IS NOT NULL AND (
          p.template_id <> NEW.template_id
          OR p.work_id <> n.work_id
          OR NEW.level_index <> pl.level_index + 1
          OR pl.allow_children <> 1
        ))
        OR EXISTS (
          SELECT 1
          FROM story_nodes c
          JOIN structure_levels cl ON cl.id = c.level_id
          WHERE c.parent_id = n.id
            AND c.deleted_at IS NULL
            AND cl.level_index <> NEW.level_index + 1
        )
        OR (NEW.allow_children = 0 AND EXISTS (
          SELECT 1 FROM story_nodes c
          WHERE c.parent_id = n.id AND c.deleted_at IS NULL
        ))
        OR (NEW.node_type = 'terminal' AND EXISTS (
          SELECT 1 FROM story_nodes c
          WHERE c.parent_id = n.id AND c.deleted_at IS NULL
        ))
      )
  ) THEN RAISE(ABORT, 'structure level change would invalidate story hierarchy') END;
END;

-- A node with active children cannot be soft-deleted alone.
-- The application must soft-delete a subtree bottom-up in one transaction.
CREATE TRIGGER trg_node_soft_delete_leaf_only
BEFORE UPDATE OF deleted_at ON story_nodes
WHEN OLD.deleted_at IS NULL AND NEW.deleted_at IS NOT NULL
BEGIN
  SELECT CASE WHEN EXISTS (
    SELECT 1 FROM story_nodes child
    WHERE child.parent_id = OLD.id AND child.deleted_at IS NULL
  ) THEN RAISE(ABORT, 'soft-delete active descendants first') END;
END;

-- A deleted node cannot be restored while its parent remains deleted.
CREATE TRIGGER trg_node_restore_parent_live
BEFORE UPDATE OF deleted_at ON story_nodes
WHEN OLD.deleted_at IS NOT NULL AND NEW.deleted_at IS NULL
  AND NEW.parent_id IS NOT NULL
BEGIN
  SELECT CASE WHEN EXISTS (
    SELECT 1 FROM story_nodes p
    WHERE p.id = NEW.parent_id AND p.deleted_at IS NOT NULL
  ) THEN RAISE(ABORT, 'restore parent before restoring child') END;
END;


-- ============================================================
-- P0-2 DocumentSection tree integrity
-- P0-3 VariantRelation lineage DAG integrity
-- ============================================================

CREATE TRIGGER trg_document_section_no_self_parent_insert
BEFORE INSERT ON document_sections
WHEN NEW.parent_section_id = NEW.id
BEGIN
  SELECT RAISE(ABORT, 'document section cannot parent itself');
END;

CREATE TRIGGER trg_document_section_no_cycle_insert
BEFORE INSERT ON document_sections
WHEN NEW.parent_section_id IS NOT NULL
BEGIN
  SELECT CASE WHEN EXISTS (
    WITH RECURSIVE ancestors(id) AS (
      SELECT NEW.parent_section_id
      UNION
      SELECT s.parent_section_id
      FROM document_sections s
      JOIN ancestors a ON s.id = a.id
      WHERE s.parent_section_id IS NOT NULL
    )
    SELECT 1 FROM ancestors WHERE id = NEW.id
  ) THEN RAISE(ABORT, 'document section cycle detected') END;
END;

CREATE TRIGGER trg_document_section_no_cycle_update
BEFORE UPDATE OF parent_section_id, document_id ON document_sections
BEGIN
  SELECT CASE WHEN NEW.parent_section_id = NEW.id
    THEN RAISE(ABORT, 'document section cannot parent itself') END;

  SELECT CASE WHEN NEW.parent_section_id IS NOT NULL AND EXISTS (
    WITH RECURSIVE descendants(id) AS (
      SELECT id FROM document_sections
      WHERE parent_section_id = NEW.id AND document_id = NEW.document_id
      UNION
      SELECT s.id FROM document_sections s
      JOIN descendants d ON s.parent_section_id = d.id
      WHERE s.document_id = NEW.document_id
    )
    SELECT 1 FROM descendants WHERE id = NEW.parent_section_id
  ) THEN RAISE(ABORT, 'document section cycle detected') END;

  SELECT CASE WHEN NEW.parent_section_id IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM document_sections p
    WHERE p.id = NEW.parent_section_id
      AND p.document_id = NEW.document_id
  ) THEN RAISE(ABORT, 'document section parent must belong to same document') END;
END;

-- Only lineage-producing VariantRelation types must be acyclic.
-- references and alternative_to are intentionally excluded.
CREATE TRIGGER trg_variant_relation_no_cycle_insert
BEFORE INSERT ON variant_relations
WHEN NEW.relation_type IN ('derived_from','copied_from','translated_from')
BEGIN
  SELECT CASE WHEN EXISTS (
    WITH RECURSIVE reachable(id) AS (
      SELECT NEW.target_variant_id
      UNION
      SELECT r.target_variant_id
      FROM variant_relations r
      JOIN reachable x ON r.source_variant_id = x.id
      WHERE r.relation_type IN ('derived_from','copied_from','translated_from')
    )
    SELECT 1 FROM reachable WHERE id = NEW.source_variant_id
  ) THEN RAISE(ABORT, 'variant lineage cycle detected') END;
END;

CREATE TRIGGER trg_variant_relation_no_cycle_update
BEFORE UPDATE OF source_variant_id, target_variant_id, relation_type
ON variant_relations
WHEN NEW.relation_type IN ('derived_from','copied_from','translated_from')
BEGIN
  SELECT CASE WHEN EXISTS (
    WITH RECURSIVE reachable(id) AS (
      SELECT NEW.target_variant_id
      UNION
      SELECT r.target_variant_id
      FROM variant_relations r
      JOIN reachable x ON r.source_variant_id = x.id
      WHERE r.relation_type IN ('derived_from','copied_from','translated_from')
        AND r.id <> OLD.id
    )
    SELECT 1 FROM reachable WHERE id = NEW.source_variant_id
  ) THEN RAISE(ABORT, 'variant lineage cycle detected') END;
END;
