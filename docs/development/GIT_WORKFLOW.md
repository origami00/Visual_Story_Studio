# Git and Pull Request Workflow

## Branches

- `main`: default release baseline. The project requires protection and the live verification is recorded below.
- `develop`: integration branch, created only after its protection and CI policy are agreed.
- `foundation/<slug>`: Foundation work.
- `feature/<task-id>-<slug>`: feature work.
- `fix/<task-id>-<slug>`: defect fixes.
- `chore/<task-id>-<slug>`: engineering maintenance.

The 2026-11-15 FND-007 audit verified `main` at `80bf79b` with `protected=false` and status-check enforcement off. Foundation PR #1 remains draft and unmerged. FND-007 stays blocked pending effective protection and independent review. The proposed `main` rule requires a PR, one independent approval, and the GitHub Actions check `validate-foundation`. The audit records connector permissions and plan eligibility separately. [Governance audit and proposed settings](FND007_GOVERNANCE_PLAN.md)

Current task branches may use `codex/<task>` in isolated worktrees. For stacked PRs, review the actual base and head and validate the changes against that base. The proposed main rule applies to pull requests targeting main. [Pilot preparation](FND010_PILOT_PLAN.md)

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
