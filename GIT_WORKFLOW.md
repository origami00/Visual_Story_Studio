# Git and Pull Request Workflow

## Branches
- `main`: protected release-quality baseline.
- `feature/<task-id>-<slug>`, `fix/<task-id>-<slug>`, `chore/<task-id>-<slug>`: task branches.

## Rules
1. Never push directly to `main`; every change uses a PR.
2. Every change references a task ID. Keep PRs small and single-purpose.
3. Include scope, design basis, changed paths, actual test commands/results, risks and rollback notes.
4. Required CI must pass before merge.
5. GitHub required approving review count is `0`. The project owner must nevertheless personally review the exact PR diff, scope, CI/test evidence, risks and rollback notes, then explicitly authorize merging.
6. Codex may create/update PRs, run checks and execute merge only after explicit owner authorization for the exact reviewed PR head SHA. Before merging, recheck PR state, base/head SHA, required CI, mergeability and allowed merge method. After merging, read back and record the merge SHA.
7. Codex must not approve its own PR, impersonate the owner, infer authorization from silence or generic continuation, or merge a changed head without renewed owner review and authorization.
8. Database migrations require explicit data-safety review as part of owner review.
9. Do not enable auto-merge until branch protection and CI are verified.
10. Use separate Git worktrees for concurrent Codex tasks; do not share one mutable working directory between writers.

See `SINGLE_OWNER_MERGE_GOVERNANCE.md` for the complete governance decision.
