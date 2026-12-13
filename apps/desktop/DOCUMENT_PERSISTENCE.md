# P0-06-VARIANTS · 阶段一文档分派与剧本持久化

状态：review。D03 冻结字典 + ADR-007/008 专用 revision_subjects、ADR-009 收据、ADR-010 Work 归属。沿用 schema 004，不新增 DDL，不改变任何迁移字节。

- 一个 Work 可有多份活动文档。纯文本和剧本按明确的 Document.id 与类型分别读取；前端选择、更新和阅读位置按 documentId 区分。旧 Work 位置仅作兼容回退。
- catalog 检查每份活动文档的类型、格式、编辑器、组装模式、ID 与修订。不认识的文档停止读取，不筛掉后以部分正文覆盖。小说原有混合块与章节损坏检测仍生效。
- `create_screenplay(projectId,workId,title,commandId)`、`open_screenplay(projectId,documentId)`；保存/回执检查接收第十批的完整 SaveRequest。路径、actor 和 environment 不由渲染器授权，经过当前项目绑定。
- 剧本阶段一支持 custom standalone 文档。每个元素对应一个原生分配的 DocumentItem 和 typed ContentBlock，视图 key 仅为呈现键。Scene/Speech 不降级到纯文本；尚无 D04 人物实体的 schema 004 明确拒绝 characterId。
- 每次成功保存同一 BEGIN IMMEDIATE 中验证归属、修订、来源和现有全部块，追加新块、谱系、D10 聚合 Revision、可逆 EditOperation 和独立 CommandReceipt。旧块与旧正文保留；移除呈现不删除源内容。schema v1 识别不了的结构、引用、容器或损坏 JSON 拒绝写入。
- 同键同请求重放原结果；不同请求返回 IDEMPOTENCY_KEY_REUSED。桌面适配器在回应保存成功前再次检查当前修订和完整内容，过期收据不能把后来稿件标记已保存。check 是只读确认，无法确认时不返回 null。
- React 先等待小说保存/输入法结束再打开剧本，暂停小说命令，原生关闭请求转交剧本现有保存/放弃确认。剧本返回后按原文档 ID 重开；不在浏览器存储正文。

目前剧本自动保存为已提交文档，失败或未决稿件由窗口保留；尚未接入原生未提交剧本恢复缓冲、独立剧本历史浏览/恢复 UI、文档引用写时复制、D04 人物联查和真实 Windows WebView2/关窗/IME 验收。不可把 Linux 服务验证写作 Windows 原生验收。

Linux 验证：统一外部 `test-core`（同源 Rust 模块，真实 SQLite，排除 Tauri/Windows 句柄）；`pnpm typecheck`、`pnpm test`。夹具只使用合成数据。
