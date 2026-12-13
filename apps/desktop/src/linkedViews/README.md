# UI-AT-05 同一正文会话的联动视图

依据 [UI 增量规范 V0.2 §7–8、§15](https://chatgpt.com/space/page_c44d65c8307881919e38c62c90541459) 与 `docs/development/P0-06-UI-02-WINDOW-CONTEXT-PROPOSAL.md`。在已有对照阅读区域显式启用“联动编辑当前章节”；保留唯一 script 布局类型，联动模式只属于运行时，不改布局数据格式。

所有视图连接同一个 Writer / Autosave / 原生保存入口。每处 Manuscript 拥有独立 DOM ref、选择与滚动，`writer.field` 仅指向活动视图。输入前重新核对项目、作品、精确 Document、Chapter、视图代次、业务 revision 和源正文。组词期间固定输入所有者；另一处不能夺取写入权。关闭联动区只解绑视图，共享正文仍在主会话中。切作品取消联动，切章或还原代次清除旧撤销记录。

启用联动后，各 textarea 的浏览器撤销历史不再是业务编辑来源。共享撤销/重做保留最多 64 项、4 MiB UTF-16 增量，键盘和 beforeinput historyUndo/historyRedo 均调用同一 Writer.change；IME 自身仍由输入法处理。视图卸载或被收纳会统一结束其组合输入：当前真实会话代次保留最后 DOM 输入，过期目标先清空活动 ref，再释放组合保护，避免 composition(false) 回读旧章节。关闭最后一个联动视图后，这个共享历史有意在当前 Document / Chapter / DOM 代次内继续使用，避免旧浏览器历史覆盖刚完成的联动修改。新原生 revision 冲突继续由原保存服务处理，不自动重基或覆盖磁盘；共享草稿留在原会话中，关窗仍需要现有保存/另存/放弃决策。

正文查找显示在活动编辑区。批注、提示任务和外部精确定位沿用 `writer.field`，不创建另一套选区来源。窄屏、专注只是投影活动视图，不更新持久布局。对照阅读部分仍只读，并在切换联动时保留其阅读选择。

验证：`pnpm exec vitest run src/linkedViews`；`node tests/studio-linked-view.mjs` 使用合成项目、真实 Rust/SQLite，覆盖双向编辑、共享撤销、独立选择/滚动、IME、查找/提示任务来源、窄屏/专注/区域关闭、切作品/重开与旧业务 revision 冲突。运行原生预热和 node 时应同在 apps/desktop，使用同一个 Cargo target，避免 Runner 的 PWD 指纹重复编译。Windows WebView2 与系统 IME 仍需本机验收。
