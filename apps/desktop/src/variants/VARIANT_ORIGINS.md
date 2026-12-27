# 精确派生来源（暂停中的后续功能）

状态：deferred。角色 VSS C02/D02，第九 / 三十三批。根据初版发布优先级暂停；不得据此认为已可交付或已通过 Rust / 实际集成验证。

现有旧 variant.create 回执只含目标及请求摘要，不能普遍严格还原来源历史 ID。本实现对旧记录和缺证明确返回不可用，不依据时间、同名或当前祖稿猜历史来源。

新 copy 派生可在现有不可变 receipt.result_json 与 edit_operations.operation_data_json 的 origin 可选字段记录 vss.variant_origin.v1：原始 Create 请求、受信 actor ID、来源 / 目标初稿历史 ID、修订序号 / 父 ID / 事务 ID / 类别、快照及正文 SHA-256、实际变体关系和块关系 ID。证据不额外写正文或草稿，不含路径。原命令摘要输入和旧重放流程不变；任何来源证据不足不阻断既有派生。来源引用稿没有与当前共享正文相符的可信历史时不会伪造来源快照。

新只读 variant_origin 接口在原生同一读事务核验当前项目 / 作品 / 节点 / content_variant 身份和预期修订，再复用高级版本的 history_version 与原 Command.replay 核验历史和回执绑定；检查源快照、目标初稿、物理变体 / 块关系和 operation group。核验失败不返回正文，也不自动降级成比较当前祖稿。UI 对分叉逐条选择明确派生边，保留原有当前已保存稿对照。关系遍历 8192 条 / 2048 端点，单记录 JSON 64 MiB，来源与现稿正文合计 12 MiB；超限失败关闭。

已运行轻量前端单元：origins.test.ts + lineage.test.ts，30 / 30（新增来源 16 项）。typecheck 已有通过记录；后续最后一轮结果以本任务报告为准。没有启动本批 Rust 大编译、Windows 构建、实际 Chromium 集成、推送、PR 或 Actions。

待验证：新增 Rust 4 项（跨章 / 分叉 / 后续保存 / 落盘重开；旧请求重放和缺证不阻断；16 类篡改矩阵；严格解析与预算）；真实 tests/studio-variant-origins.mjs（跨章精确来源、分叉版本、后续修改、无证据、失败清空、未保存稿保留和真实重开）；类型 / 格式 / Clippy 最终检查；当前代码尚未通过 Rust 编译。外部只读接口接线另行提交，不应合入 V0.1 候选。
