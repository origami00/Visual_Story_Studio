# 架构与工程决策索引

状态 review；任务 INT-001；日期 2026-11-15。这里只索引现有决定与工程冲突，不新增未经批准的产品 ADR。

| 决定 | 状态 | 作用范围 / 来源 |
|---|---|---|
| V1.1 全局逻辑架构及 D01–D10 字典冻结 | accepted | [全局规范](https://chatgpt.com/space/page_7059699c173081918493ef64e73249da)；实现细化不变更逻辑语义 |
| ADR-007/008 方案 A | accepted | [路线图正式修订](https://chatgpt.com/space/page_53db5d0fae5081918b5f2df6d40783d1)：Revision 专用 revision_subjects，V0.1 不引入全局 entity_registry |
| ADR-009 方案 A | accepted | [CommandReceipt](https://chatgpt.com/space/page_81d238e552fc8191a0ac0739dca244c0)：独立 command_receipts |
| ADR-010 Document 必须属于 Work | accepted | [本轮用户决定与版本化澄清](ADR-010-DOCUMENT-WORK-SCOPE.md)：独立于骨架不等于无 Work；覆盖旧 SQL 的 NULL 例外，实现另行测试 |
| 四模型岗位分工 | accepted | AGENT_ROSTER.md；9868b68；2026-11-15 本轮用户再次确认不重开选型 |
| DDP-ADR-001..010 | accepted | [Dashboard 设计基线](https://chatgpt.com/space/page_6af8c6bf787881918c1ea0a78cca0d43)；本地独立、SSE、事件投影、安全与证据门禁，工程未验收 |
| 依赖版本 / 主应用 SQLite crate 选择 | proposed | 需 Windows/Tauri/SQLite spike 与兼容矩阵；rusqlite backup 仅候选 |
| main 强制治理与套餐限制处理 | accepted | 2026-11-15 首次取证为 blocked。2026-11-16 按所有者授权合入 [PR #17](https://github.com/origami00/Visual_Story_Studio/pull/17)，主干规则及 [Windows CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43797907109/job/133070844380) 已复核。现行条款见 [Git 工作流](GIT_WORKFLOW.md) |
| 统一路线图 V1.0 与过渡证据格式 | review | 本轮交付；不覆盖冻结逻辑架构，不替代 DDP-00 详细设计审批 |

旧冻结文档中的 EntityRegistry 内容由已批准 ADR-007/008 限定。下一正式架构版本应合并差异，当前不静默改写。任何新增逻辑改变仍须 ADR + 版本升级 + 迁移和测试影响分析。
