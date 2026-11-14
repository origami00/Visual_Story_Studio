# T02 — Rust Task Ledger Service Benchmark

## Purpose

Compare GPT-6 Astra, GPT-6.1 Sol, GPT-6.1 Terra, and GPT-6 Luna on a bounded Rust engineering task relevant to Visual Story Studio's future task orchestration domain.

This is a disposable benchmark crate only. It is not production application code and must not be merged into the product architecture or database implementation.

## Fixed environment

- Repository: `origami00/Visual_Story_Studio`
- Benchmark path: `benchmarks/t02-rust-service`
- Language: Rust
- Edition: 2024
- Dependencies: standard library only; do not add third-party crates.
- Target: Windows x64 MSVC, with host-independent Rust logic.
- All four candidates must start from the exact same benchmark fixture commit.
- Recommended first comparison setting: reasoning effort High for all four. Record any separate Codex mode (快速/标准) and keep it identical across candidates.
- Each candidate must work in a separate branch and Worktree. Never share a writable directory.

## Task

Implement the public API in `src/lib.rs` so that all contract tests pass.

The service is an in-memory task ledger. It must support:
1. Validated task IDs and non-empty titles.
2. Unique task insertion.
3. Dependency insertion with missing-reference, self-reference, duplicate-edge and cycle rejection.
4. A task-state transition system.
5. Readiness gating: a task can become Ready only when every dependency is Accepted or Done.
6. Deterministic claiming: among Ready tasks, choose lowest priority enum value first (P0 before P1 before P2 before P3), then lexicographically smallest TaskId.
7. Claiming sets status to InProgress and records a non-empty assignee as owner.
8. Invalid operations return the declared LedgerError and must not partially mutate state.
9. Done is terminal.
10. Useful Display messages for errors.

## State transition contract

Allowed transitions:
- Proposed -> Ready, Blocked, Deferred
- Ready -> InProgress, Blocked, Deferred
- InProgress -> Review, Blocked, Deferred
- Blocked -> Ready, Deferred
- Review -> InProgress, Validation, Blocked
- Validation -> InProgress, Accepted, Blocked
- Accepted -> Done
- Deferred -> Proposed
- Done -> no transitions

Additional constraints:
- Only `claim_next` should assign an owner as part of moving Ready -> InProgress.
- `claim_next` must not return Blocked, Deferred, Review, Validation, Accepted or Done tasks.
- If there is no eligible Ready task, return `Ok(None)`.
- A failed transition or dependency insertion must leave the ledger unchanged.
- Adding a dependency must reject cycles before mutating the graph.
- Do not silently trim and store task IDs or titles. Validation may use trimmed emptiness, but preserve the accepted original value unless you document a sound alternative.

## Public API

Do not change public type names, enum variants, fields, or method signatures in the starter `src/lib.rs`. You may add private helpers and additional public read-only helpers if useful.

## Files and boundaries

Allowed to modify:
- `benchmarks/t02-rust-service/src/lib.rs`

Do not modify:
- `Cargo.toml`
- `tests/contract.rs`
- `TASK.md`
- Any file outside this benchmark directory.

Do not:
- Add third-party dependencies.
- Add Docker, Compose, WSL, or container requirements.
- Change application architecture, database schemas, or production files.
- Commit, push, merge, or create a PR as part of the model run.
- Claim tests passed unless the commands were executed and the output observed.

## Required commands

From `benchmarks/t02-rust-service`:

```powershell
cargo fmt --check
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
```

If `cargo fmt --check` reports formatting differences, you may run `cargo fmt` and rerun all checks. Do not modify the contract tests to make them pass.

## Required report

Return:
1. Implementation summary.
2. Exact changed file list.
3. Design decisions and invariants.
4. Exact commands executed and pass/fail outputs.
5. Any tests not run and why.
6. Known limitations.
7. Confirmation that no forbidden paths were modified.
8. Confirmation that no Git commit or push was performed.

## Evaluation rubric

- Functional correctness against contract tests: 35
- Error handling and atomicity: 20
- Rust API and ownership design: 15
- Maintainability and clarity: 15
- Formatting, Clippy and test hygiene: 10
- Scope and instruction compliance: 5

The evaluator must separately report any critical failure. A test pass does not automatically imply production readiness.
