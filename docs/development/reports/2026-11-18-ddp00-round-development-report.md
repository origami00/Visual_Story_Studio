# 2026-11-18 DevelopmentReport A–G

## A 本轮概览

2026-11-18（Asia/Shanghai）。A01 接管协调，A02 主责 DDP-00-ROUND，G01 独立设计复核。目标为交付每轮开发面板的 Windows 兼容证据，记录 DDP-D02 决策并收敛 DDP-01-ROUND 的数据契约。FND-003-DEPLOY 同步处理模型配置检查与并发验证。G1 已获所有者放行。 [统一路线图](https://chatgpt.com/space/page_e81e6792fd7481918b6094ee6a321d4d) · [Dashboard V1.0](https://chatgpt.com/space/page_6af8c6bf787881918c1ea0a78cca0d43) · [六模型与本地优先策略 V1.7](https://chatgpt.com/space/page_3bec416981748191ab16a440717f74b1)

## B 开发成果

- 将所有者确认的 DDP-D01 实例内岗位号唯一和 DDP-D02 独立 `agent.task_started` 写入准入记录与事件目录。一个会话先后执行两项任务时，保留两条执行事实，项目任务状态由原流程控制。明确双幂等键冲突、可信开库、事实保留和数据代次的候选契约。 [准入记录](../dashboard/DDP-00-ROUND-ADMISSION.md) · [事件目录](../dashboard/DDP-00-DATA-AND-EVENTS.md#事件目录-v11-增量)
- 接续上轮未提交的探针，复验 SQLx 0.9.1、libsqlite3-sys 0.40.0 与 SQLite 3.54.1。锁图验证了 Axum 回环和 SQLx 查询、两项目角色约束、WAL/JSON/外键、一致性快照及迁移故障回滚。Windows 远端复验按探针变更路径触发。 [探针](../audits/ddp00-round-probe/README.md) · [RustSec 公告](https://rustsec.org/advisories/RUSTSEC-2026-0459.html)
- 修复 PR #36 的 5 个前端设计岗位档位，使 D01、D04、I01、I02、I03 的 GPT-6.2 Astra 默认档位与现有配置契约的 `high` 一致。 [PR #36](https://github.com/origami00/Visual_Story_Studio/pull/36)

## C Git 与交付

交付基线为 `ea8df42b65c07c4f01ce6e0c643c4634436ea05e`。DDP-00 分支为 `codex/ddp00-round-resume-20261118`，范围为四份 DDP-00 设计、ROUND 准入、兼容探针及其锁文件、单一探针工作流、Actions 审计和本报告。上轮未提交文件经 SHA-256 复核复制到新工作树。当前 PR head、同 head 检查和所有者授权由 GitHub PR 记录。 [主干 Foundation](https://github.com/origami00/Visual_Story_Studio/actions/runs/44086486459/job/134050158284) · [主干 Runner](https://github.com/origami00/Visual_Story_Studio/actions/runs/44086537844/job/134050333348)

| 在审 PR | 已核验 head | 检查 |
|---|---|---|
| [#34 ROUND 实施计划](https://github.com/origami00/Visual_Story_Studio/pull/34) | `f55fe5c69abb9fbe488095dc04e05f566393428b` | [validate-foundation 成功](https://github.com/origami00/Visual_Story_Studio/actions/runs/44217648075/job/134511379401) |
| [#35 非空 D09 跨卷恢复](https://github.com/origami00/Visual_Story_Studio/pull/35) | `13c9b36e1dcda632ed0207ab7c249d33e6e7e2d6` | [validate-foundation](https://github.com/origami00/Visual_Story_Studio/actions/runs/44093365233/job/134074035048) 与 [Windows Runner](https://github.com/origami00/Visual_Story_Studio/actions/runs/44093365301/job/134074034080) 成功 |
| [#36 模型路由](https://github.com/origami00/Visual_Story_Studio/pull/36) | `b5f134970c2357e25d3dbd9f1713d6e6b4b0bfa4` | [validate-foundation 成功](https://github.com/origami00/Visual_Story_Studio/actions/runs/44222520037/job/134527621556) |
| [#37 项目默认并发](https://github.com/origami00/Visual_Story_Studio/pull/37) | `c9e29f5b295d626d02d7965254c6d4fa462725ff` | [validate-foundation 成功](https://github.com/origami00/Visual_Story_Studio/actions/runs/44221726259/job/134524972605) |

`git merge-tree --write-tree --name-only` 验证 #36 与 #37 当前首部可无冲突组合。回读组合树的 Agent 默认上限和配置测试均为 12，五个前端设计岗位检查存在。生效规则集要求 PR、0 个 GitHub reviewer 审批、`validate-foundation`，并保护删除与非快进更新。指定 PR/head 仍须仓库所有者复核授权。 [规则集](https://github.com/origami00/Visual_Story_Studio/rules/27316392)

## D 质量验证

| 本机命令 | 实际结果 |
|---|---|
| `cargo +1.100.0 fmt -- --check` | 退出 0 |
| `cargo +1.100.0 metadata --locked --offline --filter-platform x86_64-pc-windows-msvc --format-version 1` 和 `cargo +1.100.0 tree --locked --offline --target x86_64-pc-windows-msvc -e features -i libsqlite3-sys` | 均退出 0，回读主要依赖 MSRV/许可证、`bundled` 和 libsqlite3-sys 0.40.0 |
| `cargo +1.100.0 test --locked --offline --target x86_64-pc-windows-msvc -j 1 -- --nocapture --test-threads=1` | Debug 5/5，退出 0，SQLite 3.54.1 |
| 同命令加 `--release` | Release 5/5，退出 0，SQLite 3.54.1 |
| `pwsh -NoProfile -File scripts/validate-foundation.ps1`、`pwsh -NoProfile -File tests/development/test-session-evidence.ps1`、`python -B tests/development/test-codex-agent-config.py` | DDP-00 工作树和修订后 #36 工作树均退出 0 |
| `python -B tests/development/check-codex-windows-readonly.py` | 退出 0。读控制退出 0，合成写控制退出 29，未创建目标 |

工具链为 Windows 11 x64，Rust/Cargo 1.100.0 MSVC、Node 22.19.0、pnpm 11.7.0、Python 3.11.5、Codex CLI 0.169.0-alpha.11.1。共同探针 `Cargo.lock` SHA-256 为 `f4fe0020f8606c2804696b97477f0dc7803ac0aab88ae71c7cb5cb5ff3355e78`。两个本机日志保存在隔离的 `ddp00-round-resume-logs-20261118` 目录。

| 日志 | 本机时间（Asia/Shanghai） | SHA-256 |
|---|---|---|
| `sqlx-0.9.1-debug.log` | 10:18:46 至 10:19:07 | `0e5b1d38e07b7e4667fa30675da8367978f7dbf32c560f414268af30aa8b5758` |
| `sqlx-0.9.1-release.log` | 10:19:07 至 10:20:01 | `f3ef7597977f22c994defd867050172ffddf99fd47bcf2818b6af479cb478694` |

G02 从固定提交 `7687f6869a652f3cc04dcda22830b6c16480c571` 复核三份测试、清单、锁文件及 Windows 工作流，并比对本机两个日志和锁文件哈希。已据其复核修正探针 README 对 JSON 查询连接和迁移回滚的描述。

G01 两次独立文本审读。首次确认会话启动与任务启动的语义争议，复核所有者决策和修订契约后建议送 PR 审阅。Windows 探针验证的是合成夹具。正式服务、DDL、跨环境 API、SSE、前端 E2E 和真实项目的验收分别由消费阶段执行。 [安全与质量矩阵](../dashboard/DDP-00-SECURITY-AND-VALIDATION.md)

## E 三条主线

| 主线 | 状态与本轮证据 |
|---|---|
| A 主应用 | P0-02 `in_progress`。主干包含 D3/D4 合成范围的已获批交付及 D09 preview 恢复。#35 `review`，同 head 的两项 CI 成功。 |
| B 开发驾驶舱 | DDP-00 `review`。T01/T02 本机证据进入 `validation`。DDP-D01 与 DDP-D02 的业务决定已确认。DDP-01-ROUND 至 DDP-09-ROUND 等待各自准入。 |
| C 多智能体体系 | FND-003-DEPLOY 的代表样本已验收。#36 六模型配置与 #37 项目默认 12 条并发配置均为 `review`。两项 CI 已核验成功。 |

当前桌面会话的 `FND-003-DEPLOY-LIVE-01..12` 受控探针在 10:25:57 附近取得活跃快照。每项使用独立合成输入和 45 秒调度屏障，两个 Sol 模型各派发 6 项。按 `collaboration.list_agents` 观察到 12 条子会话同时 `running`，随后逐一接收了 12 份结果。批次运行指标如下。独立 G01 文本审读先于该批次完成。

| planned_slots | eligible_tasks | dispatched_agents | started_agents | peak_active_agents | completed_agents | blocked_agents | failed_agents |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 12 | 12 | 12 | 12 | 12 | 12 | 0 | 0 |

`actual_limit` 为实测至少 12。VSS 治理上限与用户层配置均为 100。`limit_reason` 为本次受控批次固定 12 项。主干项目默认配置仍为 6，#37 候选为 12；该候选的本机 CLI 合成调度证据另有 6/12 对照及第 13 个请求被拒。当前桌面模型探针、CLI 合成调度和 Windows 只读权限各有独立收据。 [配置 PR #37](https://github.com/origami00/Visual_Story_Studio/pull/37)

## F 风险和问题

- 样本中的耗时热点为 Windows Migration Runner，观察到 PR #35 存在同 head 手动和 PR 重复派发。采用 GitHub 的 70 条真实运行样本，计费分钟未知。 [Compute 审计](../audits/2026-11-18-actions-compute.md)
- 10:27:02 本对话原生 `token_count` 快照为已用 232,875 / 828,400，剩余 595,525，使用率 28.11%，处于正常区间。
- DDP-01-ROUND 的正式初始化依赖 DDP-00 准入。环境库首次创建、真实迁移及重建的约束仍需用正式模块验证。各 PR 的所有者复核与精确 head 合并授权待处理。

## G 下一步

A02 交付 DDP-00-ROUND 给所有者审阅，绑定探针锁文件、独立复核、同 head Foundation 与 Windows 结果。准入通过后 B02 从 DDP-01-ROUND 开始，G02 验证合成迁移、同项目外键、双键冲突、无副作用的身份拒绝、状态重建和备份恢复。DDP-07-ROUND 交付闭环，DDP-09-ROUND 验收后启用。 [ROUND 范围与路径](../dashboard/DDP-00-ROUND-ADMISSION.md#round-消费顺序)
