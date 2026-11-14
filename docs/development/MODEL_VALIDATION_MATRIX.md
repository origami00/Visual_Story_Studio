# Candidate Model Validation Matrix

**Status:** Pending real client verification  
**Important:** Display labels such as Astra, Sol, Terra, Luna are not assumed to be valid API/Codex model IDs.

## Verification procedure

For each candidate:
1. Record the exact model identifier shown by the authenticated Codex client or supported configuration.
2. Verify whether it is selectable in the intended cloud and local execution modes.
3. Record supported reasoning-effort values from the actual client/schema.
4. Run the same representative engineering benchmark.
5. Record completion, test correctness, latency, tool-call reliability, rework, and resource consumption.
6. Approve, restrict, or reject the model for each role.

## Matrix

| Candidate label | Exact model ID | Cloud selectable | Local selectable | Reasoning options | Benchmark score | Cost/usage observation | Status |
|---|---|---|---|---|---|---|---|
| Astra | TBD | TBD | TBD | TBD | TBD | TBD | pending |
| Sol | TBD | TBD | TBD | TBD | TBD | TBD | pending |
| Terra | TBD | TBD | TBD | TBD | TBD | TBD | pending |
| Luna | TBD | TBD | TBD | TBD | TBD | TBD | pending |

## Benchmark tasks

- Architecture interpretation against V1.1-Frozen and approved ADRs.
- SQLite composite foreign-key and trigger design review.
- Rust transaction-service implementation.
- React/TypeScript component implementation.
- Debugging a deliberately failing test.
- Independent PR review.
- Test-case generation and execution.
- Cross-module dependency analysis.
- UI screenshot and accessibility review.

## Scoring

| Dimension | Weight |
|---|---:|
| Task correctness | 30 |
| Code quality | 20 |
| Architecture compliance | 20 |
| Test correctness | 15 |
| Reliability | 10 |
| Resource efficiency | 5 |

A score is meaningful only when based on the same task, same repository snapshot, same acceptance criteria, and recorded tool environment. Do not fabricate scores. Model assignment remains provisional until evidence exists.
