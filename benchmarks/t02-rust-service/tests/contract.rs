use vss_t02_task_ledger::{
    LedgerError, Priority, Task, TaskId, TaskLedger, TaskStatus,
};

fn id(value: &str) -> TaskId {
    TaskId::new(value).expect("valid task id")
}

fn task(value: &str, priority: Priority) -> Task {
    Task::new(id(value), format!("Task {value}"), priority)
}

fn add(ledger: &mut TaskLedger, value: &str, priority: Priority) {
    ledger.add_task(task(value, priority)).expect("task inserts");
}

fn accept_and_finish(ledger: &mut TaskLedger, value: &str) {
    let task_id = id(value);
    ledger.transition(&task_id, TaskStatus::Ready).unwrap();
    let claimed = ledger.claim_next("benchmark-agent").unwrap();
    assert_eq!(claimed, Some(task_id.clone()));
    ledger.transition(&task_id, TaskStatus::Review).unwrap();
    ledger.transition(&task_id, TaskStatus::Validation).unwrap();
    ledger.transition(&task_id, TaskStatus::Accepted).unwrap();
    ledger.transition(&task_id, TaskStatus::Done).unwrap();
}

#[test]
fn rejects_blank_task_ids_and_titles() {
    assert_eq!(TaskId::new("  "), Err(LedgerError::InvalidTaskId));

    let mut ledger = TaskLedger::new();
    let invalid = Task::new(id("T-1"), "  ", Priority::P1);
    assert_eq!(ledger.add_task(invalid), Err(LedgerError::EmptyTitle));
}

#[test]
fn rejects_duplicate_task_ids() {
    let mut ledger = TaskLedger::new();
    add(&mut ledger, "T-1", Priority::P1);
    assert_eq!(
        ledger.add_task(task("T-1", Priority::P2)),
        Err(LedgerError::DuplicateTask(id("T-1")))
    );
    assert_eq!(ledger.len(), 1);
}

#[test]
fn rejects_missing_self_and_duplicate_dependencies() {
    let mut ledger = TaskLedger::new();
    add(&mut ledger, "A", Priority::P1);
    add(&mut ledger, "B", Priority::P1);

    assert_eq!(
        ledger.add_dependency(&id("A"), &id("MISSING")),
        Err(LedgerError::DependencyNotFound(id("MISSING")))
    );
    assert_eq!(
        ledger.add_dependency(&id("A"), &id("A")),
        Err(LedgerError::SelfDependency(id("A")))
    );

    ledger.add_dependency(&id("A"), &id("B")).unwrap();
    assert_eq!(
        ledger.add_dependency(&id("A"), &id("B")),
        Err(LedgerError::DuplicateDependency(id("B")))
    );
}

#[test]
fn rejects_dependency_cycles() {
    let mut ledger = TaskLedger::new();
    add(&mut ledger, "A", Priority::P1);
    add(&mut ledger, "B", Priority::P1);
    add(&mut ledger, "C", Priority::P1);

    ledger.add_dependency(&id("B"), &id("A")).unwrap();
    ledger.add_dependency(&id("C"), &id("B")).unwrap();

    assert_eq!(
        ledger.add_dependency(&id("A"), &id("C")),
        Err(LedgerError::DependencyCycle)
    );
}

#[test]
fn a_task_cannot_become_ready_until_dependencies_are_done() {
    let mut ledger = TaskLedger::new();
    add(&mut ledger, "PARENT", Priority::P1);
    add(&mut ledger, "CHILD", Priority::P0);
    ledger.add_dependency(&id("CHILD"), &id("PARENT")).unwrap();

    assert_eq!(
        ledger.transition(&id("CHILD"), TaskStatus::Ready),
        Err(LedgerError::DependenciesNotSatisfied(id("CHILD")))
    );

    accept_and_finish(&mut ledger, "PARENT");
    ledger.transition(&id("CHILD"), TaskStatus::Ready).unwrap();
    assert_eq!(ledger.get(&id("CHILD")).unwrap().status, TaskStatus::Ready);
}

#[test]
fn claim_uses_priority_then_lexical_task_id_and_sets_owner() {
    let mut ledger = TaskLedger::new();
    add(&mut ledger, "Z-P2", Priority::P2);
    add(&mut ledger, "B-P0", Priority::P0);
    add(&mut ledger, "A-P0", Priority::P0);

    for value in ["Z-P2", "B-P0", "A-P0"] {
        ledger.transition(&id(value), TaskStatus::Ready).unwrap();
    }

    let claimed = ledger.claim_next("agent-1").unwrap().unwrap();
    assert_eq!(claimed, id("A-P0"));

    let claimed_task = ledger.get(&id("A-P0")).unwrap();
    assert_eq!(claimed_task.status, TaskStatus::InProgress);
    assert_eq!(claimed_task.owner.as_deref(), Some("agent-1"));
}

#[test]
fn claim_rejects_blank_assignee_and_returns_none_when_no_work_is_ready() {
    let mut ledger = TaskLedger::new();
    assert_eq!(
        ledger.claim_next("  "),
        Err(LedgerError::EmptyAssignee)
    );
    assert_eq!(ledger.claim_next("agent-1").unwrap(), None);
}

#[test]
fn invalid_state_transitions_are_rejected_without_mutation() {
    let mut ledger = TaskLedger::new();
    add(&mut ledger, "T-1", Priority::P1);

    assert_eq!(
        ledger.transition(&id("T-1"), TaskStatus::Done),
        Err(LedgerError::InvalidTransition {
            from: TaskStatus::Proposed,
            to: TaskStatus::Done,
        })
    );
    assert_eq!(ledger.get(&id("T-1")).unwrap().status, TaskStatus::Proposed);
}

#[test]
fn completed_tasks_are_terminal() {
    let mut ledger = TaskLedger::new();
    add(&mut ledger, "T-1", Priority::P1);
    accept_and_finish(&mut ledger, "T-1");

    assert_eq!(
        ledger.transition(&id("T-1"), TaskStatus::Ready),
        Err(LedgerError::InvalidTransition {
            from: TaskStatus::Done,
            to: TaskStatus::Ready,
        })
    );
    assert_eq!(ledger.get(&id("T-1")).unwrap().status, TaskStatus::Done);
}

#[test]
fn unknown_task_operations_return_task_not_found() {
    let mut ledger = TaskLedger::new();
    assert_eq!(
        ledger.transition(&id("UNKNOWN"), TaskStatus::Ready),
        Err(LedgerError::TaskNotFound(id("UNKNOWN")))
    );
    assert_eq!(
        ledger.add_dependency(&id("UNKNOWN"), &id("ALSO-UNKNOWN")),
        Err(LedgerError::TaskNotFound(id("UNKNOWN")))
    );
}
