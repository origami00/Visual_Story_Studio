# Visual Story Studio 统一开发任务板

日期 2026-11-15；协调 A01；状态 review。原 Foundation 状态保留在 docs/development/FOUNDATION_TASK_BOARD.md；本表汇总三条主线，验收依据见统一路线图。

每个任务唯一 owner；reviewer 与开发者分离。下表允许路径仅为派发上限，实际执行前须在独立 worktree 明确具体文件。proposed/blocked 的任务不得据此直接启动实现。

| ID | 主线 | Owner | Reviewer | 状态 | 依赖 | 允许路径与验收 |
|---|---|---|---|---|---|---|
| INT-001 | A/B/C | A01 | G01 | review | 正式来源、本轮 Git 快照 | 根状态/交接/任务文档，docs/development；三线来源、状态与依赖一致 |
| INT-001-SRC | A | A02 | G01 | review | 指定正式页面 | docs/development/audits/2026-11-15-source-audit.md；完整读取与版本裁决 |
| INT-002 | B/C | F01 | G01 | review | Dashboard 设计 | scripts/development、tests/development、SESSION_EVIDENCE.md；真实 Git、合成测试、无自动验收 |
| FND-001 | C | A02 | G01 | accepted | — | 保留既有审计 |
| FND-002 | C | A01 | G01 | review | FND-001 | AGENTS.md；独立审查 |
| FND-003 | C | A01 | G01 | review | FND-002 | AGENT_ROSTER.md；30 ID/9部门 |
| FND-003-DEPLOY | C | A01 | G01 | review | FND-003 岗位表、FND-004 已批准分工 | `.codex/config.toml`、`.codex/agents/vss_*.toml`、部署/派发/证据文档、静态/发现/只读验证与 Foundation CI；30 份配置解析/发现、A01 和代表岗位启动及 G01 独立审查。见 [部署状态](docs/development/AGENT_DEPLOYMENT_STATUS.md)、[PR #4](https://github.com/origami00/Visual_Story_Studio/pull/4) |
| FND-004 | C | A01 | G01 | accepted | 用户再次确认 | 已结束模型选型，不追加 benchmark |
| FND-005 | C | E03 | F03 | review | FND-001 | 默认 debug/PDB、PATH、版本审计、本地 Tauri debug UI/IPC/正常退出、Windows CI 已验证；Release/打包未验收 |
| FND-005-R1 | C | E03 | G01 | validation | FND-005 | audits/2026-11-15-windows-revalidation.md、scripts/audit-windows-toolchain.ps1；真实命令证据 |
| FND-005-PATH | C | E03 | G01 | review | FND-005-R1 | scripts/toolchain/Initialize-VssToolchain.ps1、tests/toolchain/test-toolchain-path.ps1；PS5.1/7、新子进程、幂等验证 |
| FND-005-LINK | C | E03 | G01 | review | FND-005-R1 | scripts/toolchain/Test-RustDebugLink.ps1、对应 audit；默认 dev/PDB/程序标记和有界诊断 |
| FND-005-DEPS | C | E01 | G01 | review | FND-005-R1 | dependency audit、toolchain-spike-versions.json；官方约束和实际锁定版本 |
| FND-005-SQLITE | C | B03 | G01 | review | FND-005-DEPS、FND-005-LINK | spikes/sqlite-backup、对应 audit；合成 WAL/JSON/备份恢复与完整性 |
| FND-005-TAURI | C | E01 | G01 | review | FND-005-PATH、FND-005-LINK、FND-005-DEPS | spikes/tauri-windows、Invoke-TauriSpike.ps1、对应 audit；native debug、UI/IPC/正常退出 |
| FND-006 | C | A01 | A02 | review | FND-001、具备写权限的非作者 | [PR #5](https://github.com/origami00/Visual_Story_Studio/pull/5) 与 [PR #6](https://github.com/origami00/Visual_Story_Studio/pull/6) 当前 head 和 CI 一致。已请求具备写权限的 `zatequfar271-eng` 正式审查，等待提交结果。[本轮审查报告](docs/development/reports/2026-11-15-fnd006-007-review-followup.md) |
| FND-007 | C | F01 | G01 | validation | FND-001、合格独立批准 | [G01 独立复核](docs/development/reviews/2026-11-15-fnd007-g01-review.md)已核对 Active 规则、必过 CI 和 PR #1 缺批准时的阻断。已请求 `zatequfar271-eng` 审查。待取得独立批准后在同一 head 核对审批与 CI。 |
| FND-008 | C | F01 | G05 | accepted | FND-002/003 | Foundation 静态 CI；新增代码检查另行验收 |
| FND-009 | A/C | F02 | G01 | review | FND-005 的设计输入 | 三个 Windows 应用身份和配置、SQLite、日志、资产的环境绑定已实现。6 项合成集成测试通过，48 次跨环境请求全部拒绝。[隔离规范](docs/development/ENVIRONMENT_ISOLATION.md) · [Draft PR #7](https://github.com/origami00/Visual_Story_Studio/pull/7) |
| FND-010 | C | A01 | G05 | blocked | FND-004/008 accepted，FND-006 等待 GitHub 独立审查，FND-007 为 validation | 两份任务包及候选基线已核对，待放行后以同一确认 SHA 启动 H01/F01。正式验收使用实际并行时长、独立 PR/CI、QA 和失败接管。[试运行准备](docs/development/FND010_PILOT_PLAN.md) |
| FND-011 | A/B/C | A01 | G05 | blocked | FND-001..010 | 验收报告；独立审查 + 用户批准 |
| P0-01 | A | A02 | G01 | accepted | 已冻结 | 不修改冻结规范 |
| P0-02 | A | B01 | G02 | in_progress | FND-011、工具链/manifest | 数据库候选在资料空间，仓库正式实现尚待 |
| P0-02-RUNNER | A | B03 | G02 | blocked | FND-011、兼容矩阵、迁移源码/manifest | 路径待正式 scaffold 分配；14项契约与恢复 |
| P0-02-COMMAND | A | C03 | G03 | blocked | P0-02-RUNNER | 路径待分配；JCS/hash replay/mismatch/事务 |
| P0-02-INTERFACES | A | C04 | G03 | blocked | P0-02-COMMAND | Tauri/CLI 统一服务与授权 |
| P0-02-RECOVERY | A | B03 | G02 | blocked | P0-02-RUNNER | 合成旧版夹具先行；真实项目副本须另行授权 |
| P0-02-GLOBAL | A | B02 | G02 | blocked | FND-011、物理模型审查 | D04–D09 全量 DDL、迁移、ER、跨域测试 |
| P0-03 | A | E02 | G01 | proposed | 原路线图 | docs 专项设计；项目包与数据安全，实施路径另行派发 |
| P0-04 | A | F01 | G05 | proposed | 原路线图 | docs 专项设计；工程持续交付，实施路径另行派发 |
| P0-05 | A | C04 | G03 | proposed | 原路线图 | docs 专项设计；API与CLI契约，实施路径另行派发 |
| P0-06 | A | I01 | I03 | in_progress | 资料空间统一路线图与 UI 增量规范 | [UI 架构增量接入规范 V0.2](https://chatgpt.com/space/page_c44d65c8307881919e38c62c90541459)；设计审查待完成，正式实施路径另行派发 |
| P0-07 | A | G05 | G01 | proposed | 原路线图 | docs 专项设计；测试与质量体系，实施路径另行派发 |
| P0-08 | A | A03 | A01 | proposed | 原路线图 | docs 专项设计；V0.1范围冻结，实施路径另行派发 |
| DDP-00 | B | A02 | G01 | proposed | 设计 V1.0 | 四份详细设计/兼容审计；正式路径在 DDP-00 收敛后派发 |
| DDP-01 | B | B02 | G02 | proposed | DDP-00、FND-011 | SQLite/状态/迁移；正式路径在 DDP-00 收敛后派发 |
| DDP-02 | B | C02 | G03 | proposed | DDP-01 | Axum/启动/权限；正式路径在 DDP-00 收敛后派发 |
| DDP-03 | B | C03 | G03 | proposed | DDP-02 | 事件/SSE/恢复；正式路径在 DDP-00 收敛后派发 |
| DDP-04 | B | D01 | G04 | proposed | DDP-03 | 前端真实数据；正式路径在 DDP-00 收敛后派发 |
| DDP-05 | B | E03 | G03 | proposed | DDP-04 | 本地采集；正式路径在 DDP-00 收敛后派发 |
| DDP-06 | B | F01 | G01 | proposed | DDP-05 | GitHub/CI；正式路径在 DDP-00 收敛后派发 |
| DDP-07 | B | C02 | G03 | proposed | DDP-06 | Session/Report；正式路径在 DDP-00 收敛后派发 |
| DDP-08 | B | A01 | G05 | proposed | DDP-07、FND-010 | 多Agent监控；正式路径在 DDP-00 收敛后派发 |
| DDP-09 | B | G05 | G01 | proposed | DDP-08 | 质量/人工验收；正式路径在 DDP-00 收敛后派发 |

P1-01..08 按原路线图保留 proposed；高级 P2 为 deferred。没有冻结版本、允许路径或验收条件的实现任务不得进入 ready。任务状态不从 Agent 自述自动提升。最新执行结果见本轮 DevelopmentReport。

FND-005 后续证据见 docs/development/reports/2026-11-15-fnd005-development-report.md；子任务 PATH/LINK/DEPS/SQLITE/TAURI 均提交 review，独立 G01 复核与 PR #3 交接。FND-005-R1 保留为前轮历史记录，FND-011 不因此解除。
