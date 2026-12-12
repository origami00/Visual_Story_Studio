# Visual Story Studio

vss 是一款供故事创作者在本地写作、组织剧情与管理创作资料的可视化工作台。

**[打开 vss 开发主计划](https://chatgpt.com/space/page_2b9805ca98f0819186836478b6a64855)**　AI影视工作室资料空间是当前排期和进度的唯一入口。接手开发请看[仓库接手说明](PROJECT_HANDOVER.md)。

## 工程入口

- 变更范围与审查遵循 [AGENTS.md](AGENTS.md) 和 [Git 工作流](docs/development/GIT_WORKFLOW.md)。使用独立工作树，变更通过 PR 进入主干。
- Windows x64 优先，技术方向为 Tauri 2、React、TypeScript、Rust 与 SQLite。版本以相应项目的锁文件和兼容性审计为准。基础开发环境不使用 Docker 或 Compose。
- [开发、预发布与生产环境隔离](docs/development/ENVIRONMENT_ISOLATION.md)。开发与测试使用合成资料。
- [架构决策索引](docs/development/ARCHITECTURE_DECISION_INDEX.md) · [项目存储与迁移](crates/migration-runner/README.md) · [原生命令契约](docs/development/P0-05-NATIVE-COMMAND-CONTRACT.md)

## 按需查证

[工程基础验收](docs/development/FND011_ACCEPTANCE_PACKAGE.md) · [Windows 工具链](docs/development/FND005_NATIVE_VALIDATION.md) · [岗位表](docs/development/AGENT_ROSTER.md) · [任务交接协议](docs/development/AGENT_TASK_PROTOCOL.md) · [历史报告](docs/development/reports/) · [专项审计](docs/development/audits/)

历史材料说明当时的范围和证据，不作为当前任务队列。
