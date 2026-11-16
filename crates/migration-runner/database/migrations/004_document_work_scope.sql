-- Visual Story Studio — ADR-010 Document Work scope.
-- Requires version 3, SQLite >= 3.53.0, foreign_keys=ON,
-- recursive_triggers=ON and BEGIN IMMEDIATE.
ALTER TABLE documents ALTER COLUMN work_id SET NOT NULL;

-- The existing composite FK ties the Variant to this Node. DocumentItem's
-- composite FKs then inherit this Work scope through their Link and Variant.
CREATE TRIGGER trg_adr010_link_insert
BEFORE INSERT ON document_node_links
WHEN NOT EXISTS (
  SELECT 1 FROM documents d JOIN story_nodes n ON n.work_id=d.work_id
  WHERE d.id=NEW.document_id AND n.id=NEW.node_id
)
BEGIN
  SELECT RAISE(ABORT,'ADR-010: Link Document and StoryNode must share a Work');
END;

CREATE TRIGGER trg_adr010_link_update
BEFORE UPDATE OF document_id,node_id,content_variant_id ON document_node_links
WHEN NOT EXISTS (
  SELECT 1 FROM documents d JOIN story_nodes n ON n.work_id=d.work_id
  WHERE d.id=NEW.document_id AND n.id=NEW.node_id
)
BEGIN
  SELECT RAISE(ABORT,'ADR-010: Link Document and StoryNode must share a Work');
END;

CREATE TRIGGER trg_adr010_document_work_update
BEFORE UPDATE OF work_id ON documents
WHEN NEW.work_id IS NOT OLD.work_id
BEGIN
  SELECT CASE WHEN EXISTS (
    SELECT 1 FROM document_node_links l JOIN story_nodes n ON n.id=l.node_id
    WHERE l.document_id=OLD.id AND n.work_id IS NOT NEW.work_id
  ) THEN RAISE(ABORT,'ADR-010: Document Work change would invalidate a Link') END;

  SELECT CASE WHEN EXISTS (
    SELECT 1 FROM edit_sessions s LEFT JOIN content_variants v ON v.id=s.variant_id
    LEFT JOIN story_nodes n ON n.id=v.node_id
    WHERE s.document_id=OLD.id AND (
      s.project_id IS NOT (SELECT project_id FROM works WHERE id=NEW.work_id)
      OR (s.variant_id IS NOT NULL AND n.work_id IS NOT NEW.work_id)
    )
  ) THEN RAISE(ABORT,'ADR-010: Document Work change would invalidate an EditSession') END;
END;

CREATE TRIGGER trg_adr010_node_work_update
BEFORE UPDATE OF work_id ON story_nodes
WHEN NEW.work_id IS NOT OLD.work_id
BEGIN
  SELECT CASE WHEN EXISTS (
    SELECT 1 FROM document_node_links l JOIN documents d ON d.id=l.document_id
    WHERE l.node_id=OLD.id AND d.work_id IS NOT NEW.work_id
  ) THEN RAISE(ABORT,'ADR-010: StoryNode Work change would invalidate a Link') END;

  SELECT CASE WHEN EXISTS (
    SELECT 1 FROM content_variants v JOIN edit_sessions s ON s.variant_id=v.id
    LEFT JOIN documents d ON d.id=s.document_id
    WHERE v.node_id=OLD.id AND (
      s.project_id IS NOT (SELECT project_id FROM works WHERE id=NEW.work_id)
      OR (s.document_id IS NOT NULL AND d.work_id IS NOT NEW.work_id)
    )
  ) THEN RAISE(ABORT,'ADR-010: StoryNode Work change would invalidate an EditSession') END;
END;

CREATE TRIGGER trg_adr010_variant_node_update
BEFORE UPDATE OF node_id ON content_variants
WHEN NEW.node_id IS NOT OLD.node_id
BEGIN
  SELECT CASE WHEN EXISTS (
    SELECT 1 FROM edit_sessions s
    LEFT JOIN documents d ON d.id=s.document_id
    LEFT JOIN story_nodes n ON n.id=NEW.node_id
    LEFT JOIN works w ON w.id=n.work_id
    WHERE s.variant_id=OLD.id AND (
      s.project_id IS NOT w.project_id
      OR (s.document_id IS NOT NULL AND d.work_id IS NOT n.work_id)
    )
  ) THEN RAISE(ABORT,'ADR-010: ContentVariant Node change would invalidate an EditSession') END;
END;

CREATE TRIGGER trg_adr010_work_project_update
BEFORE UPDATE OF project_id ON works
WHEN NEW.project_id IS NOT OLD.project_id
BEGIN
  SELECT CASE WHEN EXISTS (
    SELECT 1 FROM documents d JOIN edit_sessions s ON s.document_id=d.id
    WHERE d.work_id=OLD.id AND s.project_id IS NOT NEW.project_id
  ) OR EXISTS (
    SELECT 1 FROM story_nodes n JOIN content_variants v ON v.node_id=n.id
    JOIN edit_sessions s ON s.variant_id=v.id
    WHERE n.work_id=OLD.id AND s.project_id IS NOT NEW.project_id
  ) THEN RAISE(ABORT,'ADR-010: Work Project change would invalidate an EditSession') END;

  SELECT CASE WHEN EXISTS (
    SELECT 1 FROM story_nodes n JOIN structure_templates t ON t.id=n.template_id
    WHERE n.work_id=OLD.id AND t.project_id IS NOT NEW.project_id
  ) THEN RAISE(ABORT,'ADR-010: Work Project change would invalidate a StoryNode template') END;
END;

CREATE INDEX idx_adr010_nodes_template ON story_nodes(template_id);

CREATE TRIGGER trg_adr010_template_project_update
BEFORE UPDATE OF project_id ON structure_templates
WHEN NEW.project_id IS NOT OLD.project_id AND EXISTS (
  SELECT 1 FROM story_nodes n JOIN works w ON w.id=n.work_id
  WHERE n.template_id=OLD.id AND w.project_id IS NOT NEW.project_id
)
BEGIN
  SELECT RAISE(ABORT,'ADR-010: Template Project change would invalidate a StoryNode');
END;

-- 002 already checks INSERT and changes of base_revision_id.
CREATE TRIGGER trg_adr010_session_base_scope_update
BEFORE UPDATE OF project_id,environment_id ON edit_sessions
WHEN NEW.base_revision_id IS NOT NULL AND NOT EXISTS (
  SELECT 1 FROM revisions r WHERE r.id=NEW.base_revision_id
    AND r.project_id=NEW.project_id AND r.environment_id=NEW.environment_id
)
BEGIN
  SELECT RAISE(ABORT,'ADR-010: base Revision must share the EditSession Project and environment');
END;

-- Typed D10 subject keys can outlive a current entity. A live key change
-- cannot strand the established directory entry or repurpose its history.
CREATE TRIGGER trg_adr010_project_id_update
BEFORE UPDATE OF id ON projects
WHEN NEW.id IS NOT OLD.id AND EXISTS (
  SELECT 1 FROM revision_subjects WHERE subject_type='project' AND subject_id=OLD.id
)
BEGIN
  SELECT RAISE(ABORT,'ADR-010: registered Project ID is immutable');
END;

CREATE TRIGGER trg_adr010_work_id_update
BEFORE UPDATE OF id ON works
WHEN NEW.id IS NOT OLD.id AND EXISTS (
  SELECT 1 FROM revision_subjects WHERE subject_type='work' AND subject_id=OLD.id
)
BEGIN
  SELECT RAISE(ABORT,'ADR-010: registered Work ID is immutable');
END;

CREATE TRIGGER trg_adr010_node_id_update
BEFORE UPDATE OF id ON story_nodes
WHEN NEW.id IS NOT OLD.id AND EXISTS (
  SELECT 1 FROM revision_subjects WHERE subject_type='story_node' AND subject_id=OLD.id
)
BEGIN
  SELECT RAISE(ABORT,'ADR-010: registered StoryNode ID is immutable');
END;

CREATE TRIGGER trg_adr010_variant_id_update
BEFORE UPDATE OF id ON content_variants
WHEN NEW.id IS NOT OLD.id AND EXISTS (
  SELECT 1 FROM revision_subjects WHERE subject_type='content_variant' AND subject_id=OLD.id
)
BEGIN
  SELECT RAISE(ABORT,'ADR-010: registered ContentVariant ID is immutable');
END;

CREATE TRIGGER trg_adr010_document_id_update
BEFORE UPDATE OF id ON documents
WHEN NEW.id IS NOT OLD.id AND EXISTS (
  SELECT 1 FROM revision_subjects WHERE subject_type='document' AND subject_id=OLD.id
)
BEGIN
  SELECT RAISE(ABORT,'ADR-010: registered Document ID is immutable');
END;

-- A current typed target with an active directory entry cannot disappear.
-- Existing FK restrictions and explicit archived/deleted retention still apply.
CREATE TRIGGER trg_adr010_project_delete
BEFORE DELETE ON projects
WHEN EXISTS (
  SELECT 1 FROM revision_subjects
  WHERE subject_type='project' AND subject_id=OLD.id AND lifecycle_state='active'
)
BEGIN
  SELECT RAISE(ABORT,'ADR-010: cannot delete an active registered Project');
END;

CREATE TRIGGER trg_adr010_work_delete
BEFORE DELETE ON works
WHEN EXISTS (
  SELECT 1 FROM revision_subjects
  WHERE subject_type='work' AND subject_id=OLD.id AND lifecycle_state='active'
)
BEGIN
  SELECT RAISE(ABORT,'ADR-010: cannot delete an active registered Work');
END;

CREATE TRIGGER trg_adr010_node_delete
BEFORE DELETE ON story_nodes
WHEN EXISTS (
  SELECT 1 FROM revision_subjects
  WHERE subject_type='story_node' AND subject_id=OLD.id AND lifecycle_state='active'
)
BEGIN
  SELECT RAISE(ABORT,'ADR-010: cannot delete an active registered StoryNode');
END;

CREATE TRIGGER trg_adr010_variant_delete
BEFORE DELETE ON content_variants
WHEN EXISTS (
  SELECT 1 FROM revision_subjects
  WHERE subject_type='content_variant' AND subject_id=OLD.id AND lifecycle_state='active'
)
BEGIN
  SELECT RAISE(ABORT,'ADR-010: cannot delete an active registered ContentVariant');
END;

CREATE TRIGGER trg_adr010_document_delete
BEFORE DELETE ON documents
WHEN EXISTS (
  SELECT 1 FROM revision_subjects
  WHERE subject_type='document' AND subject_id=OLD.id AND lifecycle_state='active'
)
BEGIN
  SELECT RAISE(ABORT,'ADR-010: cannot delete an active registered Document');
END;
