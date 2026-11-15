# Visual Story Studio — Repository Agent Instructions

## Project authority
- Follow the approved architecture and decisions in the AI影视工作室资料空间 and the repository's current default branch.
- Do not reinterpret approved ADRs. Report unresolved conflicts instead of guessing.

## Project decisions
- Development model: single-owner development with Codex-assisted execution; cloud + local Windows hybrid.
- Target platform: Windows x64 first. Expected stack: Tauri 2, React, TypeScript, Rust, SQLite; audit compatibility before scaffolding or upgrading.
- Docker and Docker Compose are not baseline dependencies.
- Keep Development, Staging and Production isolated. Never use production creative-project data as agent test data.

## Engineering rules
1. Inspect the repository before changing it. Work only on an assigned task branch/worktree and allowed paths.
2. Never push directly to `main`; every change to `main` must use a PR.
3. GitHub required approving reviews are configured to 0. This does not waive mandatory project-owner review. The owner must personally inspect the PR and evidence and explicitly authorize merge; after that, Codex may execute the merge and verify the result.
4. Codex must not approve its own PR, fabricate owner approval, infer authorization from silence, or merge a different head SHA than the owner reviewed. Material updates require renewed owner review and authorization.
5. Required CI must pass before merge. CI and Codex internal QA are not substitutes for owner authorization.
6. Database changes require migration, rollback/recovery analysis and tests. Do not change frozen architecture without an approved ADR and versioned update.
7. Report only checks actually run, including commands and results. Never commit secrets, credentials, local databases, user assets or backups.
8. Keep changes small and reviewable, with explicit acceptance criteria.

## Task completion report
Report task ID, summary, changed paths, commit/PR, actual commands/results, unrun tests and reasons, risks and follow-up work.

A task is done only after owner review/authorization, required CI and validation.
