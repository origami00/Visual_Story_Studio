# Visual Story Studio 接续入口

2026-11-15 最新任务为 FND-007，由 A01 协调，F01 主责，G01 待审。治理状态为 `blocked`，隔离验证交付为 `review`。

主分支当前未受保护，ruleset 读取受私有仓库套餐限制。所有者按治理方案确认套餐、独立审查账号和单条 main 规则，再授权设置调整。隔离任务分支、草稿与 CI 已实测。FND-010 的两项准备记录在案，待核对 FND-006 的审查及 FND-007 门禁后才派发。[Draft PR #8](https://github.com/origami00/Visual_Story_Studio/pull/8) · [治理方案](docs/development/FND007_GOVERNANCE_PLAN.md) · [试运行准备](docs/development/FND010_PILOT_PLAN.md) · [A–G 开发报告](docs/development/reports/2026-11-15-fnd007-development-report.md)

Windows 隔离层和三环境原生入口已交付。6 项合成集成测试在本机与 GitHub Windows Runner 通过。审查按 PR 当前 head 核对证据。P0-03 接续正式 Tauri 安装包及 Local AppData 路由。FND-007 治理门禁仍由所有者处理。[Draft PR #7](https://github.com/origami00/Visual_Story_Studio/pull/7) · [隔离规范](docs/development/ENVIRONMENT_ISOLATION.md) · [A–G 开发报告](docs/development/reports/2026-11-15-fnd009-development-report.md)

前轮云端单文件演练的 CI 和 Windows 本地复验均对应提交 `689b7931663c51d763e8b22c353e2f1bc24769fb`。[Draft PR #5](https://github.com/origami00/Visual_Story_Studio/pull/5) · [FND-006 开发报告](docs/development/reports/2026-11-15-fnd006-development-report.md)

前轮 FND-003-DEPLOY 的本机岗位配置、验证和独立复核保留在 [Draft PR #4](https://github.com/origami00/Visual_Story_Studio/pull/4) 及[部署状态](docs/development/AGENT_DEPLOYMENT_STATUS.md)。

前轮 FND-005：[验证入口](docs/development/FND005_NATIVE_VALIDATION.md)、[开发报告](docs/development/reports/2026-11-15-fnd005-development-report.md)、[Draft PR #3](https://github.com/origami00/Visual_Story_Studio/pull/3)。默认 Rust debug 和本地 Tauri debug 构建/真实 UI/IPC/正常退出已验证；FND-005 为 review。历史等待原因与慢启动性能仍未知，Release/打包未跑。每个 Rust exec shell 使用 Initialize-VssToolchain.ps1；实际构建产物位于 fnd005-tauri 工作树。

按顺序读取 AGENTS.md、PROJECT_STATUS.md、DEVELOPMENT_TASK_BOARD.md、docs/development/UNIFIED_DEVELOPMENT_ARCHITECTURE_V1.md、docs/development/AGENT_ROSTER.md 和本轮 audits/reports。正式架构依据在统一路线图第 1 节；当前主应用架构仍为 V1.1-Frozen 加已批准 ADR。

## 本轮关键纠偏

1. FND-004 已 accepted；用户再次确认保留四模型分工，不重开 benchmark。
2. main 仍是初始提交，Foundation PR #1 draft 未合并；最新静态 CI 成功不等于桌面构建或多智能体验收。
3. main protected=false，rulesets 有套餐限制。FND-007 blocked；不得自动降低门禁或修改仓库可见性。
4. Windows 已检测到 Rust/MSVC/SDK/WebView2，但当前 Codex 派生 PowerShell PATH 与完整调试链接仍需按实测报告处理。
5. 全局数据库未完成；67 项测试为既有固定基线报告，本轮没有重跑。
6. 会话导出器是 Dashboard 前置辅助工具，未部署 4310 服务，DDP-01..09 未验收。
7. 本轮用户批准 ADR-010：Document 必须属于一个 Work，可独立于骨架；旧 SQL 的 NULL 例外不再适用，详见 docs/development/ADR-010-DOCUMENT-WORK-SCOPE.md。

## 前轮执行顺序 历史记录

- 优先 FND-005 兼容矩阵、调试链接与隔离 Tauri build/launch；不要用 stripped Rust smoke 代替桌面验收。
- FND-003-DEPLOY：读取实际 Codex schema，先核验 A01 配置发现/启动，再逐步补齐；配置写入不等于运行。
- FND-006：真正云端单任务→分支→PR→CI→Windows 复验；当前本地子代理不满足云端验收。
- FND-009：环境身份/路径/DB/日志/资产隔离与拒绝交叉访问测试。
- FND-007 由所有者处理保护能力与审查门禁；之后 FND-010 独立 QA、FND-011 人工验收。
- DDP-00 可继续四份详细设计；Foundation 与版本审计放行后才初始化正式工程。
- 主应用下一实现任务为 MigrationRunner，按现有 14 项契约；不得绕过 Foundation、源码 manifest 或依赖选择。

## 恢复与协作

原仓库 `F:/Visual_Story_Studio` 位于 `foundation/bootstrap`，保留已存在的未跟踪文件。本轮工作树为 `F:/VSS-Worktrees/fnd007-governance`。下一轮重新 fetch，核对 PR 当前 head 和各工作树状态，再使用派发的分支与路径。

未完成项目目标不得自动标记 done。最终报告与 PR 中区分本地测试、内部独立审查、GitHub approval、正式人工验收。高风险迁移、权限变更、正式发布仍需相应批准。
