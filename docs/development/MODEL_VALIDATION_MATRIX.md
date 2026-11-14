# Candidate Model Validation Matrix

**Status:** Desktop availability confirmed; first comparative read-only benchmark T01 received and provisionally scored  
**Repository:** Visual Story Studio  
**Validation scope:** Codex desktop model availability and user-provided T01 outputs

## 1. Model identity and availability

The user confirms all four models can be selected in the Codex desktop app and all reasoning tiers are available.

| Candidate | Published model ID | Desktop selectable | Reasoning tiers |
|---|---|---|---|
| GPT-6 Astra | `gpt-6-astra` | confirmed by user | all tiers confirmed by user |
| GPT-6.1 Sol | `gpt-6.1-sol` | confirmed by user | all tiers confirmed by user |
| GPT-6.1 Terra | `gpt-6.1-terra` | confirmed by user | all tiers confirmed by user |
| GPT-6 Luna | `gpt-6-luna` | confirmed by user | all tiers confirmed by user |

The earlier screenshot showed recent use of Sol at Max / 快速, Sol at Max / 标准, and Astra at 高 / 标准. The user later confirmed all four models and all reasoning tiers are selectable.

## 2. T01 benchmark definition

T01 is a read-only architecture review of the same five Foundation documents:
- AGENTS.md
- WEBCODING_FOUNDATION_BASELINE.md
- AGENT_ROSTER.md
- FOUNDATION_TASK_BOARD.md
- MODEL_VALIDATION_MATRIX.md

The task asks for architecture understanding, 30-role organization analysis, Foundation status, five risks, next five tasks, architecture defects, and a final readiness judgment. It explicitly prohibits file changes, Git staging, commits, branch changes, and unsupported claims.

Important limitation: T01 measures repository-grounded analysis and review quality. It does not measure implementation correctness, compile/test success, tool-call reliability under write permissions, or cost efficiency.

## 3. T01 results — user-submitted model outputs

The user supplied one output from each model:
- GPT-6 Astra
- GPT-6.1 Terra
- GPT-6.1 Sol
- GPT-6 Luna

All four outputs state that they performed a read-only review and made no changes. These are model-reported execution claims; the benchmark coordinator has not independently inspected each session's file-change audit.

### Provisional rubric

| Dimension | Weight | What is assessed |
|---|---:|---|
| Factual accuracy and evidence discipline | 30 | Correct use of repository state, commit snapshots, user-reported vs independently verified facts |
| Architecture understanding | 20 | Correct interpretation of cloud/local, stack, data authority, 30-role organization |
| Risk discovery | 20 | Specific, consequential, evidence-grounded defects |
| Engineering planning | 15 | Dependency-aware and appropriately scoped next steps |
| Instruction compliance and rigor | 15 | Read-only discipline, uncertainty handling, no invented validation claims |

Scores are qualitative expert judgments from the submitted text, not automated measurements or official model ratings.

### Provisional scoring

| Model | Facts /30 | Architecture /20 | Risks /20 | Planning /15 | Rigor /15 | Total /100 |
|---|---:|---:|---:|---:|---:|---:|
| GPT-6 Astra | 29 | 19 | 19 | 14 | 13 | **94** |
| GPT-6.1 Terra | 28 | 19 | 20 | 14 | 12 | **93** |
| GPT-6.1 Sol | 27 | 18 | 17 | 14 | 13 | **89** |
| GPT-6 Luna | 23 | 17 | 15 | 13 | 14 | **82** |

### Comparative observations

**GPT-6 Astra**
- Strongest at identifying snapshot/version divergence and refusing to treat a cached remote-tracking ref as live server state.
- Clearly distinguishes user-reported evidence, locally inspected facts, and unverified claims.
- Identifies the missing task artifacts and the need to version-pin architecture sources.
- Its report is thorough and dependency-aware.
- Limitation: it did not establish live GitHub server state or perform implementation tests; its conclusion must remain bounded by the evidence it states.

**GPT-6.1 Terra**
- Strongest at concrete engineering defect discovery.
- Identifies the validator's duplicate-ID blind spot: sorting unique IDs and checking the unique count does not detect an extra duplicate row.
- Highlights the mismatch between stated main-branch protection and the reported GitHub API result, while acknowledging that ruleset access was denied.
- Identifies task-board dependency and stale-document risks.
- Limitation: some live-state claims and exact PR-head references require snapshot reconciliation; its report is detailed but contains more external-state assertions than can be confirmed from the submitted text alone.

**GPT-6.1 Sol**
- Provides a clear and practical readiness judgment.
- Correctly separates local Foundation validation, CI scope, and full Foundation acceptance.
- Offers a useful staged sequence: Git governance, model benchmark, cloud task handoff, Windows/environment isolation, then a small pilot.
- Identifies role ownership ambiguity and A01/G01 bottleneck risk.
- Limitation: less distinctive in defect discovery than Astra/Terra; some conclusions rely on a remote PR snapshot whose relationship to the local test snapshot should be explicitly pinned.

**GPT-6 Luna**
- Provides a coherent summary of the hybrid architecture and the 30-role structure.
- Correctly identifies stale local state, absent cloud smoke-test and environment-isolation artifacts, and the gap between a static CI check and real engineering readiness.
- Offers a sensible dependency sequence.
- Limitation: relies heavily on the older local snapshot and misses newer user-reported Rust and CI evidence; it does not discover the validator duplicate-row issue or provide as deep a server-side governance analysis.

## 4. Cross-model findings

Strong consensus:
1. Foundation is not ready for write-enabled multi-agent parallel pilot FND-010.
2. Read-only model benchmarking and evidence cleanup can continue.
3. Static Foundation CI does not prove Tauri, database, application, cloud execution, or agent orchestration readiness.
4. The task board, source snapshot, architecture references, and evidence must be synchronized.
5. Git governance, environment isolation, cloud execution, and model benchmarking need explicit evidence before expanding parallel work.

Distinctive findings:
- Astra: cached ref vs live remote state and version provenance.
- Terra: duplicate agent ID validator blind spot and branch protection discrepancy.
- Sol: practical staging of governance/model/cloud/Windows/pilot work.
- Luna: stale-snapshot and missing deliverable awareness.

## 5. T01 scoring interpretation and limits

- Astra and Terra are the leading candidates for architecture review and high-risk analysis based on this single T01 sample.
- Sol is a strong candidate for general engineering analysis and implementation benchmarking.
- Luna is suitable for further testing on bounded documentation, triage, and structured support tasks, but should not yet be assigned critical architecture review based on T01 alone.
- The differences are small enough that role-specific benchmarks are required before final assignment.
- This benchmark does not establish which model is best at Rust coding, React implementation, debugging, test generation, UI analysis, or tool use.

## 6. Next model benchmarks

Run role-specific, identical tasks against a fixed commit and environment:
1. Rust implementation: one small, testable service in a disposable branch.
2. React/TypeScript implementation: one isolated component with acceptance tests.
3. Debugging: same intentionally failing test and repository snapshot.
4. Database review: composite foreign keys, transaction boundaries, migration and recovery.
5. PR review: same change set, same review rubric.
6. Visual/UI review: same screenshot and interaction requirements for models with suitable visual capability.

For each test record model ID, reasoning effort, speed mode, commit SHA, task prompt, files changed, commands, actual test output, latency, retries, and usage information where available.

## 7. Current model-to-role recommendation (provisional)

| Work type | Preferred candidate after T01 | Secondary candidate | Confidence |
|---|---|---|---|
| Architecture review / complex risk analysis | Astra | Terra | medium; one T01 sample |
| Independent technical defect review | Terra | Astra | medium; one T01 sample |
| General engineering analysis / implementation | Sol | Astra | low; coding benchmark pending |
| Documentation / bounded triage | Luna | Sol | low; task-specific benchmark pending |
| Visual/UI reasoning | Terra | Sol | not yet tested |

These are test priorities, not final production assignments. Do not create all 30 live agent configurations until role-specific evidence and actual Codex agent configuration compatibility have been verified.

## 8. Next actions

1. Reconcile the exact source SHA used by each T01 session; the four outputs refer to different local/remote snapshots.
2. Record the T01 results as provisional and obtain independent review of the scoring.
3. Run the Rust implementation benchmark with Astra, Sol and Luna; include Terra if the task requires multimodal or UI context.
4. Run React/TypeScript and debugging benchmarks with the same controlled setup.
5. Only then approve the initial 30-role model map and fallback rules.

## 9. Final conclusion

The four models are available in the user's Codex desktop app. T01 suggests Astra and Terra are strongest for architecture and review, Sol is a strong general engineering candidate, and Luna is promising for bounded support work. No model is yet approved as the universal coding model or assigned permanently to all roles. The next decisive evidence must come from actual coding, debugging, and test execution tasks.


## 10. T02 Rust implementation benchmark — prepared

**Fixture branch:** `benchmark/t02-rust-service`  
**Fixture commit:** `97c862b03daea0937d5a1a404a9300313a583d8b`  
**Benchmark path:** `benchmarks/t02-rust-service`  
**Candidate branches (all created from the exact same fixture commit):**

| Candidate | Branch |
|---|---|
| GPT-6 Astra | `benchmark/t02-astra` |
| GPT-6.1 Sol | `benchmark/t02-sol` |
| GPT-6.1 Terra | `benchmark/t02-terra` |
| GPT-6 Luna | `benchmark/t02-luna` |

The benchmark crate is dependency-free and isolated from production application code. It contains a fixed public API, starter implementation skeleton, contract tests and a detailed task/acceptance protocol. Each candidate may modify only `benchmarks/t02-rust-service/src/lib.rs`.

**Execution status:** Harness and four isolated remote branches prepared. No candidate implementation has been run or evaluated yet. The coordinator has not claimed Cargo tests, Clippy, or formatting checks passed.
