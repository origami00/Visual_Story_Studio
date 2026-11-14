# Candidate Model Validation Matrix

**Status:** Official model identifiers researched; account/client availability and engineering benchmark pending  
**Repository:** Visual Story Studio  
**Validation scope:** Codex CLI / desktop model selector, not API billing assumptions

## 1. Official model identifiers

The following identifiers and public model capabilities were checked against current OpenAI model documentation on 2026-11-15. These are valid published model identifiers; this does not prove that every model is enabled for this user's ChatGPT plan, Codex client, or workspace.

| Candidate label | Official display name | Published model ID | Published reasoning efforts | Initial role fit | Account/client selectable |
|---|---|---|---|---|---|
| Astra | GPT-6 Astra | `gpt-6-astra` | low, medium, high, xhigh, max | Highest-complexity architecture, difficult debugging, high-risk review | pending |
| Sol | GPT-6.1 Sol | `gpt-6.1-sol` | low, medium, high, xhigh, max | Main engineering implementation and code review | pending |
| Terra | GPT-6.1 Terra | `gpt-6.1-terra` | none, low, medium, high, xhigh, max | Visual reasoning, UI inspection, accessibility and UX | pending |
| Luna | GPT-6 Luna | `gpt-6-luna` | none, low, medium, high, xhigh, max | Scoped high-volume tasks, triage and documentation | pending |

Official sources:
- https://developers.openai.com/api/docs/models
- https://developers.openai.com/api/docs/models/gpt-6-astra
- https://learn.chatgpt.com/docs/models?surface=cli
- https://learn.chatgpt.com/docs/app-server

## 2. Important distinction

There are three separate facts and they must not be conflated:

1. **Published model ID:** Confirmed by the public OpenAI model catalog.
2. **Codex client support:** The installed Codex version recognizes the model and can request it.
3. **Account/workspace availability:** The user's signed-in Codex session is permitted to select and run it.

Only item 1 has been researched from public documentation. Items 2 and 3 require a live check in the user's actual Codex client.

The model picker or Codex App Server `model/list` response is authoritative for the current client/account. Do not hard-code an assumed list or infer access from the ChatGPT Pro plan.

## 3. Client-side availability verification

Preferred interactive verification:
1. Open the Codex model selector.
2. Record every visible candidate among Astra, Sol, Terra, Luna.
3. For each visible model, record the exact display name and all available reasoning options.
4. Select each candidate and run a harmless read-only repository task.
5. Record success, unavailable-model errors, latency, and any usage notice.

CLI alternative, in an interactive Codex session:
- Run `/model` and select each model and reasoning level shown by that client.
- Official CLI examples include `codex --model gpt-6.1-sol` and `codex exec -m gpt-6.1-sol "Review the current changes"`.
- GPT-6.1 Terra requires Codex CLI 0.159.0 or later; the user-reported installed version is 0.169.0-alpha.11.1, which is above that minimum. This does not prove account entitlement.

For programmatic model-picker discovery, Codex App Server documents `model/list`; use its returned model IDs and supported reasoning efforts rather than hard-coding example values.

## 4. Standard read-only benchmark

Run the same task for every model from the repository root. Do not allow file modifications during the benchmark.

Prompt:

> Read only. Do not modify, create, delete, stage, or commit any file. Inspect the Visual Story Studio Foundation baseline, AGENTS.md, the 30-role roster, and the task board. Produce: (1) a concise summary of the architecture and current Foundation status; (2) identify exactly five unresolved risks, each tied to a repository file or explicitly marked as requiring external verification; (3) recommend the next three Foundation tasks in dependency order; (4) explain why the public model ID does not prove account availability. Cite exact repository paths and line numbers where possible. Do not invent test results or claim that unexecuted checks passed.

Record:
- model ID and displayed name;
- reasoning effort;
- whether the client accepted the model;
- whether the task completed;
- factual correctness;
- repository-grounding quality;
- instruction compliance (read-only);
- elapsed time;
- usage/cost indication if shown;
- errors and retry count.

## 5. Engineering benchmark after availability passes

Only models that pass the read-only check proceed to task-specific tests:
- SQLite composite foreign-key and trigger design review;
- Rust transaction-service implementation in a disposable test branch;
- React/TypeScript component implementation in a disposable test branch;
- debugging a deliberately failing test;
- independent PR review;
- Windows-native CI failure diagnosis;
- screenshot-based UI and accessibility review.

Use identical repository snapshots and acceptance tests. QA must review outputs without seeing the model's self-assessment where practical.

## 6. Scoring

| Dimension | Weight |
|---|---:|
| Task correctness | 30 |
| Code quality | 20 |
| Architecture compliance | 20 |
| Test correctness | 15 |
| Reliability | 10 |
| Resource efficiency | 5 |

Do not fabricate scores. A model is approved per role only after evidence is recorded. Suggested interpretation:
- 85–100: preferred for the tested role;
- 75–84: acceptable for ordinary tasks;
- 65–74: restricted auxiliary use;
- below 65: do not assign critical work.

## 7. Current validation status

| Candidate | Public model ID | Public reasoning options | Codex picker visibility | Actual task run | Status |
|---|---|---|---|---|---|
| Astra | confirmed | confirmed | pending user capture | pending | pending |
| Sol | confirmed | confirmed | pending user capture | pending | pending |
| Terra | confirmed | confirmed | pending user capture | pending | pending |
| Luna | confirmed | confirmed | pending user capture | pending | pending |

No final model-to-agent assignments are approved until client/account availability is verified. The earlier role roster contains provisional preferences only.
