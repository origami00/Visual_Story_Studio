# P0-06 · 剧本与变体恢复

状态：review。使用冻结 D10 schema 004 的 save_checkpoints（document/content_variant）及真实 typed EditSession，不增加表，不修改迁移，不借用其它文档。原生服务沿用绑定 actor/environment 和 CommandReceipt。

原生阶段：

- stage_creative_draft 只保存未提交缓冲及其摘要、基线修订/正文摘要，记录独立命令收据；不改正文，不新增 Revision。每目标只有一个活动槽，后来的已确认缓冲更新同槽，旧 stage 重放不会把新缓冲改回旧稿。
- 正常保存仅在同一事务内退役相同 actor、目标及基线的缓冲。写入失败连同缓冲状态一起回滚。原正文、不可变历史和未匹配缓冲保留。
- list_creative_drafts 校验 JSON、哈希、目标归属、原生 stage Operation/Receipt、actor 与基线。陈旧基线可读、可另存；活动目标可显式丢弃，但不可直接覆盖现稿。
- resolve_creative_draft 的恢复在一个事务中追加 pre_restore/post_restore、保存正文、写入命令收据并消费缓冲。引用变体仍须明确的 COW 才能恢复。丢弃仅终结缓冲，不改正文或历史。
- screenplay_history 按原生 DocumentItem/Block 身份、精确内容、哈希、作用域与已闭合的事务读取；restore_screenplay 创建新 placement/block 与 pre/post Revision，不回滚后来的历史。陈旧恢复收据不能覆盖后来正文。
- 若目标/Work/Node 已软删除，D10 禁止新建该目标的 EditSession。因此该类缓冲只读保留/允许另存，不伪造其它目标来写“丢弃”操作。未来删除后清理需要单独设计。

ProjectView.creativeDrafts 用于打开项目后的显式恢复提示。Tauri 新增 list/stage/resolve_creative_draft、screenplay_history、restore_screenplay；前端已通过独立适配器接入项目打开的恢复提示、600ms 闲置缓冲、保存前缓冲、关闭/切换清理，以及剧本历史弹窗。

验证仅使用合成 SQLite；Linux 验证不代替 Windows 文件句柄、WebView2、真实输入法、强杀与关窗验收。


前端恢复队列按编辑 lease 串行发送，不在浏览器持久化正文。离开时等待已派发暂存，再核销当前目标/基线缓冲，并停止旧 lease 后续暂存。保存结果不明时，改稿先只读核对旧命令，再用已确认基线暂存；无法核对则保留输入与原缓冲。剧本暂存期间的新展示键仍可作为在途来源，失败后按未提交来源归一，不混作原生块 ID。

启动提示允许结构完整的 JSON 文本另存、明确追加恢复、二次确认丢弃或保留记录后返回项目库。剧本历史恢复用固定命令 ID 重试未知提交，恢复期间的原生关窗延后至结果确认；只在恢复成功后创建新的编辑 lease，不按普通保存修订号重挂编辑器。

已运行：统一 `test-core` 31/31；`pnpm typecheck`；`pnpm test` 186/186；两份合成宿主的显式 TypeScript 检查；`node tests/variants-flow.mjs` 与 `node tests/recovery-flow.mjs`；`pnpm build`。恢复渲染流程覆盖原生适配器暂存后模拟重新打开、显式恢复、历史提交回执丢失/固定键重试、延后关窗和明确丢弃后缓冲核销。此处“模拟重新打开”是 Linux Chromium/合成 IPC，不是 Windows 实机崩溃/进程强杀验证。
