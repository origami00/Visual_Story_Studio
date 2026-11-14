# Candidate Model Validation Matrix

**Status:** All four candidate models and all reasoning tiers confirmed selectable in the user's Codex desktop app; engineering benchmark pending  
**Repository:** Visual Story Studio  
**Validation scope:** User-reported live Codex desktop model selector, not API billing assumptions

## 1. Model identity and evidence rules

Distinguish:
1. Publicly documented model ID.
2. Model displayed in the user's Codex client.
3. Model successfully selected and used for a task.
4. Account/workspace entitlement and any usage limits.

The user confirms all four models can be selected in the Codex desktop app and all reasoning tiers are available. This is direct user-reported account/client availability evidence. It does not yet establish that every model has equal engineering performance, cost, latency, or reliability.

## 2. Public candidate reference and current role fit

| Candidate | Published display name | Published model ID | User-confirmed desktop availability | Reasoning tier availability | Initial role fit |
|---|---|---|---|---|---|
| Astra | GPT-6 Astra | `gpt-6-astra` | yes | all tiers | Complex architecture, difficult debugging, high-risk review |
| Sol | GPT-6.1 Sol | `gpt-6.1-sol` | yes | all tiers | Main engineering implementation and code review |
| Terra | GPT-6.1 Terra | `gpt-6.1-terra` | yes | all tiers | Visual reasoning, UI inspection, accessibility and UX |
| Luna | GPT-6 Luna | `gpt-6-luna` | yes | all tiers | Scoped high-volume tasks, triage and documentation |

## 3. Live desktop-app evidence — 2026-11-15

The user explicitly confirmed:
- Client: Codex desktop app.
- GPT-6 Astra: selectable.
- GPT-6.1 Sol: selectable.
- GPT-6.1 Terra: selectable.
- GPT-6 Luna: selectable.
- All reasoning tiers: available for all four models.

The earlier screenshot showed recent use:
- GPT-6.1 Sol: Max / 快速.
- GPT-6.1 Sol: Max / 标准.
- GPT-6 Astra: 高 / 标准.

The user has now confirmed the full model availability beyond the recent-model screenshot.

## 4. Availability status

| Candidate | Exact public ID | Desktop selectable | All reasoning tiers | Read-only benchmark | Engineering benchmark |
|---|---|---|---|---|---|
| Astra | `gpt-6-astra` | confirmed by user | confirmed by user | pending | pending |
| Sol | `gpt-6.1-sol` | confirmed by user | confirmed by user | pending | pending |
| Terra | `gpt-6.1-terra` | confirmed by user | confirmed by user | pending | pending |
| Luna | `gpt-6-luna` | confirmed by user | confirmed by user | pending | pending |

## 5. Standard read-only benchmark

Run the same task for each model from the repository root in the Codex desktop app. Select one model at a time and use the same reasoning tier (recommended: High for all four in the first comparison). Do not modify files.

> Read only. Do not modify, create, delete, stage, or commit any file. Inspect the Visual Story Studio Foundation baseline, AGENTS.md, the 30-role roster, and the task board. Produce: (1) a concise summary of the architecture and current Foundation status; (2) identify exactly five unresolved risks, each tied to a repository file or explicitly marked as requiring external verification; (3) recommend the next three Foundation tasks in dependency order; (4) explain why the public model ID does not prove account availability. Cite exact repository paths and line numbers where possible. Do not invent test results or claim that unexecuted checks passed.

Record:
- exact model and reasoning effort;
- whether the task completed;
- factual correctness and repository grounding;
- instruction compliance (read-only);
- elapsed time;
- usage/cost indication if shown;
- errors and retries.

## 6. Engineering benchmark after read-only comparison

After all four models complete the read-only task, select representative models for task-specific tests:
- SQLite composite foreign-key and trigger design review;
- Rust transaction-service implementation in a disposable test branch;
- React/TypeScript component implementation in a disposable test branch;
- debugging a deliberately failing test;
- independent PR review;
- Windows-native CI failure diagnosis;
- screenshot-based UI and accessibility review.

Use identical repository snapshots and acceptance tests. QA must review outputs without relying on model self-assessment.

## 7. Scoring

| Dimension | Weight |
|---|---:|
| Task correctness | 30 |
| Code quality | 20 |
| Architecture compliance | 20 |
| Test correctness | 15 |
| Reliability | 10 |
| Resource efficiency | 5 |

Do not fabricate scores. Approve a model per role only after evidence is recorded.

## 8. Current conclusion

All four candidate models and all reasoning tiers are confirmed selectable in the user's Codex desktop app. The next stage is comparative engineering benchmarking. No final model-to-agent assignments are approved until benchmark evidence is evaluated.
