//! T02 Rust engineering benchmark.
//!
//! Implement the public API below without adding third-party dependencies.
//! See TASK.md for behavioral requirements. Do not change the public type or
//! method signatures; the contract tests depend on them.

use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TaskId(String);

impl TaskId {
    pub fn new(value: impl Into<String>) -> Result<Self, LedgerError> {
        let value = value.into();
        if value.trim().is_empty() {
            return Err(LedgerError::InvalidTaskId);
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    P0,
    P1,
    P2,
    P3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStatus {
    Proposed,
    Ready,
    InProgress,
    Blocked,
    Review,
    Validation,
    Accepted,
    Done,
    Deferred,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub id: TaskId,
    pub title: String,
    pub priority: Priority,
    pub status: TaskStatus,
    pub owner: Option<String>,
    pub dependencies: Vec<TaskId>,
}

impl Task {
    pub fn new(
        id: TaskId,
        title: impl Into<String>,
        priority: Priority,
    ) -> Self {
        Self {
            id,
            title: title.into(),
            priority,
            status: TaskStatus::Proposed,
            owner: None,
            dependencies: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedgerError {
    InvalidTaskId,
    EmptyTitle,
    EmptyAssignee,
    DuplicateTask(TaskId),
    TaskNotFound(TaskId),
    DependencyNotFound(TaskId),
    SelfDependency(TaskId),
    DuplicateDependency(TaskId),
    DependencyCycle,
    DependenciesNotSatisfied(TaskId),
    InvalidTransition {
        from: TaskStatus,
        to: TaskStatus,
    },
}

impl fmt::Display for LedgerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // TODO(T02): provide useful, stable human-readable messages.
        write!(f, "{self:?}")
    }
}

impl std::error::Error for LedgerError {}

#[derive(Debug, Default)]
pub struct TaskLedger {
    tasks: BTreeMap<TaskId, Task>,
}

impl TaskLedger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_task(&mut self, task: Task) -> Result<(), LedgerError> {
        // TODO(T02): validate and insert a task.
        let _ = task;
        unimplemented!("T02: implement add_task")
    }

    pub fn add_dependency(
        &mut self,
        task_id: &TaskId,
        dependency_id: &TaskId,
    ) -> Result<(), LedgerError> {
        // TODO(T02): add an existing dependency and reject cycles.
        let _ = (task_id, dependency_id);
        unimplemented!("T02: implement add_dependency")
    }

    pub fn transition(
        &mut self,
        task_id: &TaskId,
        next: TaskStatus,
    ) -> Result<(), LedgerError> {
        // TODO(T02): enforce the state machine and dependency readiness.
        let _ = (task_id, next);
        unimplemented!("T02: implement transition")
    }

    pub fn claim_next(
        &mut self,
        assignee: &str,
    ) -> Result<Option<TaskId>, LedgerError> {
        // TODO(T02): claim the highest-priority eligible Ready task.
        let _ = assignee;
        unimplemented!("T02: implement claim_next")
    }

    pub fn get(&self, task_id: &TaskId) -> Option<&Task> {
        self.tasks.get(task_id)
    }

    pub fn len(&self) -> usize {
        self.tasks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }
}
