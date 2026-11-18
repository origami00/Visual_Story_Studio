-- DDP-01: one environment instance per database. The migration runner owns
-- application_id, user_version, identity insertion and migration checksums.
CREATE TABLE schema_migrations (
    version INTEGER PRIMARY KEY CHECK (version > 0),
    checksum BLOB NOT NULL CHECK (length(checksum) = 32),
    applied_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

CREATE TABLE storage_identity (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    app_identity TEXT NOT NULL,
    environment TEXT NOT NULL CHECK (environment IN ('development', 'staging', 'production')),
    instance_id TEXT NOT NULL,
    data_generation TEXT NOT NULL
) STRICT;

CREATE TABLE projects (
    project_id TEXT PRIMARY KEY NOT NULL,
    repository_id TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    archived_at TEXT
) STRICT;

CREATE TABLE agents (
    agent_uuid TEXT PRIMARY KEY NOT NULL,
    agent_id TEXT NOT NULL UNIQUE,
    role TEXT NOT NULL,
    model_id TEXT,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1))
) STRICT;

CREATE TABLE project_agents (
    project_id TEXT NOT NULL REFERENCES projects(project_id),
    agent_uuid TEXT NOT NULL REFERENCES agents(agent_uuid),
    PRIMARY KEY (project_id, agent_uuid)
) STRICT;

CREATE TABLE development_tasks (
    project_id TEXT NOT NULL REFERENCES projects(project_id),
    task_uuid TEXT NOT NULL,
    task_id TEXT NOT NULL,
    title TEXT NOT NULL,
    initial_status TEXT NOT NULL CHECK (initial_status IN ('proposed', 'ready')),
    parent_task_uuid TEXT,
    owner_agent_uuid TEXT,
    reviewer_agent_uuid TEXT,
    archived_at TEXT,
    PRIMARY KEY (project_id, task_uuid),
    UNIQUE (project_id, task_id),
    FOREIGN KEY (project_id, parent_task_uuid) REFERENCES development_tasks(project_id, task_uuid),
    FOREIGN KEY (project_id, owner_agent_uuid) REFERENCES project_agents(project_id, agent_uuid),
    FOREIGN KEY (project_id, reviewer_agent_uuid) REFERENCES project_agents(project_id, agent_uuid),
    CHECK (parent_task_uuid IS NULL OR parent_task_uuid <> task_uuid),
    CHECK (owner_agent_uuid IS NULL OR reviewer_agent_uuid IS NULL OR owner_agent_uuid <> reviewer_agent_uuid)
) STRICT;

CREATE TRIGGER task_parent_cycle_insert BEFORE INSERT ON development_tasks
WHEN NEW.parent_task_uuid IS NOT NULL BEGIN
    SELECT RAISE(ABORT, 'task parent cycle') WHERE EXISTS (
        WITH RECURSIVE ancestors(task_uuid) AS (
            SELECT NEW.parent_task_uuid
            UNION
            SELECT t.parent_task_uuid FROM development_tasks t JOIN ancestors a
              ON t.project_id = NEW.project_id AND t.task_uuid = a.task_uuid
            WHERE t.parent_task_uuid IS NOT NULL
        ) SELECT 1 FROM ancestors WHERE task_uuid = NEW.task_uuid
    );
END;
CREATE TRIGGER task_parent_cycle_update BEFORE UPDATE OF parent_task_uuid ON development_tasks
WHEN NEW.parent_task_uuid IS NOT NULL BEGIN
    SELECT RAISE(ABORT, 'task parent cycle') WHERE EXISTS (
        WITH RECURSIVE ancestors(task_uuid) AS (
            SELECT NEW.parent_task_uuid
            UNION
            SELECT t.parent_task_uuid FROM development_tasks t JOIN ancestors a
              ON t.project_id = NEW.project_id AND t.task_uuid = a.task_uuid
            WHERE t.parent_task_uuid IS NOT NULL
        ) SELECT 1 FROM ancestors WHERE task_uuid = NEW.task_uuid
    );
END;

CREATE TABLE task_projection (
    project_id TEXT NOT NULL,
    task_uuid TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('proposed', 'ready', 'in_progress', 'blocked', 'review', 'validation', 'accepted', 'done', 'deferred')),
    row_version INTEGER NOT NULL CHECK (row_version >= 0),
    last_event_sequence INTEGER,
    PRIMARY KEY (project_id, task_uuid),
    FOREIGN KEY (project_id, task_uuid) REFERENCES development_tasks(project_id, task_uuid),
    FOREIGN KEY (project_id, task_uuid, last_event_sequence) REFERENCES development_events(project_id, task_uuid, sequence_number)
) STRICT;

CREATE TABLE task_dependencies (
    project_id TEXT NOT NULL,
    task_uuid TEXT NOT NULL,
    depends_on_uuid TEXT NOT NULL,
    dependency_type TEXT NOT NULL DEFAULT 'finish_to_start' CHECK (dependency_type = 'finish_to_start'),
    PRIMARY KEY (project_id, task_uuid, depends_on_uuid),
    FOREIGN KEY (project_id, task_uuid) REFERENCES development_tasks(project_id, task_uuid),
    FOREIGN KEY (project_id, depends_on_uuid) REFERENCES development_tasks(project_id, task_uuid),
    CHECK (task_uuid <> depends_on_uuid)
) STRICT;
CREATE INDEX task_dependencies_reverse ON task_dependencies(project_id, depends_on_uuid);
CREATE TRIGGER task_dependency_cycle_insert BEFORE INSERT ON task_dependencies BEGIN
    SELECT RAISE(ABORT, 'task dependency cycle') WHERE EXISTS (
        WITH RECURSIVE reachable(task_uuid) AS (
            SELECT NEW.depends_on_uuid
            UNION
            SELECT d.depends_on_uuid FROM task_dependencies d JOIN reachable r
              ON d.project_id = NEW.project_id AND d.task_uuid = r.task_uuid
        ) SELECT 1 FROM reachable WHERE task_uuid = NEW.task_uuid
    );
END;
CREATE TRIGGER task_dependency_cycle_update BEFORE UPDATE ON task_dependencies BEGIN
    SELECT RAISE(ABORT, 'task dependency cycle') WHERE EXISTS (
        WITH RECURSIVE reachable(task_uuid) AS (
            SELECT NEW.depends_on_uuid
            UNION
            SELECT d.depends_on_uuid FROM task_dependencies d JOIN reachable r
              ON d.project_id = NEW.project_id AND d.task_uuid = r.task_uuid
            WHERE NOT (d.project_id = OLD.project_id AND d.task_uuid = OLD.task_uuid AND d.depends_on_uuid = OLD.depends_on_uuid)
        ) SELECT 1 FROM reachable WHERE task_uuid = NEW.task_uuid
    );
END;

CREATE TABLE development_sessions (
    project_id TEXT NOT NULL REFERENCES projects(project_id),
    session_id TEXT NOT NULL,
    session_number INTEGER NOT NULL CHECK (session_number > 0),
    initiator TEXT NOT NULL,
    session_status TEXT NOT NULL DEFAULT 'in_progress' CHECK (session_status IN ('in_progress', 'review', 'blocked', 'done')),
    started_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (project_id, session_id),
    UNIQUE (project_id, session_number)
) STRICT;

CREATE TABLE development_session_tasks (
    project_id TEXT NOT NULL,
    development_session_id TEXT NOT NULL,
    task_uuid TEXT NOT NULL,
    PRIMARY KEY (project_id, development_session_id, task_uuid),
    FOREIGN KEY (project_id, development_session_id) REFERENCES development_sessions(project_id, session_id),
    FOREIGN KEY (project_id, task_uuid) REFERENCES development_tasks(project_id, task_uuid)
) STRICT;

CREATE TABLE agent_sessions (
    project_id TEXT NOT NULL,
    agent_session_id TEXT NOT NULL,
    agent_uuid TEXT NOT NULL,
    development_session_id TEXT NOT NULL,
    principal_id TEXT NOT NULL,
    started_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (project_id, agent_session_id),
    UNIQUE (project_id, agent_session_id, development_session_id),
    UNIQUE (project_id, agent_session_id, agent_uuid, development_session_id, principal_id),
    FOREIGN KEY (project_id, agent_uuid) REFERENCES project_agents(project_id, agent_uuid),
    FOREIGN KEY (project_id, development_session_id) REFERENCES development_sessions(project_id, session_id)
) STRICT;
CREATE INDEX agent_sessions_role_started ON agent_sessions(agent_uuid, started_at);

CREATE TABLE agent_session_tasks (
    project_id TEXT NOT NULL,
    agent_session_id TEXT NOT NULL,
    development_session_id TEXT NOT NULL,
    task_uuid TEXT NOT NULL,
    PRIMARY KEY (project_id, agent_session_id, development_session_id, task_uuid),
    FOREIGN KEY (project_id, agent_session_id, development_session_id) REFERENCES agent_sessions(project_id, agent_session_id, development_session_id),
    FOREIGN KEY (project_id, development_session_id, task_uuid) REFERENCES development_session_tasks(project_id, development_session_id, task_uuid)
) STRICT;

CREATE TABLE event_sources (
    project_id TEXT NOT NULL REFERENCES projects(project_id),
    source_id TEXT NOT NULL,
    principal_id TEXT NOT NULL,
    source_kind TEXT NOT NULL CHECK (source_kind IN ('agent', 'operator')),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    PRIMARY KEY (project_id, source_id),
    UNIQUE (project_id, source_id, principal_id)
) STRICT;

CREATE TABLE development_events (
    sequence_number INTEGER PRIMARY KEY AUTOINCREMENT,
    event_id TEXT NOT NULL UNIQUE,
    project_id TEXT NOT NULL,
    source_id TEXT NOT NULL,
    principal_id TEXT NOT NULL,
    event_type TEXT NOT NULL,
    schema_version INTEGER NOT NULL CHECK (schema_version > 0),
    idempotency_key TEXT NOT NULL,
    canonical_hash BLOB NOT NULL CHECK (length(canonical_hash) = 32),
    task_uuid TEXT,
    development_session_id TEXT NOT NULL,
    agent_session_id TEXT,
    agent_uuid TEXT,
    occurred_at TEXT NOT NULL,
    received_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    correlation_id TEXT,
    source_epoch TEXT,
    source_sequence INTEGER CHECK (source_sequence >= 0),
    payload_json TEXT NOT NULL CHECK (json_valid(payload_json)),
    expected_version INTEGER CHECK (expected_version >= 0),
    result_task_version INTEGER CHECK (result_task_version >= 0),
    UNIQUE (project_id, source_id, idempotency_key),
    UNIQUE (project_id, sequence_number),
    UNIQUE (project_id, task_uuid, sequence_number),
    FOREIGN KEY (project_id, source_id, principal_id) REFERENCES event_sources(project_id, source_id, principal_id),
    FOREIGN KEY (project_id, development_session_id) REFERENCES development_sessions(project_id, session_id),
    FOREIGN KEY (project_id, development_session_id, task_uuid) REFERENCES development_session_tasks(project_id, development_session_id, task_uuid),
    FOREIGN KEY (project_id, agent_session_id, agent_uuid, development_session_id, principal_id) REFERENCES agent_sessions(project_id, agent_session_id, agent_uuid, development_session_id, principal_id),
    FOREIGN KEY (project_id, agent_session_id, development_session_id, task_uuid) REFERENCES agent_session_tasks(project_id, agent_session_id, development_session_id, task_uuid),
    CHECK ((agent_session_id IS NULL AND agent_uuid IS NULL) OR (agent_session_id IS NOT NULL AND agent_uuid IS NOT NULL)),
    CHECK (event_type NOT IN ('agent.started', 'agent.task_started') OR (agent_session_id IS NOT NULL AND agent_uuid IS NOT NULL)),
    CHECK (event_type NOT IN ('task.started', 'agent.task_started') OR task_uuid IS NOT NULL),
    CHECK ((source_epoch IS NULL AND source_sequence IS NULL) OR (source_epoch IS NOT NULL AND source_sequence IS NOT NULL))
) STRICT;
CREATE INDEX development_events_project_sequence ON development_events(project_id, sequence_number);
CREATE INDEX development_events_task_sequence ON development_events(project_id, task_uuid, sequence_number);
CREATE INDEX development_events_session_sequence ON development_events(project_id, development_session_id, sequence_number);
CREATE TRIGGER development_events_source_guard BEFORE INSERT ON development_events BEGIN
    SELECT RAISE(ABORT, 'event source revoked') WHERE EXISTS (
        SELECT 1 FROM event_sources WHERE project_id = NEW.project_id AND source_id = NEW.source_id AND enabled = 0
    );
    SELECT RAISE(ABORT, 'agent source requires session') WHERE NEW.agent_session_id IS NULL AND EXISTS (
        SELECT 1 FROM event_sources WHERE project_id = NEW.project_id AND source_id = NEW.source_id AND source_kind = 'agent'
    );
END;
CREATE TRIGGER development_events_no_update BEFORE UPDATE ON development_events BEGIN
    SELECT RAISE(ABORT, 'development events are append-only');
END;
CREATE TRIGGER development_events_no_delete BEFORE DELETE ON development_events BEGIN
    SELECT RAISE(ABORT, 'development events are append-only');
END;

CREATE TABLE state_snapshots (
    project_id TEXT NOT NULL REFERENCES projects(project_id),
    watermark INTEGER NOT NULL CHECK (watermark >= 0),
    projection_version INTEGER NOT NULL CHECK (projection_version > 0),
    payload BLOB NOT NULL,
    payload_hash BLOB NOT NULL CHECK (length(payload_hash) = 32),
    PRIMARY KEY (project_id, watermark, projection_version)
) STRICT;

-- First-round history subset. No collectors, command execution or report
-- generation is introduced by these storage records.
CREATE TABLE worktree_registry (
    project_id TEXT NOT NULL REFERENCES projects(project_id),
    worktree_id TEXT NOT NULL,
    controlled_locator TEXT NOT NULL,
    PRIMARY KEY (project_id, worktree_id)
) STRICT;
CREATE TABLE git_snapshots (
    project_id TEXT NOT NULL,
    git_snapshot_id TEXT NOT NULL,
    worktree_id TEXT NOT NULL,
    head_sha TEXT,
    branch TEXT,
    detached INTEGER CHECK (detached IN (0, 1)),
    clean INTEGER CHECK (clean IN (0, 1)),
    capture_started_at TEXT NOT NULL,
    capture_finished_at TEXT NOT NULL,
    snapshot_atomic INTEGER NOT NULL CHECK (snapshot_atomic IN (0, 1)),
    PRIMARY KEY (project_id, git_snapshot_id),
    FOREIGN KEY (project_id, worktree_id) REFERENCES worktree_registry(project_id, worktree_id)
) STRICT;
CREATE TABLE file_changes (
    project_id TEXT NOT NULL,
    file_change_id TEXT NOT NULL,
    git_snapshot_id TEXT NOT NULL,
    task_uuid TEXT,
    relative_path TEXT NOT NULL,
    git_status TEXT NOT NULL CHECK (length(git_status) = 2),
    observation_scope TEXT NOT NULL,
    PRIMARY KEY (project_id, file_change_id),
    UNIQUE (project_id, git_snapshot_id, relative_path, git_status),
    FOREIGN KEY (project_id, git_snapshot_id) REFERENCES git_snapshots(project_id, git_snapshot_id),
    FOREIGN KEY (project_id, task_uuid) REFERENCES development_tasks(project_id, task_uuid)
) STRICT;
CREATE TABLE evidence (
    project_id TEXT NOT NULL REFERENCES projects(project_id),
    evidence_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    source_id TEXT NOT NULL,
    principal_id TEXT NOT NULL,
    trust_level TEXT NOT NULL,
    content_hash BLOB NOT NULL CHECK (length(content_hash) = 32),
    controlled_locator TEXT,
    captured_at TEXT NOT NULL,
    command_arguments_json TEXT CHECK (command_arguments_json IS NULL OR (json_valid(command_arguments_json) AND json_type(command_arguments_json) = 'array')),
    exit_code INTEGER,
    PRIMARY KEY (project_id, evidence_id),
    FOREIGN KEY (project_id, source_id, principal_id) REFERENCES event_sources(project_id, source_id, principal_id)
) STRICT;
CREATE TRIGGER evidence_no_update BEFORE UPDATE ON evidence BEGIN
    SELECT RAISE(ABORT, 'evidence is immutable');
END;
CREATE TRIGGER evidence_no_delete BEFORE DELETE ON evidence BEGIN
    SELECT RAISE(ABORT, 'evidence is immutable');
END;
CREATE TABLE build_runs (
    project_id TEXT NOT NULL,
    build_run_id TEXT NOT NULL,
    task_uuid TEXT NOT NULL,
    development_session_id TEXT NOT NULL,
    source_sha TEXT NOT NULL,
    environment TEXT NOT NULL CHECK (environment IN ('development', 'staging', 'production')),
    started_at TEXT NOT NULL,
    finished_at TEXT,
    command_evidence_id TEXT,
    exit_code INTEGER,
    log_evidence_id TEXT,
    PRIMARY KEY (project_id, build_run_id),
    FOREIGN KEY (project_id, development_session_id, task_uuid) REFERENCES development_session_tasks(project_id, development_session_id, task_uuid),
    FOREIGN KEY (project_id, command_evidence_id) REFERENCES evidence(project_id, evidence_id),
    FOREIGN KEY (project_id, log_evidence_id) REFERENCES evidence(project_id, evidence_id),
    CHECK (exit_code IS NULL OR finished_at IS NOT NULL)
) STRICT;
CREATE INDEX build_runs_task_finished ON build_runs(project_id, task_uuid, finished_at);
CREATE INDEX build_runs_source_environment ON build_runs(project_id, source_sha, environment);
CREATE TABLE test_runs (
    project_id TEXT NOT NULL,
    test_run_id TEXT NOT NULL,
    task_uuid TEXT NOT NULL,
    development_session_id TEXT NOT NULL,
    source_sha TEXT NOT NULL,
    environment TEXT NOT NULL CHECK (environment IN ('development', 'staging', 'production')),
    started_at TEXT NOT NULL,
    finished_at TEXT,
    command_evidence_id TEXT,
    exit_code INTEGER,
    log_evidence_id TEXT,
    total_count INTEGER CHECK (total_count >= 0),
    failed_count INTEGER CHECK (failed_count >= 0),
    skipped_count INTEGER CHECK (skipped_count >= 0),
    report_format_version TEXT,
    PRIMARY KEY (project_id, test_run_id),
    FOREIGN KEY (project_id, development_session_id, task_uuid) REFERENCES development_session_tasks(project_id, development_session_id, task_uuid),
    FOREIGN KEY (project_id, command_evidence_id) REFERENCES evidence(project_id, evidence_id),
    FOREIGN KEY (project_id, log_evidence_id) REFERENCES evidence(project_id, evidence_id),
    CHECK (exit_code IS NULL OR finished_at IS NOT NULL),
    CHECK (total_count IS NULL OR failed_count IS NULL OR total_count >= failed_count),
    CHECK (total_count IS NULL OR skipped_count IS NULL OR total_count >= skipped_count),
    CHECK (total_count IS NULL OR failed_count IS NULL OR skipped_count IS NULL OR total_count >= failed_count + skipped_count)
) STRICT;
CREATE INDEX test_runs_task_finished ON test_runs(project_id, task_uuid, finished_at);
CREATE INDEX test_runs_source_environment ON test_runs(project_id, source_sha, environment);
CREATE TABLE quality_checks (
    project_id TEXT NOT NULL,
    quality_check_id TEXT NOT NULL,
    task_uuid TEXT NOT NULL,
    check_kind TEXT NOT NULL,
    source_sha TEXT NOT NULL,
    reviewer_principal_id TEXT NOT NULL,
    reviewer_agent_uuid TEXT,
    conclusion TEXT NOT NULL,
    evidence_id TEXT NOT NULL,
    PRIMARY KEY (project_id, quality_check_id),
    FOREIGN KEY (project_id, task_uuid) REFERENCES development_tasks(project_id, task_uuid),
    FOREIGN KEY (project_id, reviewer_agent_uuid) REFERENCES project_agents(project_id, agent_uuid),
    FOREIGN KEY (project_id, evidence_id) REFERENCES evidence(project_id, evidence_id)
) STRICT;
CREATE TABLE development_reports (
    project_id TEXT NOT NULL,
    report_id TEXT NOT NULL,
    development_session_id TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0),
    cutoff_sequence INTEGER NOT NULL CHECK (cutoff_sequence >= 0),
    sections_json TEXT NOT NULL CHECK (json_valid(sections_json)),
    coverage_json TEXT NOT NULL CHECK (json_valid(coverage_json)),
    content_hash BLOB NOT NULL CHECK (length(content_hash) = 32),
    PRIMARY KEY (project_id, report_id, revision),
    UNIQUE (project_id, development_session_id, revision),
    FOREIGN KEY (project_id, development_session_id) REFERENCES development_sessions(project_id, session_id)
) STRICT;
CREATE TRIGGER development_reports_cutoff BEFORE INSERT ON development_reports
WHEN NEW.cutoff_sequence > 0 AND NOT EXISTS (
    SELECT 1 FROM development_events
    WHERE project_id = NEW.project_id AND sequence_number = NEW.cutoff_sequence
) BEGIN
    SELECT RAISE(ABORT, 'report cutoff is outside the project history');
END;
CREATE TRIGGER development_reports_no_update BEFORE UPDATE ON development_reports BEGIN
    SELECT RAISE(ABORT, 'report revisions are immutable');
END;
CREATE TRIGGER development_reports_no_delete BEFORE DELETE ON development_reports BEGIN
    SELECT RAISE(ABORT, 'report revisions are immutable');
END;
CREATE TABLE report_sources (
    project_id TEXT NOT NULL,
    report_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    evidence_id TEXT NOT NULL,
    PRIMARY KEY (project_id, report_id, revision, evidence_id),
    FOREIGN KEY (project_id, report_id, revision) REFERENCES development_reports(project_id, report_id, revision) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, evidence_id) REFERENCES evidence(project_id, evidence_id)
) STRICT;
-- Stage the links in the same transaction before publishing the revision.
CREATE TRIGGER report_sources_no_late_insert BEFORE INSERT ON report_sources
WHEN EXISTS (
    SELECT 1 FROM development_reports
    WHERE project_id = NEW.project_id AND report_id = NEW.report_id AND revision = NEW.revision
) BEGIN
    SELECT RAISE(ABORT, 'report revision sources are sealed');
END;
CREATE TRIGGER report_sources_no_update BEFORE UPDATE ON report_sources BEGIN
    SELECT RAISE(ABORT, 'report sources are immutable');
END;
CREATE TRIGGER report_sources_no_delete BEFORE DELETE ON report_sources BEGIN
    SELECT RAISE(ABORT, 'report sources are immutable');
END;
