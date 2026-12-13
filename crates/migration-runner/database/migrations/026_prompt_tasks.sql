-- D03. These tasks store an author's local, frozen selection and prompt.
-- They convey no authority to run any assistant, instruction or shell command.
CREATE TABLE prompt_tasks (
    id TEXT NOT NULL PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    work_id TEXT,
    document_id TEXT,
    node_id TEXT,
    selection_snapshot_json TEXT NOT NULL CHECK(json_type(selection_snapshot_json)='object'),
    task_type TEXT NOT NULL CHECK(length(trim(task_type)) BETWEEN 1 AND 100),
    prompt_text TEXT NOT NULL CHECK(length(trim(prompt_text)) BETWEEN 1 AND 40000),
    created_at INTEGER NOT NULL CHECK(created_at BETWEEN 0 AND 9007199254740991),
    CHECK(work_id IS NOT NULL OR (document_id IS NULL AND node_id IS NULL)),
    FOREIGN KEY(work_id,project_id) REFERENCES works(id,project_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(document_id,work_id) REFERENCES documents(id,work_id) ON UPDATE RESTRICT ON DELETE RESTRICT,
    FOREIGN KEY(node_id,work_id) REFERENCES story_nodes(id,work_id) ON UPDATE RESTRICT ON DELETE RESTRICT
) STRICT;
CREATE INDEX idx_prompt_task_document ON prompt_tasks(document_id,created_at DESC,id);
CREATE INDEX idx_prompt_task_node ON prompt_tasks(node_id,created_at DESC,id) WHERE node_id IS NOT NULL;
CREATE INDEX idx_prompt_task_work ON prompt_tasks(work_id,created_at DESC,id);
CREATE INDEX idx_prompt_task_project ON prompt_tasks(project_id,created_at DESC,id);

CREATE TRIGGER trg_prompt_task_frozen
BEFORE UPDATE ON prompt_tasks
BEGIN SELECT RAISE(ABORT,'PROMPT_TASK_IMMUTABLE'); END;
CREATE TRIGGER trg_prompt_task_preserve
BEFORE DELETE ON prompt_tasks
BEGIN SELECT RAISE(ABORT,'PROMPT_TASK_IMMUTABLE'); END;
