# Git and Pull Request Workflow

## Branches

- `main`: protected release-quality baseline.
- `develop`: integration branch, created only after its protection and CI policy are agreed.
- `foundation/<slug>`: Foundation work.
- `feature/<task-id>-<slug>`: feature work.
- `fix/<task-id>-<slug>`: defect fixes.
- `chore/<task-id>-<slug>`: engineering maintenance.

Current audit found only `main`. The `foundation/bootstrap` branch was created from the audited main commit.

## Rules

1. Never push directly to `main`; every change must use a pull request.
2. Every change must reference a task ID.
3. Keep PRs small and single-purpose.
4. Include scope, design basis, changed paths, test commands/results, risk, rollback, and screenshots where relevant.
5. Required CI must pass before merge.
6. GitHub required approving review count is `0`. The project owner must nevertheless personally review the PR diff, scope, CI/test evidence, risks and rollback notes, then explicitly authorize merging.
7. Codex may create/update PRs, run checks, and execute the merge only after explicit owner authorization for the exact reviewed PR head SHA. Before merging, recheck PR state, base/head SHA, required CI, mergeability and allowed merge method. After merging, read back the merge result and record its SHA.
8. Codex must not approve its own PR, impersonate the owner, infer authorization from silence or generic continuation, or merge a changed head without renewed owner review and authorization.
9. Database migrations require explicit data-safety review as part of owner review.
10. Do not enable auto-merge until branch protection and CI are verified.
11. Do not create develop or change default branch until the owner approves the branch strategy and the CI checks exist.
12. Use Git Worktree locally for concurrent Codex tasks; do not share one mutable working directory between writers.

## Initial branch bootstrap

`foundation/bootstrap` is a temporary review branch. It is not a replacement for main and is not automatically promoted to develop.

## Governance reference

See [Single-owner development and owner-reviewed merge governance V1.0](SINGLE_OWNER_MERGE_GOVERNANCE.md) and the corresponding approved project decision in the AI影视工作室资料空间.
