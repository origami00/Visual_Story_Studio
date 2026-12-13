# 第 33 批 Studio 历史归档整合

状态：review。任务 P0-06 / 第 33 批，VSS C02/D02。独立分支 `codex/vss-history-studio-cloud-20261213`，以 `606253b15795eda335caec9f84c4e249ceaf521c` 为起点，合入原历史包头 `225dc5d77e29e2cf91d7d12e512135bf6c70b931`。原历史包分支保留。本批仅改 `apps/desktop`，不推送、不创建 PR、不触发 Actions。

沿用 [HISTORY_PACK.md](HISTORY_PACK.md) 的冻结依据、原生只读 capability 和独立副本权限边界。归档端口仍只授权 `main` 窗口；606253b 的辅助窗口命令白名单保持不变。没有取得删除/裁剪历史的保留政策；本批不修改既有 Revision、Operation、Receipt、恢复缓冲、迁移或项目登记。归档仍不能成为写会话、恢复激活或另一业务数据库。

## 格式与完整性

容器帧仍是 `VSSHPK1\n`、展开长度、SHA-256 与单个 zlib 流；新清单 schema 为 `vss.history-pack.v2`。读取器兼容当前预算内的 v1，原分支继续保留原实现。v1 不能携带新增组稿编排或 v2 限制说明，不能冒充节点剧本。未知/损坏的所选格式直接拒绝；未选的父链与同事务关联版本保留原始快照，不扁平化为正文。

| 实际目标 | 保存与展示 | 不能推断的内容 |
| --- | --- | --- |
| 小说文稿 | 原章节快照、逐段正文、原始事务证据 | 没有完整历史批注快照 |
| 节点小说变体 | 原聚合、正文及直接 VariantRelation | 未记载的其他变体版本 |
| 独立剧本 | 原聚合、行顺序、不透明 Line.key | 未记录的其他目标 |
| 节点剧本 | 原 nodeLinks、variantRevision、原生 item/block ID、关系行、次操作与主收据 | 来源正文当时未记录的特定版本摘要 |
| 跨版本组稿 | 原不可变编排、重复来源出现顺序、链接与来源 ID | 当时的来源正文；从不读取现稿充当历史正文 |

节点剧本预恢复检查点的同事务 `screenplay.variant_content` 可指向新追加的恢复后聚合；归档收集该聚合及其父链，保留主收据、operation group/session 与关系证据；引用的聚合必须确实属于该事务，不能以父链中的旧事务版本替代。界面把未选版本标为“关联证据”，不会把所有关联行误称为父版本。

批注是独立实体。归档只保留所选检查点创建事务中真实存在的批注操作原始 JSON；已知 create/edit/status/reattach/anchor_adjust 按原生 Stored/Anchor 规则核验，未知操作拒绝。后续批注编辑不会被回填到旧检查点。界面明确提示不能作为完整历史批注视图。

来源预检绑定真实 Project、Work、实际文稿类型与 ID；节点归属交给现有变体/剧本服务再次核验。组稿只能使用 assembly 目标；不得把组稿假称小说。重开包只证明内部校验通过，只有重新读取当前登记项目原始版本和对应事务证据逐项一致，才报告来源一致。所有原数据库历史字节保留。

## 时间与内存预算

选择最多 64 版本，全部父链与同事务关联版本最多 256；证据最多 8192 行、每行 64 列。字典最多 262144 键、唯一文本 64 MiB、展开 JSON 64 MiB、逻辑文本引用展开 128 MiB、压缩文件 32 MiB。正文投影全部版本合计最多 20000 单元；组稿当前项数与历史快照总数/字节也先做 SQL 预算预检。达到上限拒绝，不截断正文、父链或证据。

在构造通用 JSON 树前进行无树分配的 serde 扫描，每份 JSON 最多 2000000 节点，使用 serde 默认递归上限；关键数组与字典在反序列化时限制，拒绝十万列、过量元数据和重复字典键。构建、编码、解码、验证各有 30 秒协作预算并检查取消。单次 OS/SQLite 调用不能被该预算抢占；这不是操作系统硬截止或 RSS 配额。完整管线可包含多个阶段，不能宣称总耗时低于 30 秒。

Linux 独立合成 debug 服务进程（31 个所选检查点，132 条证据）实测：JSON 4897119 B，压缩包 100791 B；build 7887 ms、encode 6370 ms、decode 2735 ms、compare 8303 ms。进程含 fixture 准备总耗时 50480 ms，`wait4` 最大 RSS 57120 KiB（约 55.8 MiB），低于测试断言 512 MiB。此样本不能证明所有合法极限输入的 RSS；现有字节/节点预算才是可执行输入边界。测试含预取消、超时、过量元数据、损坏、截断、额外流、预算、未知格式与完整性拒绝。

## 接线与验证

高级版本页、剧本页、组稿页均懒加载同一归档面板；保存中/未保存组稿不能导出，退出等待归档在途任务结束并请求释放 capability；任务中手动关闭面板与原生退出请求分别排队，面板关闭不会提升为整个编辑器退出。切换或重新打开立即清除旧包、旧正文、旧比对；失败不能复活旧对象。真实 Studio stdio fixture 只替代原生选择器的合成位置，实际 Rust/SQLite 服务创建 artifact、从磁盘重开并核验。关闭意图用例在浏览器传输层暂缓 list 请求，尚未创建原生 Job，测试桥明确模拟无任务时 cancel 返回 false；不冒充 Windows 原生在途取消验证。`tests/windows-candidate.mjs` 已登记 `studio-history-pack.mjs`，未运行该 Windows 验收脚本，也未改 workflow。

本次已执行：

- 离线 frozen pnpm install、TypeScript 检查通过；前端 458 项测试通过。
- 原生 `history_pack::`：17 passed / 0 failed / 1 ignored；资源 oracle 单独显式执行通过。
- `studio-history-pack.mjs`：最终两段分别 35 与 51 次真实 schema 22 请求，共 86 次，覆盖小说、节点剧本、组稿、磁盘重开、来源比对、失败清空和原稿重开。

既有 Studio 路由回归也通过：`studio-node-script.mjs` 65 请求、`studio-assembly.mjs` 59 请求、`studio-advanced.mjs` 44 请求。最终前端 typecheck / 458 项测试 / build 均通过；关闭意图区分已包含在最新 86 请求回归中。`cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --tests`：228 passed / 0 failed / 12 ignored（240 项，新增跨事务引用加固前的完整基线）。最终跨事务引用加固后，全部历史包用例再编译执行：17 passed / 0 failed / 1 ignored；最新服务的资源 oracle 也已单独通过。最终 `cargo fmt -- --check` 与 `git diff --check` 通过。Windows GNU strict Clippy 在独占缓存执行，实际未通过：本批 `history_pack.rs` 的 collapsible_match 已按建议改为等价 match guard；另一条为未改动的 606253b 基线 `narrative_diagnostics.rs:135` too_many_arguments。主控确认其已验证修复 `d450180`，要求不为此基线重复整轮，由主控整合后统一复验。本分支未合入该无关修复、未加 lint allow，不能把这轮交叉检查报告为通过。

Linux 核心与 Chromium 证据不能替代 Windows MSVC/WebView/NTFS/选择器/句柄竞态/断电验收；Windows 文件 pin/TTL/文件预算用例仅可交叉编译，不计为执行通过。若要提供完整历史批注、组稿当时正文、包写回或库内历史压缩，须先取得明确保留/采集/恢复契约及批准设计，再追加版本化能力，不得追溯伪造旧快照。
