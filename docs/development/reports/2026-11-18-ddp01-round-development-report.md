# 2026-11-18 DDP-01-ROUND DevelopmentReport A–G

## A 本轮范围

仓库所有者确认上轮送审的 DDP-00-ROUND 准入。按指定 head 合并 #38 后，从主干启动 DDP-01-ROUND。状态库由 B02 主责，B03 实现版本化开库和备份恢复，G02 独立复核，A01 协调。任务为 `review`。范围为 `dashboard/service/` 与本报告。 [DDP-00 准入](../dashboard/DDP-00-ROUND-ADMISSION.md) · [所有者复核 PR #38](https://github.com/origami00/Visual_Story_Studio/pull/38)

## B 开发成果

- 使用独立 SQLx 0.9.1 依赖图，实现 24 张 SQLite STRICT 表。保留项目、公开岗位、任务编号、开发会话、Agent 会话、Git、测试/构建、证据及报告修订的归属关系。事件与报告历史实施不可变约束，报告发布时封存证据关联。
- 数据库创建、版本与迁移摘要校验、三环境身份预检、一致性备份和新路径离线恢复。首次创建与恢复使用同目录暂存和不覆盖发布。恢复重新写入调用方提供的数据代次。
- V1 事件写事务先复核来源及任务/会话权限，再查两种幂等键。`agent.task_started` 保留为执行事实，项目任务由显式 `task.started` 推进。具有前置依赖的启动请求在事务内核对依赖已通过。
- 检查点封存前，按任务初始记录和持久事件重建并校对当前状态。保留旧检查点与后续事件用于恢复。G02 发现的错误封存路径已修复并用运行时用例证明。 [状态库使用与回滚说明](../../../dashboard/service/README.md)

## C Git 变更

所有者通过的 #38 head 为 `f440694d9eb8a1f7c4e858d89a1cd9f4c57e810c`。合并提交 `f3f4e4b40034594a4a610d70ff035c27b7e0cb8b` 的父提交与审核预期一致，提交文件树与送审版本完全相同。主干 Foundation 作业通过。 [合并提交](https://github.com/origami00/Visual_Story_Studio/commit/f3f4e4b40034594a4a610d70ff035c27b7e0cb8b) · [主干 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/44225095479)

DDP-01-ROUND 在 `codex/ddp01-round-store-20261118` 独立工作树开发。B02 的 schema 与 registry 分支提交 `7ddd59f2a0c2da5e1be8c3b9a43b5533f330c6ee`，B03 的数据库生命周期分支提交 `38ad0ff49b5abadf99861811fe04895ee010867b`，均在限定路径内拣选到集成分支。集成阶段新增事件、检查点与最小报告封存，具体 diff 和当前 head 以本任务 PR 为准。

## D 质量验证

Windows x64 MSVC，Rust/Cargo 1.100.0。`cargo metadata --offline` 验证，状态库锁图的 123 个 registry package 条目均在已审兼容探针锁图中，版本、源和 checksum 相同。测试查询确认 bundled SQLite 3.54.1。

| 真实命令 | 结果 |
|---|---|
| `cargo +1.100.0 fmt --manifest-path dashboard/service/Cargo.toml -- --check` | 退出 0 |
| `cargo +1.100.0 test --locked --offline --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc -j 1 -- --test-threads=1` | Debug 8 单元与 9 集成全部通过，退出 0 |
| 同一个 `test` 命令加 `--release` | Release 8 单元与 9 集成全部通过，退出 0 |
| `cargo +1.100.0 clippy --locked --offline --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc -j 1 --all-targets -- -D warnings` | 退出 0 |
| `pwsh -NoProfile -File scripts/validate-foundation.ps1`、`pwsh -NoProfile -File tests/development/test-session-evidence.ps1`、`python -B tests/development/test-codex-agent-config.py` 和 `git diff --check` | 全部退出 0 |

| 本机证据 | SHA-256 |
|---|---|
| `dashboard/service/Cargo.lock`（LF） | `5a4508268e41b4bd2695767ef86d7fe4a70b227720a2cc0038eca23bc4f29c69` |
| `dashboard/service/migrations/0001_round.sql`（LF） | `5655387d2338c48a98da0a810396a7754fe8853f95b40220ffc935d883197af3` |
| `store-debug-reviewed.log` | `e82160696db115b4bfe13253156e1e775d3dd4eae624429f2104f9f79c4a0f4a` |
| `store-release-reviewed.log` | `54ce5b1c1fb84cfceff237e71a48f853d31c8810bd9adb3d65769e48f66e180f` |
| `store-clippy-reviewed.log` | `db6b593663caaf52782c83c5641632f765dc04d16c0f2cc68bdcf289766a579f` |

运行日志存放于 `ddp01-round-store-logs-20261118`。初次集成发现 SQLx 的静态 SQL 约束和 UUID 校验夹具问题，已改用固定迁移语句和有效的异环境 UUID。最终预检还修复一处测试字段书写的 Clippy 告警。G02 独立复核了开库、回执和项目归属，指出错误检查点可阻断重建。修复后 G02 对照源码、回归和已完成 Debug 日志确认该问题关闭。

## E 三条主线

| 主线 | 状态 |
|---|---|
| A 主应用 | P0-02 `in_progress`。#35 的跨卷资产恢复回归沿现行审查流程。 |
| B 开发驾驶舱 | #38 的 DDP-00-ROUND 准入 `accepted`。DDP-01-ROUND 状态库 `review`。DDP-02-ROUND `proposed`，待状态库验收。 |
| C 多智能体 | 本轮 GPT-6.1 Sol 实际执行 B02 数据定义和注册实现，GPT-6.2 Sol 实际执行 B03 数据库生命周期与 G02 复核。两个无冲突的实现工作树并行执行。 |

实现批次 `planned_slots=2`，`eligible_tasks=2`，`dispatched_agents=2`，`started_agents=2`，`peak_active_agents=2`，`completed_agents=2`，`blocked_agents=0`，`failed_agents=0`。已审项目默认值为 6，桌面受控测得容量至少 12。本批次 `limit_reason` 为两个独立的写入路径，事件集成使用同一已登记的数据契约，独立 G02 审读单独取证。

## F 风险和验证边界

- 提交支持当前 schema v1。新版本需要独立迁移和回滚验证。当前恢复采用一致性备份与新路径发布，旧库和 sidecar 继续可用于恢复。
- 测试使用临时合成库。真实安装根目录、Windows 实例/维护锁、ACL、重解析点、回环 API、ACL 的端到端效果和断电/磁盘满故障尚待各自消费阶段验证。SSE 游标与前端集成由 DDP-03/04 接续。
- 开发测试使用本机缓存原生执行。远端保留目标主干的合并验证和必需的 `validate-foundation` PR 门禁，计费分钟待核实。
- 10:51 原生上下文读数为 397,019 / 828,400，使用率 47.93%，剩余 431,381。

## G 接续

所有者复核 DDP-01-ROUND 的指定 PR/head 与数据恢复范围。通过后，C02 接续 DDP-02-ROUND，G03 验证只监听回环、可信目录与实例锁、认证引导、二次启动和正常关闭。DDP-03 再接入事件引擎和 SSE 补读。 [统一路线图](https://chatgpt.com/space/page_e81e6792fd7481918b6094ee6a321d4d)
