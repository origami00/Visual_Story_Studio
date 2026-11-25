# Visual Story Studio — Repository Agent Instructions

## Project authority
- Product and logical architecture authority: the AI影视工作室资料空间 documents, especially Global Data Architecture V1.1-Frozen, D01–D10 Entity Dictionary V1.1-Frozen, approved ADRs, and the current P0-02 handoff.
- Code authority: this repository's current default branch and approved pull requests.
- If documents conflict, do not guess. Report the conflict and request an architecture decision.
- Do not reinterpret or reopen user decisions already recorded in approved ADRs.

## Project decisions
- Development model: single-owner development with Codex-assisted execution across cloud and local Windows.
- Repository: origami00/Visual_Story_Studio.
- On 2026-11-25 the owner adopted the eight-field text development panel for each round. Standalone Dashboard development, builds, signing, installers and cross-version validation are retired. The creative application follows its Windows x64 roadmap. [Text development panel](PROJECT_STATUS.md)
- Container policy: Docker and Docker Compose are not required or permitted as baseline development dependencies.
- Target desktop platform: Windows x64 first.
- Expected stack: Tauri 2, React, TypeScript, Rust, SQLite. Do not scaffold or upgrade versions until a compatibility/toolchain audit is recorded.
- Environments: Development, Staging, Production must be isolated by app identity, paths, configuration, databases, logs, and assets.
- Production creative-project data must never be used as agent test data.

## Engineering rules
1. Inspect the existing repository before changing it.
2. Work only on an assigned branch/worktree and within the task's allowed paths.
3. Never push directly to main. Use a pull request.
4. The repository owner personally reviews the PR and its full head SHA, then explicitly authorizes that merge. Codex may execute the authorized merge after the required checks pass. Codex must not self-approve or represent internal QA as owner review. Follow the [Git and pull request workflow](docs/development/GIT_WORKFLOW.md).
5. Do not change frozen logical architecture without an approved ADR and versioned design update.
6. Database changes require migration, rollback/recovery analysis, and tests.
7. Do not claim a build, test, security scan, or runtime check passed unless it was actually executed; include command and result.
8. Do not add Dockerfiles, Compose files, container-based CI, or Docker as a prerequisite.
9. Never commit secrets, tokens, credentials, local databases, user assets, backups, or environment-specific files.
10. Prefer small, reviewable changes with explicit acceptance criteria.

## Task completion report
Every task must report:
- Task ID and assigned role
- Summary of changes
- Changed paths
- Commit/PR reference
- Commands actually run and their results
- Tests not run and why
- Risks, blockers, and follow-up work

## Status vocabulary
Use only: proposed, ready, in_progress, blocked, review, validation, accepted, done, deferred.
A task is done only after independent review and required validation.
