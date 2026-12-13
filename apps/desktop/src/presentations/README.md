# D04 事件呈现、激励事件与 D02 场景关联

状态：review。基于 e52a98b；019 脚本由主控统一注册，未更改已冻结的迁移或普通开发项目的 ledger。

## 原生契约

- `read_story_usage({projectId,documentId})` 返回独立的 live `UsageCatalog`。Document 是活动编辑上下文，事实由 Project/Work/Node/正式使用关系拥有。019 之前返回 `available:false`，不把空投影视为已保存的用户事实。
- `mutate_story_usage({request})` 接受 projectId/documentId/expectedSnapshot/commandId/action；返回 `{catalog,recordId}`。事务内检查实际身份、活动 EWL/CWL、同项目同作品、节点和行版本；项目 catalog token 与 Work revision 在同一事务更新。
- action 见 types.ts：呈现和场景人物均为创建/编辑/明确终止/恢复；激励事件为保存/归档/恢复。编辑不能改派呈现的 event/work/node/EWL；同事件同节点允许多个呈现，逐条保留 ID。CWL 关联在节点内防重复。视角/主角只要求同项目活动人物，不自动制造人物的作品使用。
- Command::commit_scoped 写闭合编辑会话、真实 target_type/target_id、回执与 D10 `vss.story_usage_history.v1` before/after 记录快照。重放校验 immutable snapshot hash、receipt/forward/transaction 绑定，返回最新 catalog。提交后身份验证失败返回 MIGRATION_COMMIT_UNKNOWN，重试复用原标识。
- 正式关联是唯一权威。场卡 fields 的 characterIds/eventIds 是读模型集合，保存时核对当前正式记录；不在节点 metadata 建立第二份权威。多个呈现只在标签/检索投影去重，不合并、重派或删除源记录。
- catalog 独立于 StructureView、旧 D02 摘要与历史封印。场序内存 token 组合骨架和 catalog token；正式关联变更与场卡变更后分别重读。归档节点保留原关联，清理可明确终止；恢复重新验证依赖。解除 EWL/CWL 和归档规范人物/事件有有效依赖保护。

## UI 接入

`StoryUsagePanel` 用 eventId 显示事件下所有作品/节点的呈现和激励事件；用 nodeId 显示场景呈现及正式人物。可传独立 catalog/onCatalog，由宿主同步刷新骨架；未传则自读。`onProtectedChange` 在表单存续期间阻止替换/关闭宿主。EventWorkspace 与 StructureWorkspace 已接入；main.tsx 未改。

新建呈现选择活动 EventWorkLink 和同作品真实节点。既有绑定只读。归档/终止和恢复都有明确操作。冲突保留输入，重新读取后展示最新记录供对照，再以最新版本显式保存；未知提交锁定输入并重用原请求核对，关闭有丢弃确认。普通场卡的标签只读，逐条管理在正式关联面板。

## 验证与范围

所有数据合成。`cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml` 末轮 44 passed/2 ignored（两个交互 transport 随后均由 Chromium 显式驱动）；新增 8 组真实 SQLite 验证事务失败回滚、重复呈现、保存重开、D10 实际目标与损坏重放、跨项目/作品、活动使用依赖、不可改派、节点归档保留、019 DDL 原子回滚和旧骨架历史。

从 apps/desktop 执行 `node tests/presentations-flow.mjs`：独立测试进程通过固定命令白名单驱动实际 Rust 服务和临时 SQLite，Chromium 使用真实 React invoke 适配器。覆盖双呈现、激励档案、取消继续编辑、人物关联、场卡保存重开、响应丢失回执重试、并发版本对照与保留输入。不会接收路径或 SQL。普通 studio harness 另保留已注册开发谱系校验。

Windows Tauri 进程/窗口事件、NTFS 句柄、签名安装包仍需 Windows 验证。本轮 Linux Chromium + Rust/SQLite 证据不代表这些门禁。没有升级或新增主依赖。

最终前端验证：`pnpm typecheck`、`pnpm test`（32 文件 / 243 tests）、`pnpm build` 均通过；`node tests/events-flow.mjs`、`node tests/story-workspace-flow.mjs`（完整 Studio 两组）、`node tests/studio-sqlite.mjs`（注册 schema12，20 请求）通过。专属呈现 Chromium 为 27 原生请求，含窄屏无横向溢出。
