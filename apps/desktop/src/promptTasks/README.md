# D03 提示任务界面

入口为文稿 → 生成提示任务，以及视图 → 提示任务记录。小说编辑器原生保存屏障完成后，才按当前 Project / Work / Document / Chapter 与真实修订号冻结 LF、UTF-16 选区。预览中的完整提示词与任务类型由作者编辑；保存后的记录只读，可复制，不发送或调度。

`usePromptTasks` 保留原文稿草稿模型，检查 IME、活动作用域和已挂载编辑器。对话框关闭前提示放弃草稿，未知保存结果锁定原请求并提供相同 commandId / payload 重试；常规失败保留作者输入。正文不会写入浏览器存储。打开历史不要求选区有效或在创建限额内。

目录请求用 epoch 防止保存前的旧快照覆盖已提交记录。创建回执核对任务作用域、选区、修订号、作者全文与类型，不接受不匹配回执。来源 changed / unavailable 仍可只读回顾和复制；准确定位只对 unchanged，重新读取目录与项目后逐一核对 Document、Chapter、修订、UTF-16 边界及原片段，拒绝按标题或相同词语猜测位置。

## 验证入口

- `pnpm exec vitest run src/promptTasks`：选区、Unicode、控制字符、历史入口、单次提交、未知回执原样重试、冻结文本、跨作用域与精确定位。
- `node tests/studio-prompt-task.mjs`：真实 Studio → Rust → SQLite，使用 timelines 合成 fixture；包含 IME、保存屏障、草稿关闭保护、旧目录晚到、丢回执重试、复制、定位、双作品隔离、关闭重开和来源改变后只读回顾。

独立验证合并原生基线 3779cf3（含 025 / 026），界面没有新增原生实现、迁移或依赖。Linux Chromium 的验证不能替代 Windows WebView2、系统剪贴板与桌面关窗验收。
