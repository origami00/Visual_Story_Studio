# Visual Story Studio 统一开发任务板

日期 2026-11-16，协调 A01，状态 review。原 Foundation 状态保留在 docs/development/FOUNDATION_TASK_BOARD.md；本表汇总三条主线，验收依据见统一路线图。

每个任务指定唯一 owner。技术审查由指定岗位复核，PR 合并须由所有者复核并明确授权。下表允许路径仅为派发上限，实际执行前须在独立 worktree 明确具体文件。proposed/blocked 的任务不得据此直接启动实现。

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
| FND-006 | C | A01 | A02 | review | FND-001 | 云端与同 SHA Windows 证据已恢复，待所有者复核。见[本轮报告](docs/development/reports/2026-11-16-takeover-fnd006.md) |
| FND-007 | C | F01 | G01 | accepted | 所有者复核、同 head CI、实合并回读 | [PR #17](https://github.com/origami00/Visual_Story_Studio/pull/17) 已按授权合入 `main` 的 `8d5ef95`，规则保护回读与 [Windows CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43797907109/job/133070844380) 均通过 |
| FND-008 | C | F01 | G05 | accepted | FND-002/003 | Foundation 静态 CI；新增代码检查另行验收 |
| FND-009 | A/C | F02 | G01 | review | FND-005 的设计输入 | 原生 CI 与合成隔离证据见 [Draft PR #7](https://github.com/origami00/Visual_Story_Studio/pull/7)，正式复核待接续 |
| FND-010 | C | A01 | G05 | blocked | FND-004/006/007/008 | FND-007 已验收，仍待 FND-006 复核与接续。其余条件齐备后核验两条独立 worktree/PR、实际并行、CI、G05 QA 与失败恢复 |
| FND-011 | A/B/C | A01 | G05 | blocked | FND-001..010 | 验收报告；独立审查 + 用户批准 |
| P0-01 | A | A02 | G01 | accepted | 已冻结 | 不修改冻结规范 |
| P0-02 | A | B01 | G02 | in_progress | FND-011、依赖兼容、来源与 manifest | 定向复查仍未取得原始 SQL、测试或 manifest。先核对文件来源和 SHA-256，历史 67/67 待按原件复现 |
| P0-02-RUNNER | A | B03 | G02 | blocked | FND-011、兼容矩阵、迁移源码/manifest | 路径待正式 scaffold 分配；14项契约与恢复 |
| P0-02-COMMAND | A | C03 | G03 | blocked | P0-02-RUNNER | 路径待分配；JCS/hash replay/mismatch/事务 |
| P0-02-INTERFACES | A | C04 | G03 | blocked | P0-02-COMMAND | Tauri/CLI 统一服务与授权 |
| P0-02-RECOVERY | A | B03 | G02 | blocked | P0-02-RUNNER | 合成旧版夹具先行；真实项目副本须另行授权 |
| P0-02-GLOBAL | A | B02 | G02 | blocked | FND-011、物理模型审查 | D04–D09 全量 DDL、迁移、ER、跨域测试 |
| P0-03 | A | E02 | G01 | proposed | 原路线图 | docs 专项设计；项目包与数据安全，实施路径另行派发 |
| P0-04 | A | F01 | G05 | proposed | 原路线图 | docs 专项设计；工程持续交付，实施路径另行派发 |
| P0-05 | A | C04 | G03 | proposed | 原路线图 | docs 专项设计；API与CLI契约，实施路径另行派发 |
| P0-06 | A | I01 | I03 | in_progress | [UI 架构增量 V0.2](https://chatgpt.com/space/page_c44d65c8307881919e38c62c90541459) | 设计与审查；实现关联 P1-08；首发承诺依 P0-08 |
| P0-07 | A | G05 | G01 | proposed | 原路线图 | docs 专项设计；测试与质量体系，实施路径另行派发 |
| P0-08 | A | A03 | A01 | proposed | 原路线图 | docs 专项设计；V0.1范围冻结，实施路径另行派发 |
| DDP-00 | B | A02 | G01 | review | 设计 V1.0、来源审计 | [详细设计](docs/development/dashboard/DDP-00-ARCHITECTURE.md) 覆盖数据、事件、API/SSE、权限、UI 与验收。审查后供 DDP-01 作为输入 |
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
