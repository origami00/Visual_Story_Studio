-- D07 SettingRule and RuleConflict, following ADR-005 scope and inheritance.
CREATE TABLE setting_rules (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    rule_scope TEXT NOT NULL CHECK(rule_scope IN ('project','world','timeline')),
    world_id TEXT,
    timeline_id TEXT,
    rule_set_id TEXT NOT NULL CHECK(length(trim(rule_set_id)) BETWEEN 1 AND 200),
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 200),
    description TEXT NOT NULL DEFAULT '',
    conditions_json TEXT NOT NULL DEFAULT '{}' CHECK(json_type(conditions_json)='object'),
    consequences_json TEXT NOT NULL DEFAULT '{}' CHECK(json_type(consequences_json)='object'),
    inheritance_mode TEXT NOT NULL CHECK(inheritance_mode IN ('inherit','override','extend','disable')),
    supersedes_rule_id TEXT,
    conflict_status TEXT NOT NULL DEFAULT 'clear' CHECK(conflict_status IN ('clear','unresolved','conflicted','resolved')),
    resolution_note TEXT,
    status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','draft','archived')),
    priority INTEGER NOT NULL DEFAULT 0 CHECK(priority BETWEEN -9007199254740991 AND 9007199254740991),
    schema_version INTEGER NOT NULL DEFAULT 1 CHECK(schema_version>=1),
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    updated_at INTEGER NOT NULL CHECK(updated_at>=created_at),
    deleted_at INTEGER CHECK(deleted_at>=created_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(id,project_id),
    CHECK((rule_scope='project' AND world_id IS NULL AND timeline_id IS NULL) OR
          (rule_scope='world' AND world_id IS NOT NULL AND timeline_id IS NULL) OR
          (rule_scope='timeline' AND timeline_id IS NOT NULL AND world_id IS NULL)),
    CHECK(supersedes_rule_id IS NULL OR supersedes_rule_id<>id),
    CHECK((inheritance_mode='inherit')=(supersedes_rule_id IS NULL)),
    FOREIGN KEY(world_id,project_id) REFERENCES worlds(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(timeline_id,project_id) REFERENCES timelines(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(supersedes_rule_id,project_id) REFERENCES setting_rules(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_setting_rules_by_scope ON setting_rules(project_id,rule_scope,status);
CREATE INDEX idx_setting_rules_world ON setting_rules(world_id,project_id) WHERE world_id IS NOT NULL;
CREATE INDEX idx_setting_rules_timeline ON setting_rules(timeline_id,project_id) WHERE timeline_id IS NOT NULL;
CREATE INDEX idx_setting_rules_source ON setting_rules(supersedes_rule_id,project_id) WHERE supersedes_rule_id IS NOT NULL;

CREATE TRIGGER trg_setting_rule_keep_scope BEFORE UPDATE OF id,project_id,rule_scope,world_id,timeline_id ON setting_rules
WHEN NEW.id IS NOT OLD.id OR NEW.project_id IS NOT OLD.project_id OR NEW.rule_scope IS NOT OLD.rule_scope
  OR NEW.world_id IS NOT OLD.world_id OR NEW.timeline_id IS NOT OLD.timeline_id
BEGIN
    SELECT RAISE(ABORT, 'rule identity and scope are immutable');
END;

-- A directive can refer only to a shallower applicable layer. This also rules
-- out cycles, including through two timelines in different worlds.
CREATE TRIGGER trg_setting_rule_source_insert BEFORE INSERT ON setting_rules
WHEN NEW.supersedes_rule_id IS NOT NULL AND NOT EXISTS(
    SELECT 1 FROM setting_rules s WHERE s.id=NEW.supersedes_rule_id AND s.project_id=NEW.project_id
    AND ((s.rule_scope='project' AND NEW.rule_scope IN ('world','timeline'))
         OR (s.rule_scope='world' AND NEW.rule_scope='timeline' AND EXISTS(
            SELECT 1 FROM timelines t WHERE t.id=NEW.timeline_id AND t.project_id=NEW.project_id AND t.world_id=s.world_id
         )))
)
BEGIN
    SELECT RAISE(ABORT, 'source rule must belong to an applicable ancestor scope');
END;

CREATE TRIGGER trg_setting_rule_source_update BEFORE UPDATE OF supersedes_rule_id ON setting_rules
WHEN NEW.supersedes_rule_id IS NOT NULL AND NOT EXISTS(
    SELECT 1 FROM setting_rules s WHERE s.id=NEW.supersedes_rule_id AND s.project_id=NEW.project_id
    AND ((s.rule_scope='project' AND NEW.rule_scope IN ('world','timeline'))
         OR (s.rule_scope='world' AND NEW.rule_scope='timeline' AND EXISTS(
            SELECT 1 FROM timelines t WHERE t.id=NEW.timeline_id AND t.project_id=NEW.project_id AND t.world_id=s.world_id
         )))
)
BEGIN
    SELECT RAISE(ABORT, 'source rule must belong to an applicable ancestor scope');
END;

CREATE TABLE rule_conflicts (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    source_rule_id TEXT NOT NULL,
    target_rule_id TEXT NOT NULL,
    conflict_type TEXT NOT NULL CHECK(conflict_type='incompatible_consequences'),
    evidence_json TEXT NOT NULL CHECK(json_type(evidence_json)='object'),
    resolution_status TEXT NOT NULL DEFAULT 'unresolved' CHECK(resolution_status IN ('unresolved','resolved')),
    resolution_note TEXT,
    detected_transaction_id TEXT NOT NULL,
    resolution_transaction_id TEXT,
    created_at INTEGER NOT NULL CHECK(created_at>=0),
    resolved_at INTEGER CHECK(resolved_at>=created_at),
    CHECK(source_rule_id<target_rule_id),
    CHECK((resolution_status='resolved')=(resolved_at IS NOT NULL)),
    CHECK((resolution_status='resolved')=(resolution_transaction_id IS NOT NULL)),
    CHECK((resolution_status='resolved')=(resolution_note IS NOT NULL)),
    FOREIGN KEY(source_rule_id,project_id) REFERENCES setting_rules(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(target_rule_id,project_id) REFERENCES setting_rules(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE UNIQUE INDEX uq_rule_conflicts_open ON rule_conflicts(project_id,source_rule_id,target_rule_id)
    WHERE resolution_status='unresolved';
CREATE INDEX idx_rule_conflicts_target ON rule_conflicts(target_rule_id,project_id);

CREATE TRIGGER trg_rule_conflict_keep_evidence BEFORE UPDATE ON rule_conflicts
WHEN OLD.resolution_status='resolved' OR NEW.resolution_status<>'resolved'
  OR OLD.id IS NOT NEW.id OR OLD.project_id IS NOT NEW.project_id
  OR OLD.source_rule_id IS NOT NEW.source_rule_id OR OLD.target_rule_id IS NOT NEW.target_rule_id
  OR OLD.conflict_type IS NOT NEW.conflict_type OR OLD.evidence_json IS NOT NEW.evidence_json
  OR OLD.detected_transaction_id IS NOT NEW.detected_transaction_id OR OLD.created_at IS NOT NEW.created_at
BEGIN
    SELECT RAISE(ABORT, 'rule conflict evidence is immutable');
END;

CREATE TRIGGER trg_rule_conflict_keep_history BEFORE DELETE ON rule_conflicts
BEGIN
    SELECT RAISE(ABORT, 'rule conflict history must be retained');
END;
