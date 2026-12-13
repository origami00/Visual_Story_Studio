# P0-06-ANNOTATIONS / D02、E01

状态 `review`。本轮基于 `da02125`，接收 `8305a7d` 的书签、批注、段落导航界面。规范为 Frozen V1.1 实体字典 §4.11、SQL 专项 §10、ADR-008/009/010：Comment 当前采用有真实 Document FK 的专用目标范围；ContentAnchor 绑定实际 ContentBlock 与 DocumentItem，偏移仅辅助，上下文和正文指纹共同校验。不使用 `revision_subjects` 或全局 EntityRegistry。

新增 `013_annotations.sql`，由主控登记完整迁移链及摘要；保留所有既有迁移字节。服务不执行 DDL，不隐式升级。不含已登记 013 时，正文旧功能照常工作，批注入口明确提示升级；表仅部分存在或摘要不匹配时停止读写。迁移包含专用表、同 Project/Document/Block 约束、版本冲突与身份保护、保留批注而非物理删除的约束。

原生列表和变更均使用当前活动 Project 的本机绑定，作者取原生主体，Work/Document/章节与预期文档 revision 由 SQLite 重新验证。创建、编辑、状态和重新定位使用独立批注 revision、ADR-009 幂等键、同事务收据。批注命令的实际历史目标为 `comment`，Document 仅作为 EditSession 上下文。单章普通保存、跨章替换和历史恢复共用 `Command::record_mapped` 的锚点更新入口。跨章服务提供可信字面替换依据，保留重复正文中未改动的锚点；普通保存只对可证明的偏移移动或唯一完整上下文重新定位，其他情况标记 orphaned。结构/COW 换块不自动转移到另一章或另一个块。重新定位必须显式提交新选区。

自动调整更新批注/锚点并追加 `source=system`、`target_type=comment` 的附加 EditOperation；与原主保存共享 session、transaction、group，序号从 2 起，`command_id=NULL`。主收据与原正文增量格式保持不变，历史和写作统计通过既有主命令关联排除附加操作。任何附加写入失败会回滚整个正文/跨章事务。

Linux 实际验证使用隔离合成资料：原生 SQLite 服务测试覆盖保存重开、作者/范围/CAS/幂等冲突、混合换行与 Unicode、普通锚点位移/失效/明确重绑、结构换块失效、真实跨章事务的位移与回滚、主收据重放、历史保护版本预览及写作统计。测试直接在合成 004 数据库施加 013 SQL，验证业务服务；不冒充主控完整 001–013 迁移链或 Windows 文件身份验收。前端已通过类型检查、121 项逻辑测试和构建；原 UI 合成流程在系统 Chromium 通过，包括输入法/失败保存/重试/关闭保护、书签/笔记编辑与状态、明确重绑、段落跳转、读取失败和窄屏。

待主控：完整 013 迁移注册、shape/备份兼容与全链验证；Windows Tauri/WebView2 的真实保存重开、未保存/IME 关窗、文件身份保护；合并 `save.rs` 时保留其他模块的实际目标分派与已接受的 `commit_scoped`。当前单个 Document 最多完整读取 10000 个标记；大型正文、多标记的指纹与上下文扫描需要实机性能验证。


补充组合验证：`node tests/annotations-sqlite-ui.mjs` 在系统 Chromium 使用完整 Studio、原 AnnotationApi 和同一 Rust/SQLite 业务服务通过书签/笔记创建、真实连接关闭重开与 React 重载、普通正文保存、真实跨章替换锚点调整、第二次重开及浏览器偏好隐私检查。适配器仅存在于显式 ignored Rust 测试中，由该脚本驱动；不提供应用入口、不接受用户项目路径、不替代 Windows 准入。上下文唯一性检测包含重叠匹配；无法证明唯一时保留 orphaned，不能用非重叠查找的计数猜测位置。


最终本树验证：`test-core` 26/26 通过（另 1 个 stdio bridge 默认 ignored，由上述 SQLite+React 脚本显式驱动并通过）；其中批注测试 6/6，覆盖重叠上下文、第二章附加操作失败的整批回滚、替换后真实历史恢复及恢复后写作统计读取。`pnpm typecheck`、`pnpm test` 121/121、`pnpm build`、`node tests/reader-annotations.mjs`、`node tests/annotations-sqlite-ui.mjs` 与 `git diff --check` 均实际通过。原 UI 流程只模拟服务响应；SQLite+React 流程使用真实数据库业务服务，两者不可当成 Windows WebView2 准入验收。
