# Visual Story Studio

Visual Story Studio：一款面向故事创作者的本地可视化创作工作台。

## Project status

Foundation/G1 has an accepted baseline. The next development priority is the per-round development panel (DDP-07), including the minimum Dashboard infrastructure and evidence integrations it needs. See the [priority plan](docs/development/dashboard/DDP-PRIORITY-PLAN.md). Dashboard design convergence and its independent dependency audit remain prerequisites for implementation.

## Engineering baseline

- Windows x64 first
- Cloud + local hybrid Codex workflow
- GitHub as source control and review center
- Tauri 2 + React + TypeScript + Rust + SQLite (versions to be pinned after compatibility audit)
- Git Worktree for isolated local parallel work
- GitHub Actions on native runners
- No Docker / Docker Compose prerequisite
- Development, Staging, and Production data isolation

## Documentation

- [Windows native toolchain validation](docs/development/FND005_NATIVE_VALIDATION.md)
- [FND-005 execution report](docs/development/reports/2026-11-15-fnd005-development-report.md)

- [Current project status](PROJECT_STATUS.md)
- [Unified development task board](DEVELOPMENT_TASK_BOARD.md)
- [Per-round development panel priority plan](docs/development/dashboard/DDP-PRIORITY-PLAN.md)
- [Project handover](PROJECT_HANDOVER.md)
- [Three-track architecture and implementation roadmap V1.0](docs/development/UNIFIED_DEVELOPMENT_ARCHITECTURE_V1.md)
- [2026-11-15 development report and evidence](docs/development/reports/2026-11-15-development-report.md)

- [Repository audit](docs/development/FOUNDATION_REPOSITORY_AUDIT.md)
- [WebCoding Foundation baseline](docs/development/WEBCODING_FOUNDATION_BASELINE.md)
- [30-role agent roster](docs/development/AGENT_ROSTER.md)
- [Codex Agent deployment](docs/development/CODEX_AGENT_DEPLOYMENT_GUIDE.md)
- [Foundation task board](docs/development/FOUNDATION_TASK_BOARD.md)
- [Model validation matrix](docs/development/MODEL_VALIDATION_MATRIX.md)
- [Windows environment audit](docs/development/WINDOWS_ENVIRONMENT_AUDIT.md)
- [Git workflow](docs/development/GIT_WORKFLOW.md)
- [Environment isolation](docs/development/ENVIRONMENT_ISOLATION.md)

## Current stage

See the [unified task board](DEVELOPMENT_TASK_BOARD.md) and [project handover](PROJECT_HANDOVER.md) for current scheduling. The [Foundation Task Board](docs/development/FOUNDATION_TASK_BOARD.md) retains its evidence history. Do not treat planned or unexecuted checks as passed.
