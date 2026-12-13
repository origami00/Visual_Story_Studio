-- D10. Project layouts travel with the project. Global and monitor preferences
-- remain device data. Only structural panel roles and scoped identities belong here.
CREATE TABLE workspaces (
    id TEXT NOT NULL PRIMARY KEY,
    name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 80),
    description TEXT NOT NULL DEFAULT '' CHECK(length(description)<=1000),
    scope TEXT NOT NULL CHECK(scope IN ('global','project')),
    project_id TEXT REFERENCES projects(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    is_default INTEGER NOT NULL DEFAULT 0 CHECK(is_default IN (0,1)),
    created_at INTEGER NOT NULL CHECK(created_at BETWEEN 0 AND 9007199254740991),
    updated_at INTEGER NOT NULL CHECK(updated_at BETWEEN created_at AND 9007199254740991),
    deleted_at INTEGER CHECK(deleted_at BETWEEN created_at AND updated_at),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    CHECK((scope='project' AND project_id IS NOT NULL) OR (scope='global' AND project_id IS NULL)),
    CHECK(deleted_at IS NULL OR is_default=0)
) STRICT;
CREATE INDEX idx_workspace_scope ON workspaces(scope,project_id,updated_at DESC);
CREATE UNIQUE INDEX uq_workspace_project_default ON workspaces(project_id)
    WHERE scope='project' AND is_default=1 AND deleted_at IS NULL;
CREATE UNIQUE INDEX uq_workspace_global_default ON workspaces(scope)
    WHERE scope='global' AND is_default=1 AND deleted_at IS NULL;
CREATE UNIQUE INDEX uq_workspace_project_name ON workspaces(project_id,name)
    WHERE scope='project' AND deleted_at IS NULL;

CREATE TABLE workspace_layouts (
    id TEXT NOT NULL PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    layout_name TEXT NOT NULL CHECK(length(trim(layout_name)) BETWEEN 1 AND 80),
    layout_json TEXT NOT NULL CHECK(length(layout_json)<=32768 AND json_type(layout_json)='object'),
    layout_schema_version INTEGER NOT NULL CHECK(layout_schema_version>=1),
    screen_profile TEXT NOT NULL CHECK(screen_profile IN ('adaptive','single','multi')),
    is_active INTEGER NOT NULL DEFAULT 0 CHECK(is_active IN (0,1)),
    created_at INTEGER NOT NULL CHECK(created_at BETWEEN 0 AND 9007199254740991),
    updated_at INTEGER NOT NULL CHECK(updated_at BETWEEN created_at AND 9007199254740991),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision BETWEEN 1 AND 9007199254740991),
    UNIQUE(workspace_id,layout_name)
) STRICT;
CREATE INDEX idx_workspace_layout_recent ON workspace_layouts(workspace_id,updated_at DESC);
CREATE UNIQUE INDEX uq_workspace_layout_active ON workspace_layouts(workspace_id) WHERE is_active=1;

CREATE TRIGGER trg_workspace_identity
BEFORE UPDATE ON workspaces
WHEN NEW.id<>OLD.id OR NEW.scope<>OLD.scope OR NEW.project_id IS NOT OLD.project_id
 OR NEW.created_at<>OLD.created_at OR NEW.updated_at<=OLD.updated_at OR NEW.revision<>OLD.revision+1
BEGIN SELECT RAISE(ABORT,'WORKSPACE_CONFLICT'); END;

-- Switching a default configuration must never replace previously saved geometry.
CREATE TRIGGER trg_workspace_layout_frozen
BEFORE UPDATE ON workspace_layouts
WHEN NEW.id<>OLD.id OR NEW.workspace_id<>OLD.workspace_id OR NEW.layout_json<>OLD.layout_json
 OR NEW.layout_schema_version<>OLD.layout_schema_version OR NEW.screen_profile<>OLD.screen_profile
 OR NEW.layout_name<>OLD.layout_name OR NEW.created_at<>OLD.created_at
 OR NEW.updated_at<=OLD.updated_at OR NEW.revision<>OLD.revision+1
BEGIN SELECT RAISE(ABORT,'WORKSPACE_LAYOUT_CONFLICT'); END;
