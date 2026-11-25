# DDP-00 每轮开发面板准入记录

日期为 2026-11-18（Asia/Shanghai）。DDP-00 由 A02 主责，G01 独立审查，状态为 `review`。固定仓库基线是 `ea8df42b65c07c4f01ce6e0c643c4634436ea05e`。G1 已于 2026-11-16 获所有者放行。[统一路线图](https://chatgpt.com/space/page_e81e6792fd7481918b6094ee6a321d4d) · [Dashboard V1.0](https://chatgpt.com/space/page_6af8c6bf787881918c1ea0a78cca0d43) · [ROUND 优先实施计划](https://github.com/origami00/Visual_Story_Studio/pull/34)

## DDP-D01 所有者裁决

所有者在 2026-11-18 明确选择「实例内唯一」。同一环境实例只登记一个公开岗位号 `A01`，各项目可以独立分配该岗位。公开任务号继续在项目内唯一。实现须保留任务、AgentSession、开发会话、审查与证据的项目归属，并提供岗位号、内部 UUID、实际执行主体及运行会话的追溯记录。

同一份数据设计初稿同时写有「公开编号在项目范围唯一」和 `agents.agent_id` 单列唯一，G01 的独立审查确认两处会使第二个项目登记 A01 得到不同结论。采用实例目录后，候选 DDL 通过 `(project_id, agent_uuid)` 的项目与岗位关联核验分配，任务与会话使用项目复合外键。Agent 路由保留公开岗位号，接口须按凭据授权的项目过滤分配、运行观察和历史。查验审查独立性时仍核对实际主体、项目和被审查 head。DDP-01/02 分别验证开发会话和具体任务派发的归属、环境库身份及按项目过滤的真实接口。[统一后的数据契约](DDP-00-DATA-AND-EVENTS.md) · [REST 契约](DDP-00-API-AND-UI.md)

## DDP-D02 所有者裁决

2026-11-18 所有者选择独立任务事件。事件目录 V1.1 增量将 `agent.task_started` 记为 Agent 会话开始某项任务的事实。会话启动由 `agent.started` 表示，项目任务状态仍沿正式任务流程推进。以同一会话开始两项任务验收，逐项追溯任务、会话、来源与证据。[版本化事件目录](DDP-00-DATA-AND-EVENTS.md#事件目录-v11-增量)

## 兼容探针的范围

本任务以 Rust 1.100.0 MSVC x64，在独立 Cargo 解析图中验证 Axum 0.8.9、Tokio 1.54.1、Serde 1.0.229、SQLx 0.9.1 与 bundled SQLite 3.54.1。按 RUSTSEC-2026-0459 更新候选锁图到 `libsqlite3-sys 0.40.0`，Windows Debug 和 Release 各运行 5 项并通过。[公告](https://rustsec.org/advisories/RUSTSEC-2026-0459.html)版本、启用的 feature、源文件及 Cargo.lock 可从[复现说明](../audits/ddp00-round-probe/README.md)回读。依赖图未引入主应用的 rusqlite。合成数据库存放在进程内存或每用例独立临时目录，Axum 只使用 IPv4 回环动态端口。

T01 原始探针使用 Serde 1.0.228，在本机 Debug 和 Release 各通过 1 项。T02 原始探针使用独立锁文件，本机锁定重放通过 3 项。共同解析图使用 Serde 1.0.229，增加 Axum 处理器内的 SQLx 查询、两项目约束试验和 WAL 目标冲突的字节对账。首次组合探针使用 SQLx 0.9.0，复跑记录已按锁版本分别保存。可用性说明限于探针所执行的路径。历史远端复现使用[原 Windows 兼容性工作流](https://github.com/origami00/Visual_Story_Studio/blob/225a54fdc5a3c1690175b1982a65d27c76cecad8/.github/workflows/ddp00-round-compatibility-windows.yml)。该专项已于 2026-11-25 退出调度。

## ROUND 消费顺序

下表为待审的后续实现范围。路径和脚本名称随实际任务登记。各写任务用单独工作树，按表中依赖交付。GitHub、环境及授权规则沿用既有设计。

| 任务 | 主责 / 审查 | 依赖 | 计划路径 | 最小验收 |
|---|---|---|---|---|
| DDP-01-ROUND | B02 / G02 | G1、DDP-D01/D02 裁决、DDP-D02/D04/D06 数据契约独立复核、同锁 Windows 兼容验证 | `dashboard/service/Cargo.toml`、`Cargo.lock`、`src/store/`、`migrations/`、`tests/` | 锁定依赖的原生 `cargo test`。合成双项目校验岗位分配、外键、重复事件、版本校验和迁移失败回滚，可恢复旧快照 |
| DDP-02-ROUND | C02 / G03 | DDP-01-ROUND、身份和认证引导审查 | `dashboard/service/src/api/`、`src/runtime/`、`tests/`、`scripts/dashboard/start-dashboard.ps1` | Windows 禁止跨环境访问，验证同端口冲突、二次实例、健康检查、正常关闭和重启后读回 |
| DDP-03-ROUND | C03 / G03 | DDP-02-ROUND、快照与重放契约 | `dashboard/service/src/events/`、`src/api/`、`tests/` | 运行事务故障及 SSE 重连测试。提交前无残留，提交后以原游标补读，错误代次走一致快照 |
| DDP-04-ROUND | D01 / G04 | DDP-03-ROUND、前端 T04 与 UI 契约 | `dashboard/web/` | 运行 Vitest、构建及浏览器合成流。当前轮次、历史、任务与证据来自 API，空值和断线可判定 |
| DDP-05-ROUND | E03 / G03 | DDP-04-ROUND、采集边界及所用 watcher 的 T03 | `dashboard/service/src/collectors/local/`、`tests/` | 两个合成工作树的 Git 观察、带源码版本的测试和构建证据导入、敏感路径排除及失败诊断 |
| DDP-06-ROUND | F01 / G01 | DDP-05-ROUND | `dashboard/service/src/collectors/github/`、`tests/` | 合成远端 API 验证同 head PR/CI、分页、最近同步时间、离线及限流后的补偿 |
| DDP-07-ROUND | C02 / G03 | DDP-06-ROUND | `dashboard/service/src/reports/`、`dashboard/web/`、`tests/` | 创建会话到 A–G 历史回看的贯通测试。同键复用，晚到证据追加修订，缺失来源显示未知 |
| DDP-09-ROUND | G05 / G01 + 所有者 | DDP-07-ROUND | `dashboard/service/tests/`、`dashboard/web/`、`docs/development/reports/` | Windows 原生服务、安全和恢复、最小 E2E、性能基线及所有者验收。此后正式使用每轮面板 |

## DDP-01 数据契约待审范围

| 决策 | DDP-01 需要的边界 | 随后验收 |
|---|---|---|
| DDP-D02 事件目录 | 所有者已确认 `agent.task_started` 为独立执行事实。实例内事件 ID、双键冲突、授权与规范化回执仍需数据契约审查 | 验证一会话可记录两项任务的执行起点、同事件重投一条事实、跨项目拒绝、冲突零写入、无隐式任务状态转换 |
| DDP-D04 环境身份 | 受信启动上下文提供应用、环境及库实例。已有文件先核验，受信流程仅在目标不存在时独占初始化 | 错环境、既有空库、无标识旧库、并发首建均有可判定结果，拒绝用例验证原文件及 sidecar。实际 Windows 根、回环端口、ACL、实例锁随 DDP-02 验证 |
| DDP-D06 事实保留 | 持久保留事实、报告修订与其证据。投影重建需当前可验证快照和水位后的所有事实 | 重建对账水位、计数、版本和哈希。数据代次的发布、旧游标拒绝与热窗口随 DDP-03 验证 |

认证引导、SSE 快照及渲染侧契约分别在消费阶段前闭合。DDP-01-ROUND 至 DDP-09-ROUND 当前为 `proposed`。正式实现的 DDL、迁移、投影、服务和前端均各自验收。
