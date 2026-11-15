# Single-owner Development and Owner-reviewed Merge Governance

**Repository:** `origami00/Visual_Story_Studio`  
**Approved:** 2026-11-16  
**Authority:** Project owner-approved decision; full record in the AI影视工作室资料空间: https://chatgpt.com/space/page_6af9da7a134c819180d21f22615b0ee5

## Decision
The project uses a single-owner development workflow with Codex-assisted execution. The project owner remains the sole final decision-maker and acceptance authority. Codex can implement, test, conduct internal QA, create/update PRs, inspect CI, and execute a merge after the owner reviews and explicitly authorizes that exact PR revision.

## GitHub policy
- Keep PRs mandatory for all changes entering `main`; never push directly to `main`.
- Set `pull_request.required_approving_review_count` to `0`.
- Keep required CI status checks, including the current `validate-foundation` check.
- Keep existing branch deletion and non-fast-forward protections and all unrelated rules.
- Zero required GitHub approvals does not permit merging without owner review.

## Required workflow
1. Define task ID, scope, allowed paths and acceptance criteria.
2. Implement on a task branch/worktree.
3. Run relevant tests, builds, static/security checks and record actual commands/results.
4. Open/update a PR with design basis, changed paths, tests, risks and rollback.
5. Wait for all required CI checks to pass.
6. The owner personally reviews the exact PR diff and evidence and explicitly authorizes merge.
7. Codex rechecks PR state, exact head SHA, base branch, CI and mergeability, then may execute merge using an allowed method.
8. Codex reads back merge status/SHA and records the result.

## Authorization safeguards
- No explicit owner authorization, no merge.
- Silence, generic “continue”, CI success and Codex internal QA are not authorization.
- Authorization applies only to the reviewed PR head SHA. Any material change requires renewed owner review and authorization.
- Codex must not approve its own PR or represent internal review as owner review.
- If checks fail, the head changes, conflicts exist or state is uncertain, stop and report.

## Quality controls retained
PR, CI, task IDs, worktree/branch isolation, test evidence, database migration safety, secret protection, data isolation, risk/rollback notes and traceable reports remain mandatory. Independent agent QA may continue as supporting evidence, but is not a required GitHub reviewer approval.

## Live rollout status
The active GitHub ruleset `main-governance` (ID `27316392`) was read on 2026-11-16 and still had required approvals set to `1`, with `validate-foundation` required and deletion/non-fast-forward protections active. The available GitHub connection supports ruleset reads but exposes no ruleset-write action. Therefore the live change to `0` remains pending; do not claim it has changed until a ruleset readback confirms it.

## Acceptance
Read back the active ruleset and confirm approval count `0`, `validate-foundation` still required, PR rule still active, and deletion/non-fast-forward protections retained. Then complete at least one owner-reviewed, explicitly authorized Codex merge and verify its merge SHA.
