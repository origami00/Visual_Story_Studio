# 高级历史与保全只读入口整合

状态：review；VSS C02/D02。基线 0f981bc，合入 503faea（保全检查器）与 999fd4d（高级合并）。仅 apps/desktop；未改迁移、主依赖、workflow 或 Windows candidate。

本机项目中心可为已登记项目打开独立保全检查器。登记来源摘要与 native picker 读取能力分开验证；不将副本安装到 writer，不授予可写绑定。五条 recovery_copy_* 命令已注册，仍只做核验、读取与用户确认后的独立 TXT 另存。详见 RECOVERY_COPY_INSPECTION.md。

文稿菜单进入小说高级合并；已保存的自有变体从变体页进入。合并与保全检查均按需加载，保留作品限定的剧本目录及原有故事/视觉入口。剧本沿用逐元素持久化与整本文档追加式恢复，不将其当成小说字符串合并。

重放核对当前真实 Document/Variant ID 与编辑器类型；普通正文目标及 scoped document 必须仍活跃。首次普通提交同样拒绝 archived document。封存的剧本/变体历史也核验原始 Session 的编辑器类型；损坏或旧错误类型记录保持原字节并拒绝误用。没有重写收据、历史或登记来“修复”身份。

正文合并复用既有批注锚点调整；引用文本变化时，在同一事务保留批注并标为孤立。现有旧稿、增量链、合并前/后快照和追加恢复保留。组合测试夹具通过本版真实迁移创建，骨架节点使用已分配给作品的模板，不绕过组合约束。

NativeScreenplay.tsx 与 0f981bc 相同，保留 3490816：加载历史时立即清空旧列表和旧选择，刷新失败不会留下旧的恢复按钮。真实 Studio 回归继续覆盖该行为。

实际验证：

- pnpm typecheck、pnpm test：421/421；Vite build 通过，合并与保全页生成独立 chunk。
- 相同源模块的 portable Rust 核心：134 passed、5 ignored。交互 transport 按设计忽略于普通核心，单独由 Chromium 驱动。
- studio-advanced.mjs：真实 React + Rust + SQLite，schema 21，44 次请求。覆盖命名基线、非重叠合并、原生完整预览、提交响应丢失后的同键重试、关闭数据库重开、旧命名稿追加恢复及再次重开。
- studio-creative.mjs：同样真实服务，schema 21，78 次请求。覆盖剧本历史加载与失败保护、未提交草稿恢复、正文保全、派生谱系冲突自定义、合并前/后历史与实际重开，源变体不变。
- Windows GNU 全目标严格 Clippy（-D warnings，无 dead_code 排除）与 cargo fmt --check 通过。

Linux Studio 的 stdio transport 只接合成项目和固定命令，产品没有该入口。可用外部 VSS_SERVICE_RUNNER 指向 portable probe；未设置时维持原有 Cargo 测试路径。Windows/NTFS 实际运行、原生 picker、WebView2 输入法和断电场景仍待独立实机证据；交叉编译与 Linux SQLite 不替代这些验证。
