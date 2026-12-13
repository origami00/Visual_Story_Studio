# P0-06 · 剧本与变体恢复

状态：in_progress。使用冻结 D10 schema 004 的 save_checkpoints（document/content_variant）及真实 typed EditSession，不增加表，不修改迁移，不借用其它文档。原生服务沿用绑定 actor/environment 和 CommandReceipt。

原生阶段：

- stage_creative_draft 只保存未提交缓冲及其摘要、基线修订/正文摘要，记录独立命令收据；不改正文，不新增 Revision。每目标只有一个活动槽，后来的已确认缓冲更新同槽，旧 stage 重放不会把新缓冲改回旧稿。
- 正常保存仅在同一事务内退役相同 actor、目标及基线的缓冲。写入失败连同缓冲状态一起回滚。原正文、不可变历史和未匹配缓冲保留。
- list_creative_drafts 校验 JSON、哈希、目标归属、原生 stage Operation/Receipt、actor 与基线。陈旧基线可读、可另存；活动目标可显式丢弃，但不可直接覆盖现稿。
- resolve_creative_draft 的恢复在一个事务中追加 pre_restore/post_restore、保存正文、写入命令收据并消费缓冲。引用变体仍须明确的 COW 才能恢复。丢弃仅终结缓冲，不改正文或历史。
- screenplay_history 按原生 DocumentItem/Block 身份、精确内容、哈希、作用域与已闭合的事务读取；restore_screenplay 创建新 placement/block 与 pre/post Revision，不回滚后来的历史。陈旧恢复收据不能覆盖后来正文。
- 若目标/Work/Node 已软删除，D10 禁止新建该目标的 EditSession。因此该类缓冲只读保留/允许另存，不伪造其它目标来写“丢弃”操作。未来删除后清理需要单独设计。

ProjectView.creativeDrafts 用于打开项目后的显式恢复提示。Tauri 新增 list/stage/resolve_creative_draft、screenplay_history、restore_screenplay；前端接线在后续独立提交中完成。

验证仅使用合成 SQLite；Linux 验证不代替 Windows 文件句柄、WebView2、真实输入法、强杀与关窗验收。
