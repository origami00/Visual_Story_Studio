# Candidate Model Validation Matrix

**Status:** Partial live model-picker evidence received; full availability and engineering benchmark pending  
**Repository:** Visual Story Studio  
**Validation scope:** User's Codex desktop model selector, not API billing assumptions

## 1. Model identity and evidence rules

Distinguish:
1. Publicly documented model ID.
2. Model displayed in the user's Codex client.
3. Model successfully selected and used for a task.
4. Account/workspace entitlement and any usage limits.

A screenshot of the "recently used models" section proves only that the listed entries appeared there. It does not prove the complete model catalog or all reasoning/speed options.

## 2. Public candidate reference

| Candidate | Published display name | Published model ID | Initial role fit |
|---|---|---|---|
| Astra | GPT-6 Astra | `gpt-6-astra` | Complex architecture, difficult debugging, high-risk review |
| Sol | GPT-6.1 Sol | `gpt-6.1-sol` | Main engineering implementation and code review |
| Terra | GPT-6.1 Terra | `gpt-6.1-terra` | Visual reasoning, UI inspection, accessibility and UX |
| Luna | GPT-6 Luna | `gpt-6-luna` | Scoped high-volume tasks, triage and documentation |

Public identifiers are reference candidates, not proof of current Codex account access. Use the actual model selector or Codex App Server `model/list` response as the source of truth for exact client-supported IDs and reasoning options.

## 3. Live screenshot evidence — 2026-11-15

The user supplied a screenshot headed **“最近使用的模型”**. The screenshot visibly contains three recent entries:

| Visible entry | Displayed model | Displayed reasoning label | Displayed mode label | Evidence status |
|---|---|---|---|---|
| 1 | GPT-6.1 Sol | Max | 快速 | visible in recent-model list |
| 2 | GPT-6.1 Sol | Max | 标准 | visible in recent-model list |
| 3 | GPT-6 Astra | 高 | 标准 | visible in recent-model list |

Interpretation:
- Sol is visibly present in the user's recent-model list with Max reasoning under both 快速 and 标准 modes.
- Astra is visibly present in the user's recent-model list with 高 reasoning under 标准 mode.
- The screenshot is the recent-models subsection, not necessarily the complete model catalog.
- Terra and Luna are not visible in this screenshot. Their absence here does **not** prove they are unavailable.
- The screenshot does not by itself prove that each entry can be freshly selected now or that a repository task succeeds.
- Do not assume that 快速 / 标准 are reasoning-effort values; record them as a separate displayed mode dimension.

## 4. Current live verification matrix

| Candidate | Appears in supplied recent list | Displayed settings observed | Fresh selection tested | Read-only task tested | Status |
|---|---|---|---|---|---|
| Astra | yes | 高 / 标准 | pending | pending | recent-use evidence only |
| Sol | yes | Max / 快速; Max / 标准 | pending | pending | recent-use evidence only |
| Terra | not shown | unknown | pending | pending | unverified; absence is inconclusive |
| Luna | not shown | unknown | pending | pending | unverified; absence is inconclusive |

## 5. Next client-side verification

1. Open the full model selector, not only the recent-models subsection.
2. Search or browse for Astra, Sol, Terra and Luna.
3. Record each model's exact displayed name, available reasoning choices, and any separate speed/mode selector.
4. Select each available model explicitly.
5. Run the same harmless read-only repository benchmark below.
6. Record success or the exact error. Do not infer availability from a model's public documentation or recent-use history.

## 6. Standard read-only benchmark

Run the same task for each selectable model from the repository root. Do not modify files.

> Read only. Do not modify, create, delete, stage, or commit any file. Inspect the Visual Story Studio Foundation baseline, AGENTS.md, the 30-role roster, and the task board. Produce: (1) a concise summary of the architecture and current Foundation status; (2) identify exactly five unresolved risks, each tied to a repository file or explicitly marked as requiring external verification; (3) recommend the next three Foundation tasks in dependency order; (4) explain why the public model ID does not prove account availability. Cite exact repository paths and line numbers where possible. Do not invent test results or claim that unexecuted checks passed.

Record:
- exact displayed model name and model ID, if shown;
- reasoning effort;
- separate speed/mode setting, if present;
- whether fresh selection succeeded;
- whether the task completed;
- factual correctness and repository grounding;
- instruction compliance (read-only);
- elapsed time and usage indication;
- errors and retries.

## 7. Engineering benchmark after availability passes

Only models that pass the read-only check proceed to task-specific tests:
- SQLite composite foreign-key and trigger design review;
- Rust transaction-service implementation in a disposable test branch;
- React/TypeScript component implementation in a disposable test branch;
- debugging a deliberately failing test;
- independent PR review;
- Windows-native CI failure diagnosis;
- screenshot-based UI and accessibility review.

Use identical repository snapshots and acceptance tests. QA must review outputs without relying on model self-assessment.

## 8. Scoring

| Dimension | Weight |
|---|---:|
| Task correctness | 30 |
| Code quality | 20 |
| Architecture compliance | 20 |
| Test correctness | 15 |
| Reliability | 10 |
| Resource efficiency | 5 |

Do not fabricate scores. Approve a model per role only after evidence is recorded.

## 9. Current conclusion

The supplied screenshot confirms recent use of GPT-6.1 Sol and GPT-6 Astra with the settings listed above. It does not yet establish complete catalog availability, Terra/Luna access, fresh-selection success, or engineering performance. No final model-to-agent assignments are approved yet.
