# Single-owner Development and Owner-reviewed Merge Governance

**Repository:** `origami00/Visual_Story_Studio`  
**Approved:** 2026-11-16  
**Authority:** Project owner-approved decision; detailed record in the AI影视工作室资料空间.

## Decision

The project operates as a single-owner development workflow with Codex-assisted execution. The project owner remains the sole final decision-maker and acceptance authority. Codex can implement, test, conduct internal QA, create/update pull requests, inspect CI, and execute a merge after the owner has reviewed and explicitly authorized that exact PR revision.

## GitHub policy

- Keep pull requests mandatory for all changes entering `main`; never push directly to `main`.
- Set `pull_request.required_approving_review_count` to `0`.
- Keep required CI status checks, including the current `validate-foundation` check.
- Keep existing branch deletion and non-fast-forward protections and all other unrelated rules.
- Do not treat zero required GitHub approvals as permission to merge without owner review.

## Required workflow

1. Define task ID, scope, allowed paths and acceptance criteria.
2. Implement on a task branch/worktree.
3. Run relevant tests, builds, static/security checks and record actual commands/results.
4. Open/update a PR with design basis, changed paths, tests, risks and rollback.
5. Wait for all required CI checks to pass.
6. The owner personally reviews the exact PR diff and evidence and explicitly authorizes merge.
7. Codex rechecks PR state, exact head SHA, base branch, CI and mergeability, then may execute the merge using an allowed method.
8. Codex reads back merge status/SHA and records the result.

## Authorization safeguards

- No explicit owner authorization, no merge.
- Silence, generic “continue”, CI success and Codex internal QA are not authorization.
- Authorization applies only to the reviewed PR head SHA. Any material change requires renewed owner review and authorization.
- Codex must not approve its own PR or represent internal review as owner review.
- If checks fail, the head changes, conflicts exist, or state is uncertain, stop and report.

## Quality controls retained

PR, CI, task IDs, worktree/branch isolation, test evidence, database migration safety, secret protection, data isolation, risk/rollback notes and traceable development reports remain mandatory. Independent agent QA may continue as supporting evidence, but is not a required GitHub reviewer approval.

## Rollout status

The project decision is approved. The active GitHub ruleset `main-governance` (ID `27316392`) was read on 2026-11-16 and still had required approvals set to `1`, with `validate-foundation` required and deletion/non-fast-forward protections active. The connected GitHub toolset available for this operation supports ruleset reads but exposes no ruleset-write action; therefore the live ruleset change to `0` remains pending owner-side GitHub settings update. Do not claim the live setting has changed until a readback confirms it.

## Acceptance

Read back the active ruleset and confirm:
- required approving review count is `0`;
- `validate-foundation` remains required;
- PR rule remains active;
- deletion and non-fast-forward protections remain active.

Then complete at least one owner-reviewed, explicitly authorized Codex merge and verify its merge SHA.
