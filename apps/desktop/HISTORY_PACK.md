# 第 33 批历史归档副本

本文记录原分支 `codex/vss-history-pack-cloud-20261213` 的 `225dc5d` 交付范围与当时验证，后续节点剧本、批注证据、组稿和资源预算兼容以 [HISTORY_STUDIO.md](HISTORY_STUDIO.md) 为准。

状态：review。任务 P0-06 / 第 33 批，VSS C02/D02。以高级历史整合头 23a7fe5 为起点；本批只增加独立历史归档副本，不改变数据库历史保留策略。

冻结依据：全局架构 V1.1-Frozen §13.3 的 D03 历史行规定“仅按明确历史保留政策压缩/清理，不得破坏审计链”；D10 详细设计 V0.2 §2 要求恢复追加新 Revision、不覆盖后续历史，§9 规定导出历史须尊重保留政策；D10 物理规范 V0.3 将 revisions / command_receipts 定义为 append-only。本仓库没有可据以裁剪现有历史的明确政策。本批不更新、删除、重写 Revision、EditOperation、Session、Receipt、恢复缓冲、snapshot_ref 或任何迁移；不会 VACUUM、建立历史数据库或提供包内写回/激活。

- [冻结全局架构](https://chatgpt.com/space/page_7059699c173081918493ef64e73249da)
- [冻结字典](https://chatgpt.com/space/page_d1fa59635c688191a010629a67db2d21)
- [D10 详细设计 V0.2](https://chatgpt.com/space/page_047afe6b0d2081919088e0667cc8b474)
- [D10 物理规范 V0.3](https://chatgpt.com/space/page_34d7321f3a308191a304ae1377d8d868)

## 范围与契约

高级版本页新增“历史归档副本”，支持小说正文和节点正文变体的不可变检查点。原生服务也能验证独立剧本聚合检查点；没有新增剧本编辑入口。已只读核对主控 fb2f475：节点剧本 vss.node_screenplay_snapshot.v1 不在本包所选版本的支持列表，明确返回 HISTORY_PACK_UNSUPPORTED；不能仅因新版 screenplay_history::history_version 可读就扁平化接受。支持节点格式需另行加入 nodeLinks / variantRevision、次操作与主收据绑定及关系证据的完整契约。用户明确选择最多 64 个检查点，原生在同一个 SQLite 读事务中核验实际 Project / Work / Document 或 Node / Variant 归属、正文类型、快照与对应历史事务，随后沿原始 parent_revision_id 收集同一目标的全部父链，最多 256 个版本。父链不完整、错误归属、未验证 hash、外部 snapshot_ref 或不支持的选中快照拒绝导出，不猜测、不截断。

归档复制 revisions 原始列值，以及这些版本创建事务中的 edit_operations、command_receipts、closed edit_sessions；变体还复制其直接相连的 VariantRelation 原始行。原始 TEXT（包括快照 JSON、operation / inverse JSON、Receipt result JSON）按 UTF-8 原字节内容保留，不重新格式化为新的业务快照。INTEGER 与 NULL 保留类型，拒绝浮点/BLOB 和 JCS 安全整数之外的值。活动 Session / 租约不导出。操作、主收据、事务、Session、编辑器类型和目标的关联再次检查。

这是所选不可变检查点与父链/创建事务证据的副本，不是整个项目备份。不会收集两个检查点之间的全部增量、未提交恢复缓冲、全部资源文件或其他文稿。父链中非所选版本完整保留原始快照与来源摘要，界面仅显示其元数据，不将未知快照猜成正文。没有设置自动归档、保留期或清理任务。

## 文件格式与边界

新文件扩展名为 `.vsshist`。格式 v1：8 字节 `VSSHPK1\n` 标识、u64 little-endian 展开清单字节数、32 字节展开清单 SHA-256，再接一个完整的 zlib 流。清单使用严格 JCS JSON，带 schema/environment/Project/目标、所选 IDs、版本 ID/编号/父 ID/源快照摘要/原始行摘要、原始列值证据，以及 SHA-256 内容寻址的文本字典。共享字符串只存一次，再压缩整个清单。原生采用已锁定的 flate2 =1.1.11、现有 rust_backend；仅增加直接依赖边，没有版本升级或新系统依赖。

上限：压缩文件 32 MiB；展开 JSON 和唯一字符串各 64 MiB；引用展开的逻辑文本字段合计 128 MiB；8192 条证据；单个版本最多 20000 个正文单元。解码逐块检查取消与输出预算，必须到达 StreamEnd、正确校验和、精确消费唯一流；附加字节、拼接流、截断、坏 hash、非规范 JSON、未知字段、重复版本/证据、缺失父链或内容字典、伪造正文投影均拒绝。没有文件解包、包内路径解析、SQLite 打开或 SQL 执行。

预览显示证据 TEXT 列值及正文投影的文本引用累计字节（API sourceBytes）、去重后唯一字符串字节、完整 JSON 字节与最终包字节；前者包含用于只读查看的正文投影，不冒充源数据库的单独字段占用。这些是明确口径，不能等同于 SQLite 文件占用，也不承诺每个小包都会节省空间。

## 原生文件权限与只读浏览

所有命令核验调用窗口。生成预览绑定原生 token 和全包摘要；显式确认后才打开原生保存目录选择器。发布前重新从当前登记项目生成并逐字节核对来源，重新核对 token 与目录身份。拒绝应用数据、项目目录及保全包目录。复用既有 export::disk 的 exclusive stage、sync、读回校验与 NTFS 不覆盖发布。相同 token 的响应丢失后，在同一原生选定目录仅当既有文件摘要完全一致时返回已有结果；不同字节从不覆盖。

打开历史包只能由原生文件选择器取得只读 capability。持有本地 NTFS FolderGuard 和禁止写入/删除共享的文件句柄；每次浏览或比对重新核对目录、普通文件和整个文件摘要。capability 有 30 分钟有效期，关闭面板释放，不成为项目登记、写会话或恢复许可。

重开后的“包内校验通过”只证明内部完整性，不是签名或来源认证。只有显式与真实当前登记项目重新读取的版本、父链、正文投影和对应原始事务证据一致时，才显示来源比对一致；其他项目/文稿可只读查看但不能借此取得编辑权限。剧本正文单元保留现有不透明 Line.key（并非数据库实体 UUID），数据库原生 placement/block ID 留在原始聚合中；共享只读检查器也改为按实际编辑器规则验证该 key。正文分页复用既有只读 UTF-16 服务，保留标量和 CRLF 边界以及原始行尾，不将渲染后的文本写回。选择/刷新开始即清除旧包、旧正文与旧比对，失败不能复活旧对象；在途关闭排队并请求取消。

## 验证

已执行：

- `pnpm --dir apps/desktop install --offline --frozen-lockfile`：通过。
- `pnpm --dir apps/desktop typecheck`、`pnpm --dir apps/desktop test`、`pnpm --dir apps/desktop build`：通过，428 项测试，归档工具独立懒加载。
- `cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml -- --check`：通过。
- 在独占目标缓存执行 Windows GNU `cargo clippy --locked --target x86_64-pc-windows-gnu --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets --no-deps -- -D warnings`：通过，无 dead_code 例外。新增两个 Windows 文件 pin / TTL / 文件预算测试仅编译，未执行。
- 主控外部 portable core（同一 worktree 的全部真实业务模块，无 Tauri 图形宿主）：146 passed / 0 failed / 5 ignored。新增 12 项归档用例覆盖小说、变体、独立剧本、不透明元素 key、父链与原始行、源 DB 零变更、压缩回环、损坏/截断/额外流/伪投影/缺收据/跨归属/展开预算及未知节点剧本格式拒绝；共享只读检查器覆盖不透明 key 与下一单元分页。
- `tests/studio-history-pack.mjs`：通过，真实 Studio React + Rust/SQLite schema 21，35 次请求；生成压缩 artifact、从磁盘重开、同项目原始版本/事务证据比对、逐段取文、失败刷新不能复活旧包、原稿重开不变和浏览器存储不含正文。使用本次已编译且时间戳覆盖所编译业务及测试模块的 portable 测试二进制运行 stdio fixture，避开共享 Cargo lock；OS 选择器由固定合成位置代替。

初轮测试发现的普通说明文本被误按 JSON 读取，以及流式解压 Finish 对输出缓冲的要求，均已修复并经上述回归验证；不会因此放宽完整 StreamEnd、校验和、hash 或预算检查。

仅合成资料，Linux 原生核心及 Chromium 路由测试不能替代 Windows NTFS、原生选择器、WebView 或断电验收。Windows MSVC 构建、真实原生选择/生成/重开、文件替换竞态与断电中断后的目录状态仍待独立 Windows 验证。

下一步升级条件：若要用包替代项目历史、进行库内压缩/删除或提供恢复写回，须先取得明确的历史保留政策与批准设计，定义审计/撤销/恢复闭包、版本兼容及可恢复发布协议，再实施单独审核的业务命令。本批不授予这些权限。
