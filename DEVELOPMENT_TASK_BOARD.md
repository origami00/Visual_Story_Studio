# Visual Story Studio 统一开发任务板

## 当前派发 · 2026-11-25

从[文字开发面板](PROJECT_STATUS.md)读取本轮固定提交、工作区和 PR/CI 证据。P0-02-COMMAND-RECOVERY 已在受信合成宿主验证内联 `document.rename` 的包捕获、离线恢复与独立激活。主线 B 采用文字交付，实装部分退出派发。

## 任务与验收记录

G1 放行由 A01 于 2026-11-16 登记，批准与验证见[当轮 A–G 报告](docs/development/reports/2026-11-16-g1-acceptance-development-report.md)与[正式路线图](https://chatgpt.com/space/page_e81e6792fd7481918b6094ee6a321d4d)。

FND-005 已按验收包所列 Windows x64 Foundation 范围验收。11 月 15 日的本地 debug/UI/IPC 证据见[原生验证入口](docs/development/FND005_NATIVE_VALIDATION.md)。本轮主干整合见 [PR #3](https://github.com/origami00/Visual_Story_Studio/pull/3) 和 [A–G DevelopmentReport](docs/development/reports/2026-11-16-pr3-main-integration.md)。

每个任务指定唯一主责，独立技术复核由指定岗位执行。仓库所有者复核指定 PR/head 并明确授权后才能合入 main。下表允许路径仅为派发上限，实际执行前须在独立 worktree 明确具体文件。proposed/blocked 的任务不得据此直接启动实现。

| ID | 主线 | Owner | Reviewer | 状态 | 依赖 | 允许路径与验收 |
|---|---|---|---|---|---|---|
| INT-001 | A/B/C | A01 | G01 | review | 正式来源、主干治理与仓库快照 | 保留三线架构与已批准 ADR，按新 `main` 复核 [PR #2](https://github.com/origami00/Visual_Story_Studio/pull/2) 及[本轮报告](docs/development/reports/2026-11-16-pr2-main-integration.md) |
| INT-001-SRC | A | A02 | G01 | review | 指定正式页面 | docs/development/audits/2026-11-15-source-audit.md；完整读取与版本裁决 |
| INT-002 | B/C | F01 | G01 | review | Dashboard 设计、PR #2 当前 head CI | Git 证据导出与合成测试沿用原交付。详见[本轮报告](docs/development/reports/2026-11-16-pr2-main-integration.md) |
| FND-001 | C | A02 | G01 | accepted | — | 保留既有审计 |
| FND-002 | C | A01 | G01 | accepted | FND-001 | AGENTS.md；独立审查 |
| FND-003 | C | A01 | G01 | accepted | FND-002 | AGENT_ROSTER.md；30 ID/9部门 |
| FND-003-DEPLOY | C | A01 | G01 | accepted | FND-003 岗位表、FND-004 已批准分工与已合入的上游 PR #3 | `.codex/config.toml`、`.codex/agents/vss_*.toml`、派发及部署文档、岗位配置和 Foundation CI。11 月 15 日的 30 岗位发现与代表会话见 [部署状态](docs/development/AGENT_DEPLOYMENT_STATUS.md)。本轮证据见 [PR #4](https://github.com/origami00/Visual_Story_Studio/pull/4) 与 [A–G DevelopmentReport](docs/development/reports/2026-11-16-pr4-main-integration.md) |
| FND-004 | C | A01 | G01 | accepted | 用户再次确认 | 已结束模型选型，不追加 benchmark |
| FND-005 | C | E03 | F03 | accepted | FND-001 | 默认 debug/PDB、PATH、版本审计、本地 Tauri debug UI/IPC/正常退出、Windows CI 已验证；Release/打包未验收 |
| FND-005-R1 | C | E03 | G01 | validation | FND-005 | audits/2026-11-15-windows-revalidation.md、scripts/audit-windows-toolchain.ps1；真实命令证据 |
| FND-005-PATH | C | E03 | G01 | review | FND-005-R1 | scripts/toolchain/Initialize-VssToolchain.ps1、tests/toolchain/test-toolchain-path.ps1；PS5.1/7、新子进程、幂等验证 |
| FND-005-LINK | C | E03 | G01 | review | FND-005-R1 | scripts/toolchain/Test-RustDebugLink.ps1、对应 audit；默认 dev/PDB/程序标记和有界诊断 |
| FND-005-DEPS | C | E01 | G01 | review | FND-005-R1 | dependency audit、toolchain-spike-versions.json；官方约束和实际锁定版本 |
| FND-005-SQLITE | C | B03 | G01 | review | FND-005-DEPS、FND-005-LINK | spikes/sqlite-backup、对应 audit；合成 WAL/JSON/备份恢复与完整性 |
| FND-005-TAURI | C | E01 | G01 | review | FND-005-PATH、FND-005-LINK、FND-005-DEPS | spikes/tauri-windows、Invoke-TauriSpike.ps1、对应 audit；native debug、UI/IPC/正常退出 |
| FND-006 | C | A01 | A02 | accepted | FND-001、上游交付与任务验收 | 2026-11-16 所有者明确验收。云端与 Windows 同 SHA 的[原始证据](docs/development/reports/2026-11-15-fnd006-development-report.md)随 [PR #16](https://github.com/origami00/Visual_Story_Studio/pull/16) 合入，CI 和原件已复核。 |
| FND-007 | C | F01 | G01 | accepted | 所有者授权、必需 CI 和合并回读 | [PR #17](https://github.com/origami00/Visual_Story_Studio/pull/17) 合入 `8d5ef95`。规则集批准数 0、PR、CI、删除与非快进保护经回读确认。[主干 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43797907109/job/133070844380) |
| FND-008 | C | F01 | G05 | accepted | FND-002/003 | Foundation 静态 CI；新增代码检查另行验收 |
| FND-009 | A/C | F02 | G01 | accepted | 已合入的 FND-005 工具链交付 | [PR #7](https://github.com/origami00/Visual_Story_Studio/pull/7) 已合入。G01 已复核，最终主干的[三环境 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43826818530/job/133162516627)通过。任务验收范围见[验收包](docs/development/FND011_ACCEPTANCE_PACKAGE.md)。 |
| FND-010 | C | A01 | G05 | accepted | FND-004/006/007/008 | 2026-11-16 所有者明确确认“FND-010 验收通过”。H01 和 F01 的独立工作树、约 8.185 秒的实际执行重叠、两份 CI、G05 复核及 A–G 报告均已复核。#19 → #20 → #21 依次合入并通过各自主干验证。[两项试运行报告](docs/development/reports/2026-11-16-fnd010-development-report.md) · [合并回读](docs/development/reports/2026-11-16-fnd011-prep-development-report.md) |
| FND-011 | A/B/C | A01 | G05 | accepted | FND-001..010 | 2026-11-16 所有者明确验收 `189c869a3ce8742a634c3d3571935a99da61acf2` 并批准 G1。[九项退出条件](docs/development/FND011_ACCEPTANCE_PACKAGE.md) · [本轮回执](docs/development/reports/2026-11-16-g1-acceptance-development-report.md) |
| P0-01 | A | A02 | G01 | accepted | 已冻结 | 不修改冻结规范 |
| P0-02 | A | B01 | G02 | in_progress | 固定 SQL、迁移与工具链 | 五个源归档按版本核验，D10 V0.3 的 33+25+9 项测试和 Windows 驱动探针通过。[源码证据](docs/development/reports/2026-11-16-g1-acceptance-development-report.md#p0-02-源码证据) |
| P0-02-RUNNER | A | B03 | G02 | review | G1、固定 001/002/003、Windows 驱动兼容 | [PR #24](https://github.com/origami00/Visual_Story_Studio/pull/24) 固定 head `72d8a552dc54698a38ed8b295a537c8fa574b7c7`。已绑定并登记的合成项目库通过 G02 的 MR-01..14。生产绑定及无身份历史库接纳待决定。 |
| P0-02-COMMAND | A | C03 | G03 | in_progress | P0-02-RUNNER | [PR #49](https://github.com/origami00/Visual_Story_Studio/pull/49) 已合入。Development/Staging 已有受信 `CommandService` 合成预览，保留 ADR-009 回放、事务及权限约束。正式调用者身份和 Tauri/CLI 入口仍按后续任务推进。 |
| P0-02-COMMAND-RECOVERY | A | B03 | G02/G03 | in_progress | 受信合成命令预览与已批准的 P0-03 项目包契约 | [#55 写回执离线库](https://github.com/origami00/Visual_Story_Studio/pull/55) 和 [#35 双卷 D09](https://github.com/origami00/Visual_Story_Studio/pull/35) 已合入。[#63 整包切片](https://github.com/origami00/Visual_Story_Studio/pull/63) 的合成改名回执在包捕获、离线恢复与独立激活后可回读。 [固定提交的云端命令验证](https://github.com/origami00/Visual_Story_Studio/actions/runs/45548031418/job/138982230782) |
| P0-02-INTERFACES | A | C04 | G03 | blocked | P0-02-COMMAND | Tauri/CLI 统一服务与授权 |
| P0-02-RECOVERY | A | B03 | G02 | blocked | P0-02-RUNNER | 合成旧版夹具先行；真实项目副本须另行授权 |
| P0-02-GLOBAL | A | B02 | G02 | blocked | FND-011、物理模型审查 | D04–D09 全量 DDL、迁移、ER、跨域测试 |
| P0-03 | A | E02 | G01 | in_progress | P0-03-01 至 P0-03-05 已获批准 | [#27 项目包与激活契约](https://github.com/origami00/Visual_Story_Studio/pull/27)，按可验证范围实施和验收。 |
| P0-04 | A | F01 | G05 | proposed | 原路线图 | docs 专项设计；工程持续交付，实施路径另行派发 |
| P0-05 | A | C04 | G03 | proposed | 原路线图 | docs 专项设计；API与CLI契约，实施路径另行派发 |
| P0-06 | A | I01 | I03 | in_progress | [UI 架构增量 V0.2](https://chatgpt.com/space/page_c44d65c8307881919e38c62c90541459) | 工作空间和设计系统设计与审查。实现关联 P1-08，首发范围由 P0-08 冻结 |
| P0-07 | A | G05 | G01 | proposed | 原路线图 | docs 专项设计；测试与质量体系，实施路径另行派发 |
| P0-08 | A | A03 | A01 | proposed | 原路线图 | docs 专项设计；V0.1范围冻结，实施路径另行派发 |
| DDP-07 | B | A01 | G01 | in_progress | 本轮实际研发证据 | 按附录 A 更新[文字开发面板](PROJECT_STATUS.md)并关联 A–G 报告。 |

P1-01..08 按原路线图保留 proposed；高级 P2 为 deferred。没有冻结版本、允许路径或验收条件的实现任务不得进入 ready。任务状态不从 Agent 自述自动提升。最新执行结果见本轮 DevelopmentReport。

2026-11-15 的 FND-005 PATH/LINK/DEPS/SQLITE/TAURI 审查结果见[原报告](docs/development/reports/2026-11-15-fnd005-development-report.md)。FND-011 放行日期与批准提交见上表。

## 历史实装任务

以下 DDP 实装条目保存原设计分工和当时的验收状态。2026-11-25 起，主线 B 终止这些版本的制作，原未交付范围记为 `deferred`。

| ID | 主线 | Owner | Reviewer | 原状态 | 原依赖 | 原验收范围 |
|---|---|---|---|---|---|---|
| DDP-00 | B | A02 | G01 | review | Dashboard V1.0、统一路线图及来源复核 | [四份详细设计](docs/development/dashboard/DDP-00-ARCHITECTURE.md)及[本轮 A–G](docs/development/reports/2026-11-16-pr18-main-integration.md)由 [PR #18](https://github.com/origami00/Visual_Story_Studio/pull/18)交付。DDP-D01..07 为 proposed。G1 已满足，DDP-01 仍依赖设计收敛和独立 SQLx 兼容验证 |
| DDP-01 | B | B02 | G02 | proposed | DDP-00 设计收敛、驾驶舱依赖验证 | SQLite/状态/迁移；正式路径在 DDP-00 收敛后派发 |
| DDP-02 | B | C02 | G03 | proposed | DDP-01 | Axum/启动/权限；正式路径在 DDP-00 收敛后派发 |
| DDP-03 | B | C03 | G03 | proposed | DDP-02 | 事件/SSE/恢复；正式路径在 DDP-00 收敛后派发 |
| DDP-04 | B | D01 | G04 | proposed | DDP-03 | 前端真实数据；正式路径在 DDP-00 收敛后派发 |
| DDP-05 | B | E03 | G03 | proposed | DDP-04 | 本地采集；正式路径在 DDP-00 收敛后派发 |
| DDP-06 | B | F01 | G01 | proposed | DDP-05 | GitHub/CI；正式路径在 DDP-00 收敛后派发 |
| DDP-07 | B | C02 | G03 | proposed | DDP-06 | Session/Report；正式路径在 DDP-00 收敛后派发 |
| DDP-08 | B | A01 | G05 | proposed | DDP-07、FND-010 | 多Agent监控；正式路径在 DDP-00 收敛后派发 |
| DDP-09 | B | G05 | G01 | proposed | DDP-08 | 质量/人工验收；正式路径在 DDP-00 收敛后派发 |

## 首版实装面板验收记录 · 历史

当前状态核对日期为 2026-11-23。 [本轮 A–G](https://chatgpt.com/space/page_429f11e4efa88191b28480aec42bb238)

下表跟踪首版 ROUND 子集。DDP-07-ROUND 的 [PR #45](https://github.com/origami00/Visual_Story_Studio/pull/45) 已按所有者授权合入。[主干 Foundation](https://github.com/origami00/Visual_Story_Studio/actions/runs/44750722486/job/136337598250) 已通过。

| ID | 主责 | 技术复核 | 状态 | 依赖与验收 |
|---|---|---|---|---|
| DDP-04-ROUND | D01 | G04、F02 | validation | 私有配对、真实读取和断线恢复已在 Windows 验证，PR #42 和主干 CI 已核对。 [A–G](docs/development/reports/2026-11-18-ddp04-round-development-report.md) |
| DDP-05-ROUND | E03 | G03、F02、G04 | validation | 两处合成工作树、确定源码版本的运行回执、失败诊断及真实 Edge 证据刷新已验证。 [A–G](docs/development/reports/2026-11-18-ddp05-round-development-report.md) |
| DDP-06-ROUND | F01 | G01、G03、G04 | validation | PR 与同 head 检查、分页、限流、离线补偿和 Edge 过期显示已验证。 [A–G](docs/development/reports/2026-11-18-ddp06-round-development-report.md) |
| DDP-07-ROUND | C02 | G03、G02、G04、G01、F02 | validation | 创建会话、真实来源 A–G、幂等收尾、晚到修订和历史回看已验证。 [A–G](docs/development/reports/2026-11-18-ddp07-round-development-report.md) |
| DDP-09-ROUND | G05 | G01、所有者 | accepted | 所有者于 2026-11-22 验收首版，批准后续轮次采用面板。固定主干 `b23fd75479cf88ffbc4e89bd7624f4a523df66a4`。完整 DDP-09 实装范围已于 2026-11-25 退出排期。 [首版验收及本机实装](https://chatgpt.com/space/page_c4430866dfbc8191ac0b5e5b007ed552) |
| DDP-09-STG-PROJECT-REGISTRATION | C02 | G01、G05 | review | [PR #54](https://github.com/origami00/Visual_Story_Studio/pull/54) 将首项目登记并入可发布程序的候选构建。Windows 标准账户验证登记、重试和正式启动器绑定。候选 `ca97ae5fde1f7250461a95fdd02712438b6615b8`。 |
