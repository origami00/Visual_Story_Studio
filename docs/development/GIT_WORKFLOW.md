# Git and Pull Request Workflow

## Branches

- `main`: protected release-quality baseline.
- `develop`: integration branch, created only after its protection and CI policy are agreed.
- `foundation/<slug>`: Foundation work.
- `feature/<task-id>-<slug>`: feature work.
- `fix/<task-id>-<slug>`: defect fixes.
- `chore/<task-id>-<slug>`: engineering maintenance.

The initial audit found only `main`; this is historical. The 2026-11-15 takeover verified `main` at `80bf79b`, `foundation/bootstrap` at `9868b68`, and the existing benchmark branches. Foundation PR #1 remains draft and unmerged. Current `main.protected=false`; the branch protection details API returned integration 403 and rulesets returned a private-repository plan restriction. FND-007 is blocked until enforceable governance and independent review are verified.

Current task branches may use the Codex `codex/<task>` prefix in isolated worktrees. The takeover uses a stacked PR targeting `foundation/bootstrap` so its changes are independently reviewable; this does not merge or approve the Foundation baseline.

## Rules

1. Never push directly to main.
2. Every change must reference a task ID.
3. Keep PRs small and single-purpose.
4. Include scope, design basis, changed paths, test commands/results, risk, rollback, and screenshots where relevant.
5. Required CI must pass before merge.
6. Independent review is required; authors cannot approve their own work.
7. Database migrations require explicit data-safety review.
8. Do not enable auto-merge until branch protection and CI are verified.
9. Do not create develop or change default branch until the owner approves the branch strategy and the CI checks exist.
10. Use Git Worktree locally for concurrent tasks; do not share one mutable working directory between writers.

## Initial branch bootstrap

`foundation/bootstrap` is a temporary review branch. It is not a replacement for main and is not automatically promoted to develop.
