# Candidate Model Validation Matrix

**Status:** Six-model routing policy revised by user on 2026-11-18 based on observed coding performance and relative cost; historical T01/T02 records retained without reinterpretation  
**Repository:** Visual Story Studio  
**Validation scope:** Codex desktop model availability and user-provided T01 outputs

## 1. Model identity and availability

The user previously confirmed GPT-6 Astra, GPT-6.1 Sol, GPT-6.1 Terra and GPT-6 Luna as selectable. The six-model pool also includes GPT-6.2 Astra and GPT-6.2 Sol; their live availability still requires confirmation in the current Codex desktop client. On 2026-11-18 the user clarified that GPT-6 Astra and GPT-6.1 Sol have stronger observed coding ability than their corresponding GPT-6.2 models, and GPT-6 Astra has a higher overall price. This is the user's operational evidence and must guide routing; do not infer that newer versions are better coders or cheaper.

| Candidate | Published model ID | Desktop selectable | Reasoning tiers |
|---|---|---|---|
| GPT-6.2 Astra | `gpt-6.2-astra` | pending live Codex confirmation | pending live Codex confirmation |
| GPT-6 Astra (lower tier) | `gpt-6-astra` | previously confirmed by user | previously confirmed by user |
| GPT-6.2 Sol | `gpt-6.2-sol` | pending live Codex confirmation | pending live Codex confirmation |
| GPT-6.1 Sol (lower tier) | `gpt-6.1-sol` | previously confirmed by user | previously confirmed by user |
| GPT-6.1 Terra | `gpt-6.1-terra` | previously confirmed by user | previously confirmed by user |
| GPT-6 Luna | `gpt-6-luna` | previously confirmed by user | previously confirmed by user |

The original T01/T02 benchmark records below refer to the model versions tested at that time and are retained as historical evidence, not as a claim about GPT-6.2. The requested GPT-6.2 model IDs must be confirmed in the current Codex model picker before deployment is considered validated.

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
| GPT-6.1 Terra | 28 | 19 | 20 | 14 | 11 | **92** |
| GPT-6.1 Sol | 27 | 18 | 17 | 14 | 13 | **89** |
| GPT-6 Luna | 24 | 17 | 15 | 13 | 14 | **83** |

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


## 10. T02 Rust implementation benchmark — submitted materials reviewed

**Status:** Four candidate outputs received and statically reviewed from the user-uploaded archive. The coordinator did not rerun the four candidate implementations; all command results below are taken from the included raw logs and execution reports.

### Reported results

| Candidate | Contract tests | Additional unit tests | Clippy | Full cargo fmt --check |
|---|---:|---:|---|---|
| Astra | 10/10 | 7/7 | passed | failed due to pre-existing formatting in protected tests/contract.rs |
| Sol | 10/10 | 0 | passed | failed due to pre-existing formatting in protected tests/contract.rs |
| Terra | 10/10 | 0 | passed | failed due to pre-existing formatting in protected tests/contract.rs |
| Luna | 10/10 | 0 | passed | failed due to pre-existing formatting in protected tests/contract.rs |

All four reports state that the candidate modified only `src/lib.rs`, did not modify the fixed contract tests or manifest, and did not commit or push. These scope claims are based on the submitted reports and diffs; independent checkout-level verification remains pending.

### Provisional independent static-review scores

| Candidate | Functional correctness /35 | Error handling /20 | API and Rust design /15 | Maintainability /15 | Test quality /10 | Scope compliance /5 | Total |
|---|---:|---:|---:|---:|---:|---:|---:|
| Astra | 34 | 19 | 14 | 14 | 10 | 5 | **96** |
| Sol | 33 | 18 | 14 | 14 | 5 | 5 | **89** |
| Terra | 32 | 17 | 14 | 13 | 5 | 5 | **86** |
| Luna | 27 | 14 | 13 | 13 | 5 | 5 | **77** |

Scores are provisional qualitative judgments based on the uploaded source diffs, execution reports and raw test logs. They are not independently rerun benchmark results or official model ratings.

### Key code-review findings

**Astra**
- Strongest implementation and test depth in the submitted materials.
- Adds seven unit tests, including all 81 state pairs, owner preservation, full-ledger atomicity checks, diamond dependencies, multiple dependency gating, long-chain iterative cycle detection, and pre-populated public-field validation.
- Uses iterative dependency traversal and rechecks dependency readiness when claiming.
- No critical defect identified in the reviewed diff.
- Full `cargo fmt --check` is blocked by the fixed contract test formatting, while the report says the modified source file passes standalone rustfmt.

**Sol**
- Clean separation of state-transition rules via `TaskStatus::can_transition_to`.
- Iterative cycle detection, dependency validation, readiness checks and deterministic priority/ID selection.
- Rechecks dependencies at claim time and validates pre-populated dependencies when adding tasks.
- No critical defect identified in the reviewed diff.
- Adds no independent unit tests; only the 10 contract tests are reported.

**Terra**
- Correctly implements cycle detection, dependency gating, transition rules and claim-time readiness checks.
- Validates pre-populated dependency references and duplicate dependencies.
- No critical defect identified in the reviewed diff.
- Adds no independent unit tests; only the 10 contract tests are reported.

**Luna**
- Passes the 10 public contract tests and Clippy according to supplied logs.
- Critical hidden-case gap: `claim_next` filters by `Ready` status but does not re-check dependency satisfaction. Because dependencies can be added after a task becomes Ready, an unsatisfied task may be claimed.
- Additional gap: `add_task` validates title and duplicate task ID but does not validate pre-populated dependencies, duplicate edges, or a pre-populated Ready task's dependency gate. Public `Task` fields make this bypass reachable.
- These defects were not covered by the 10 contract tests.

### Formatting interpretation

All four full `cargo fmt --check` commands reportedly failed because the protected baseline `tests/contract.rs` had three pre-existing formatting differences. The reports state each modified `src/lib.rs` passed a standalone rustfmt check. Do not attribute the shared fixture formatting failure solely to any candidate. The benchmark harness should separate source-file formatting from baseline test-file formatting.

### T02 conclusion

- Astra is the current leading candidate for complex Rust implementation and invariant-heavy logic.
- Sol is a strong candidate for general Rust service implementation.
- Terra is a capable candidate, but requires deeper test-generation evidence.
- Luna should not independently own dependency scheduling or other invariant-critical logic until the identified gaps are corrected and retested.

The user has confirmed that this four-model division is the intended model allocation. It is adopted as the Visual Story Studio 30-role baseline in `AGENT_ROSTER.md` V1.0. No additional model-selection benchmarks (including T02 hidden tests, T03 React/TypeScript, or T04 debugging) are required or planned unless the user explicitly requests them. Normal engineering QA of actual product code remains mandatory; stopping model comparison does not waive software testing.


## 11. Final model-allocation decision

**Decision date:** 2026-11-15  
**Decision:** Adopt the four-model division as the 30-role baseline; stop further comparative model testing.

| Model | Confirmed role |
|---|---|
| GPT-6 Astra | Global architecture, complex reasoning, core Rust, transaction logic and high-risk review |
| GPT-6.1 Sol | Main engineering implementation and routine Rust/React/business services |
| GPT-6.1 Terra | Visual/UI/interaction/design system/accessibility and specialist defect analysis |
| GPT-6 Luna | Documentation, task organization, DevOps assistance and bounded high-frequency support |

The exact role-by-role mapping is maintained in `AGENT_ROSTER.md` V1.0 and is authoritative for initial deployment.

This is a user-approved engineering allocation based on T01/T02 evidence and user preference. It is not a claim that each model has been exhaustively tested across every task category. Do not continue model benchmarking unless the user asks. Continue ordinary software testing, code review, security checks and release validation for all actual product changes.


## 12. Six-model task-routing decision — 2026-11-18

The active agent model pool contains exactly six model IDs:

| Task role | Model | Model ID | Intended use |
|---|---|---|---|
| Architecture | GPT-6.2 Astra | `gpt-6.2-astra` | High-complexity architecture, cross-module decisions, transaction invariants and high-risk review |
| Specialist coding | GPT-6 Astra | `gpt-6-astra` | Strong coding capability; higher overall price, so reserve for high-difficulty/high-value implementation and justified escalation |
| Selective alternative | GPT-6.2 Sol | `gpt-6.2-sol` | Task-level alternative; do not assume it is a stronger coding model or default implementation choice |
| Default coding | GPT-6.1 Sol | `gpt-6.1-sol` | Ordinary Rust/React, services, APIs, DDL, tests and routine debugging; user reports stronger coding results than GPT-6.2 Sol |
| Specialist | GPT-6.1 Terra | `gpt-6.1-terra` | UI, visual reasoning, interaction and accessibility |
| Specialist | GPT-6 Luna | `gpt-6-luna` | Documentation, task organization and bounded DevOps support |

Each Codex custom Agent TOML retains one active `model` value; do not invent an array or multi-model field unsupported by the Codex schema. The scheduler/owner may select one of the six model IDs for a given agent invocation or update its active configuration. Current role TOMLs default to GPT-6.2 Astra for Astra-family architecture roles and GPT-6.1 Sol for Sol-family engineering roles, with Terra/Luna unchanged. GPT-6 Astra and GPT-6.2 Sol remain task-level selectable alternatives; GPT-6 Astra is reserved due to its higher overall price.

Task-based model selection never relaxes task scope, sandbox, permissions, independent QA, CI, PR review or repository-owner merge requirements. Route by task type, observed coding performance, risk and total delivery cost. Escalate complex code to GPT-6 Astra only when expected quality/time gains justify its higher price; use GPT-6.2 Astra for architecture analysis when the blocker is design-level. Do not treat model self-confidence as sufficient evidence.

The historical T01/T02 tables and scores above describe the versions actually tested at the time. They are not benchmark results for GPT-6.2 and must not be relabelled as such. No new comparative benchmark is authorized by this decision.


## 13. User-approved task routing and cost policy — 2026-11-18

| Model | Default task role | Cost/performance handling |
|---|---|---|
| GPT-6.1 Sol | Co-primary coding model A | Carries substantial implementation, testing and debugging work; prefer for task types where the user has observed stronger coding performance |
| GPT-6.2 Sol | Co-primary coding model B | Carries substantial implementation, migration, integration, API, testing and debugging work in parallel; never fallback-only |
| GPT-6 Astra | Specialist high-capability coding model | User reports stronger coding ability than GPT-6.2 Astra but higher overall price; reserve for high-difficulty/high-impact implementation, critical refactors and difficult defects when expected quality/time gain justifies cost |
| GPT-6.2 Astra | Architecture and frontend design owner | System design, cross-module reasoning, requirements decomposition, invariants, high-risk design review and all VSS frontend design |
| GPT-6.1 Terra | Specialist visual model | Remains available for visual reasoning and specialist visual tasks; does not own VSS frontend design |
| GPT-6 Luna | Documentation/DevOps/triage assistant | Continue bounded support routing |

The role configuration defaults are GPT-6.2 Astra for architecture and all frontend design roles (D01, D04, I01, I02, I03). Sol engineering roles are split across both co-primary coding models: GPT-6.1 Sol owns B02, C02, D02, E01, F03, G03, G04, G05; GPT-6.2 Sol owns B03, B04, C04, D03, E02, E03, G02. The GPT-6 Astra override is cost-sensitive and should be exceptional.

Frontend design authority and implementation authority are deliberately separate: GPT-6.2 Astra owns frontend architecture, information architecture, UI/UX, design systems, visual specifications, interaction/accessibility specifications and UX acceptance. GPT-6.1 Sol and GPT-6.2 Sol implement frontend features according to their assigned engineering roles and the approved design specifications. This does not transfer all frontend coding to Astra.

Routing is based on task type, observed quality, risk and total delivery cost—not model version labels. Track per-task model ID, selection reason, risk, input/output usage when available, retries, test results, review findings, elapsed time, human correction effort and acceptance outcome. Evaluate total cost per accepted delivery rather than token price alone. No new comparative benchmark is required by this policy; normal product QA remains mandatory.


## 14. Dual-Sol production allocation — 2026-11-18

The user explicitly requires GPT-6.2 Sol to perform substantial production work. It must not be reduced to an occasional fallback. GPT-6.1 Sol and GPT-6.2 Sol are co-primary coding models. The 15 remaining Sol-family role defaults are split across both models (8/7) after frontend architecture/design roles moved to GPT-6.2 Astra:

- GPT-6.1 Sol: B02 SQL implementation, C02 business services, D02 creative editor, E01 Tauri integration, F03 performance engineering, G03 backend QA, G04 frontend/E2E QA, G05 release acceptance.
- GPT-6.2 Sol: B03 data migrations, B04 data integrity, C04 API/CLI, D03 story structure UI implementation, E02 project filesystem, E03 application integration, G02 database QA.

Both groups contain substantial implementation and engineering work. The split is an initial non-overlapping workload assignment to enable parallel throughput, not a claim that one Sol model is universally better. The scheduler may assign any suitable task to either Sol model when its workspace and file ownership are isolated. The user-observed advantage of GPT-6.1 Sol should be honored for task types where it has been demonstrated, while GPT-6.2 Sol receives sustained workload rather than waiting for GPT-6.1 Sol to fail.

The updated configuration contract test asserts eight GPT-6.1 Sol roles and seven GPT-6.2 Sol roles, and verifies D01/D04/I01/I02/I03 all default to GPT-6.2 Astra, in addition to allowing all six model IDs and preserving role-family reasoning-effort constraints.


## 15. Frontend design ownership — 2026-11-18

The user directs that all Visual Story Studio frontend design work be assigned to GPT-6.2 Astra. This includes:

- D01 frontend architecture: frontend structure, information architecture, component boundaries and overall experience architecture.
- D04 visualization interface: visual design and interaction specifications for graphs, maps and asset presentation.
- I01 design system: visual language, component design and design tokens.
- I02 interaction/accessibility: interaction patterns, keyboard behavior, accessibility design and consistency specifications.
- I03 UX: creative workflow experience design, usability criteria and UX acceptance.

These five roles now default to `gpt-6.2-astra`. GPT-6.1 Terra remains in the six-model pool for other specialist visual tasks but is no longer the owner/default model for VSS frontend design. Frontend feature implementation remains distributed between GPT-6.1 Sol and GPT-6.2 Sol (e.g. D02/D03), according to the dual-Sol coding allocation. The design authority belongs to GPT-6.2 Astra; implementation authority remains with the assigned coding role. All work remains subject to independent QA and the existing PR/CI/owner review rules.


## 15. Frontend design ownership — 2026-11-18

The user directs that all Visual Story Studio frontend design work be assigned to GPT-6.2 Astra. This includes D01 frontend architecture/information architecture, D04 visualization UI design, I01 design systems, I02 interaction/accessibility design, and I03 UX design and acceptance. Their Agent TOMLs now default to `gpt-6.2-astra`.

GPT-6.1 Terra remains in the six-model pool for specialist visual reasoning but no longer owns VSS frontend design. Frontend feature implementation remains with the dual-Sol engineering roles (D02 and D03 among them). GPT-6.2 Astra defines the design/architecture and acceptance specifications; the Sol implementation agents build to those specifications. Keep design decisions, implementation tasks and QA evidence linked, and preserve independent QA, PR/CI and repository-owner review gates.
