# ADR-010 Document 必须归属一个 Work

版本：V1.0（SQL 专项 V1.0 的版本化澄清附录）
状态：accepted
决策人：Project Owner（用户）
决策日期：2026-11-15
记录任务：INT-001；记录人 A01；实现审查 G01 / G02。

## 问题与依据

[SQL 专项 V1.0 Q1–Q4](https://chatgpt.com/space/page_5d6e8328428881918d7ded1db1c10a91) §24.2 允许 Document.work_id 为 NULL，且跳过 Work 相等检查。更晚的[冻结实体字典 V1.1](https://chatgpt.com/space/page_d1fa59635c688191a010629a67db2d21) §4.1 规定 Document 属于 Work，§4.8 要求 Document/Node/Variant 同 Work。原“独立文档”表述因此存在两种解释。

## 用户决定

用户明确选择 A：**每份文档属于一个 Work，可独立于故事骨架。**

- Document 必须有一个有效 Work，Project 通过其 Work 归属确定。
- 文档可以不关联 StoryNode，具有独立顺序和独立内容，不必出现在骨架中。
- 文档可以混合不同节点与不同正文版本，但必须满足已冻结的同 Work 和同 Project 约束。
- 不因“独立文档”允许 work_id=NULL，也不通过 NULL 跳过归属检查。
- 本决定保持冻结实体字典的归属语义，明确覆盖 SQL 专项 §24.2 和重复 §24.1 中 NULL/条件式 Work 检查的旧例外。

## 版本与适用范围

此 ADR 是显式、版本化的澄清附录，不静默重写旧 SQL 或冻结文档。旧段落保留历史，实施引用 V1.1-Frozen + ADR-010。下一次正式文档修订应将同一规则合入正文和关系矩阵。ADR-007/008/009 不变。

DocumentNodeLink、DocumentItem、ContentVariant 归属、EditSession 的 Document/Variant 双目标和 Revision 的 Project 映射均须引用本决定。尚未审查的源码可能有 nullable 字段，不能仅根据本决定宣称现有数据库已符合规则。

## 实施与迁移要求

后续 P0-02 在取得原 SQL 与迁移字节后检查既有 NULL/跨 Work 数据，并形成迁移与恢复分析。禁止自动猜测归属、跨 Work 搬移、删除文档或触碰正式用户项目。检测到无法唯一确定 Work 的旧记录应拒绝自动迁移并提供清晰诊断；修复策略单独审查。

至少增加四类测试：独立于骨架的有效 Work 文档成功；无 Work 拒绝；跨 Work/Project 关联拒绝；历史旧记录迁移失败时原数据完整并可恢复。测试只用合成夹具，正式项目副本须用户另行授权。

## 未采纳方案

方案 B 允许无 Work 文档，并需新增 Project 归属、跨 Work 组装、Session/历史/权限与迁移设计。本次未采纳，不进入当前架构。

## 验收界限

架构决定已 accepted；实现、迁移和测试仍未执行，不因此将 P0-02 或任何数据库任务标记 accepted/done。
