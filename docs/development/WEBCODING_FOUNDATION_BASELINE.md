# Visual Story Studio — WebCoding Foundation 基线

**版本：** 1.0  
**状态：** Foundation 实施基线  
**日期：** 2026-11-15

## 1. 已确认决策

- 云端 + Windows 本地混合研发。
- Codex 为主要 AI 编码执行环境。
- GitHub 为代码、Issue、PR 和 CI 的事实来源。
- 最多 30 个专业岗位，按任务依赖动态启用。
- 四模型初始岗位分工已由用户确认，FND-004 accepted；停止继续模型选型测试。配置发现、实际启动与工程 QA 仍须单独验证。
- 不采用 Docker / Docker Compose 作为开发、测试、构建或发布依赖。
- Windows x64 为首发目标。
- Development / Staging / Production 严格隔离。
- main 的所有工程变更通过 PR，并执行必需 CI。2026-11-15 审计时保护尚未启用。2026-11-16 的 FND-007 验收及所有者复核要求见[Git 工作流](GIT_WORKFLOW.md)和[任务板](FOUNDATION_TASK_BOARD.md)。
- 先完成 Foundation，再推进 P0-02 全局 SQLite 物理实现。

## 2. 混合研发边界

### 云端
- 读取授权仓库和项目规范；
- 代码探索、文档分析、独立实现任务；
- 在云端工作区运行可用测试；
- 创建分支、提交和 PR（按授权）。

### 本地 Windows
- 本地仓库、Git Worktree；
- Rust / Node / pnpm 原生工具链；
- Tauri 桌面构建和运行；
- Windows 文件系统、安装、升级、WebView2 验证；
- 本地集成测试及最终验收。

云端与本地通过 Git 提交、PR 和 CI 交换成果。不得假设云端可直接访问本地文件。

## 3. 无 Docker 政策

- 禁止将 Docker、Docker Compose、容器镜像或容器服务作为核心开发前置条件。
- CI 优先使用 GitHub-hosted Windows Runner 或经批准的原生 Runner。
- SQLite 测试使用独立临时数据库文件。
- 不以取消容器为理由降低测试隔离；通过独立目录、环境变量、临时数据库、测试数据和进程隔离实现。
- 如未来可选第三方服务确有容器需求，必须单独 ADR，不得改变核心 Windows 原生开发路径。

## 4. 建议的工程工具链

最终版本号以兼容性验证结果锁定，不在本基线中臆定：
- Git for Windows
- Rustup / rustc / cargo
- Node.js LTS
- pnpm
- Tauri 2 CLI / 依赖
- Visual Studio C++ Build Tools
- WebView2 Runtime
- VS Code
- SQLite CLI（仅开发辅助）

## 5. Git 工作流

- main：受保护的稳定基线。
- develop：集成分支；是否保留由实际团队规模和发布节奏确认。
- feature/<task-id>-<slug>：功能任务分支。
- fix/<task-id>-<slug>：缺陷修复分支。
- chore/<task-id>-<slug>：工程维护分支。

所有 PR 必须包含任务 ID、变更范围、测试证据、风险和回滚说明。未验证的测试不得勾选通过。

Git Worktree 是本地并行工作区机制，不替代分支、PR 和 CI。一个文件同一时段原则上只有一个写入负责人。

## 6. 智能体执行边界

- 30 个岗位是组织岗位数，不代表必须同时运行 30 个会话。
- 初始单会话并发量暂定 6，需以实际 Codex 客户端支持值验证。
- 每项任务指定唯一主责、独立审查者、允许路径和验收条件。
- 子智能体不能直接合并 main。
- 高风险数据迁移、权限变更、正式发布需要人工批准。
- 模型名称、model ID、推理强度必须从实际可选模型中验证，禁止凭显示名称猜测配置值。

## 7. Foundation 退出条件

1. 仓库协作规范、岗位注册表和公共 Agent 指令已提交并审核。
2. 30 个岗位定义完整，模型候选与实际可用性有记录。
3. 本地 Windows 环境完成审计。
4. 云端 Codex 仓库访问和执行能力完成验证。
5. Git 分支、PR、Worktree 工作流通过演练。
6. 无 Docker 的 CI 能运行实际存在的工程检查。
7. 环境隔离与秘密管理策略通过检查。
8. 多智能体并行试运行通过独立 QA。
9. Foundation 审计与验收报告完成。

Foundation 未通过前，不启动大规模业务模块并行编码。
