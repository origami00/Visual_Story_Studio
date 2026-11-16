# Git and Pull Request Workflow

## Branches

- `main`: protected release-quality baseline.
- `develop`: integration branch, created only after its protection and CI policy are agreed.
- `foundation/<slug>`: Foundation work.
- `feature/<task-id>-<slug>`: feature work.
- `fix/<task-id>-<slug>`: defect fixes.
- `chore/<task-id>-<slug>`: engineering maintenance.
- `codex/<task>`: Codex task branches in isolated worktrees.

The initial audit found only `main`. `foundation/bootstrap` was created from that audited commit. Use an independent task worktree and record its base SHA.

## Rules

1. Open a PR for every change to `main`. Never push directly to `main`.
2. Every change must reference a task ID.
3. Keep PRs small and single-purpose.
4. Include scope, design basis, changed paths, test commands/results, risk, rollback, and screenshots where relevant.
5. Verify `validate-foundation` and all other required CI against the current PR head before a merge.
6. Obtain explicit merge authorization from the repository owner for the reviewed PR and full head SHA. Keep independent technical QA, CI results and owner authorization in the evidence record.
7. Database migrations require explicit data-safety review.
8. Do not enable auto-merge until branch protection and CI are verified.
9. Do not create develop or change default branch until the owner approves the branch strategy and the CI checks exist.
10. Use Git Worktree locally for concurrent tasks; do not share one mutable working directory between writers.

## Main ruleset

The approved single-owner policy sets `required_approving_review_count` to `0`. `main-governance` requires a pull request and the GitHub Actions `validate-foundation` check. Deletion and non-fast-forward protection remain active. On 2026-11-16 both the ruleset and the effective `main` rules were read back after the authorized field update. [Governance decision](https://chatgpt.com/space/page_6af9da7a134c819180d21f22615b0ee5) · [Live ruleset](https://github.com/origami00/Visual_Story_Studio/rules/27316392)

## Owner review and merge record

1. Give the owner the PR number and full head SHA, diff, CI and local tests, risk, and rollback path. The owner personally reviews this revision and explicitly authorizes the merge.
2. Before executing an authorized merge, re-read the open PR, target branch, full head SHA, required checks, mergeability and permitted merge method. A changed head or material diff requires fresh review and authorization. Codex must not self-approve or infer authorization from CI, internal QA or a general request to continue.
3. After the merge, re-read the resulting merge SHA and target branch. Record the owner authorization, CI and merge result in the task evidence.

## Initial branch bootstrap

`foundation/bootstrap` is a temporary review branch. It is not a replacement for main and is not automatically promoted to develop.

### 2026-11-15 takeover snapshot

The takeover recorded `main` at `80bf79b`, `foundation/bootstrap` at `9868b68`, and the existing benchmark branches. PR #1 was a draft at that time. The branch API showed `main.protected=false`, the integration received HTTP 403 when requesting protection details, and the ruleset endpoint reported a private-repository plan restriction. FND-007 was recorded as `blocked` in that snapshot.

The takeover opened PR #2 against `foundation/bootstrap` to review its increment separately. [Initial takeover report](reports/2026-11-15-development-report.md)
