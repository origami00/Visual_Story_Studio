# 第九 / 三十三批：已保存稿谱系浏览

状态：review。基线 567154533cec695fa50988eacf4bb40a997cbebc；角色 VSS C02/D02。

正文变体中的「派生谱系与对照」读取受信主窗口现有 `list_variants(projectId, workId)`。Project 服务已将整个目录读取包在单次 SQLite 读事务中；本批没有新增原生命令、DDL、依赖或外部入口接线。工具固定当前编辑变体的项目、作品、故事节点及变体 ID，标明当前节点，展示多级祖先、跨节点后续派生和所选端点的关系。

只有 derived_from / copied_from / translated_from 参与有向祖先遍历。references / alternative_to 只显示关系；剧本和当前不可读的保留端点不提供小说正文，也不猜测归属。现有冻结关系没有精确来源 revision ID，所以对比明确显示「当前已保存稿」，不能当作派生发生时的来源快照或三方合并基线。需要确认历史基线和追加式合并时继续使用已有高级版本工具。

对照直接复用 HistoryCompare 的 Worker 差异、Unicode / 混合行尾保全、分页、预算退化、差异按钮与 F7 / Shift+F7。没有另一套差异算法。只读工具不接受编辑器草稿、不调用正文保存或恢复；返回时保留原编辑器会话、未保存输入和乐观锁。再次打开或重新核验从原生服务重新读取；核验开始先清空旧目录、选择和对照，失败不回填旧对象。卸载后到达的旧结果被忽略。原生关闭请求退出工具后继续通过原编辑器的未保存输入护栏。

上限：2048 个可读变体/剧本、8192 条关系、每个方向最多 256 个可见可达端点。迭代遍历不使用递归，检测包括不可读端点的派生环。重复节点 / 变体 / 关系、未知关系、错误范围或修订、当前稿移位 / 缺失、越界均失败关闭。模型不复制正文字符串，也不修改传入目录。该边界只限制谱系浏览，不裁剪数据库历史。

验证记录见本任务提交报告；专属入口 `tests/studio-variant-lineage.mjs` 使用真实 Chromium 和 Rust / SQLite 合成项目，包含多级派生、祖稿后续保存、差异定位、刷新失败、未保存输入保留、重开及原生关闭。原生 `variants::lineage_tests` 验证三层跨节点派生、当前已保存正文、读取不写入、全部历史快照及摘要原字节保留、错误项目 / 作品拒绝及只读重开。Linux 验证不代表 Windows 真机、WebView2、NTFS、IME 或原生选择器验收。

## 本机验证（2026-12-13）

- `pnpm test src/variants/lineage.test.ts src/HistoryCompare.test.ts src/historyDiff.test.ts`：43 / 43（其中新增谱系 14 项）。
- `cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml variants:: -- --nocapture`：9 / 9，包含新增跨节点三层谱系只读重开测试。
- `node tests/studio-variant-lineage.mjs`：真实 Linux Chromium + 本树新编译的 Rust / SQLite 测试服务，Development schema 27，60 次原生命令，正常退出并完成服务端关闭完整性检查。覆盖三种派生边、祖稿后续保存、F7、失败刷新清空、只读期间无正文保存命令、未保存草稿和独立文稿保留、磁盘重开、组合输入期间阻止切换以及原生关闭。
- `pnpm typecheck`、`pnpm build`、`cargo fmt --check`、`git diff --check`：通过。未重复执行全量测试或 Windows 构建。

进入工具保留打开时的关闭计数，避免加载期间漏掉新的原生关闭请求；组合输入和未决保存期间不进入工具。目录仍使用现有全作品读取接口，并非分页正文服务；超过上述谱系数量预算会拒绝浏览。若需突破预算，应另行扩展受信读取接口，不通过截断、假造正文或修改历史来绕过。
