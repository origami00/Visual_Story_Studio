# P0-06-VARIANTS · 阶段一文档分派与剧本持久化

状态：review。D03 冻结字典 + ADR-007/008 专用 revision_subjects、ADR-009 收据、ADR-010 Work 归属。沿用 schema 004，不新增 DDL，不改变任何迁移字节。

- 一个 Work 可有多份活动文档。纯文本和剧本按明确的 Document.id 与类型分别读取；前端选择、更新和阅读位置按 documentId 区分。旧 Work 位置仅作兼容回退。
- catalog 检查每份活动文档的类型、格式、编辑器、组装模式、ID 与修订。不认识的文档停止读取，不筛掉后以部分正文覆盖。小说原有混合块与章节损坏检测仍生效。
- `create_screenplay(projectId,workId,title,commandId)`、`open_screenplay(projectId,documentId)`；保存/回执检查接收第十批的完整 SaveRequest。路径、actor 和 environment 不由渲染器授权，经过当前项目绑定。
- 剧本阶段一支持 custom standalone 文档。每个元素对应一个原生分配的 DocumentItem 和 typed ContentBlock，视图 key 仅为呈现键。Scene/Speech 不降级到纯文本；尚无 D04 人物实体的 schema 004 明确拒绝 characterId。
- 每次成功保存同一 BEGIN IMMEDIATE 中验证归属、修订、来源和现有全部块，追加新块、谱系、D10 聚合 Revision、可逆 EditOperation 和独立 CommandReceipt。旧块与旧正文保留；移除呈现不删除源内容。schema v1 识别不了的结构、引用、容器或损坏 JSON 拒绝写入。
- 同键同请求重放原结果；不同请求返回 IDEMPOTENCY_KEY_REUSED。桌面适配器在回应保存成功前再次检查当前修订和完整内容，过期收据不能把后来稿件标记已保存。check 是只读确认，无法确认时不返回 null。
- React 先等待小说保存/输入法结束再打开剧本，暂停小说命令，原生关闭请求转交剧本现有保存/放弃确认。剧本返回后按原文档 ID 重开；不在浏览器存储正文。

阶段一剧本自动保存为已提交文档，失败或未决稿件由窗口保留；后续已接原生恢复缓冲及剧本历史，见 CREATIVE_RECOVERY.md。文档引用写时复制、D04 人物联查和真实 Windows WebView2/关窗/IME 尚未验收。不可把 Linux 服务验证写作 Windows 原生验收。

Linux 验证：统一外部 `test-core`（同源 Rust 模块，真实 SQLite，排除 Tauri/Windows 句柄）；`pnpm typecheck`、`pnpm test`。夹具只使用合成数据。

## 阶段二：节点正文变体

状态：review。只为现存且 allow_text 的 StoryNode 提供 novel/plain_text 根段落变体；不创建故事树、不将独立小说文档迁成 Variant、不降级多块/容器/其它编辑器变体。没有节点时明确提示由故事结构入口建立。

- `list_variants(projectId,workId)` 返回明确 Work 下的节点、变体和谱系；`create_variant` 接受空白、独立复制、只读引用。创建使用节点 expectedRevision；复制/引用同时验证源 Variant 和 ContentBlock 修订，避免引用稿的源块已变而变体修订未变时静默复制新正文。
- `save_variant` 同时验证目标 Variant 和块修订。owned 更新其正文；reference 只有 copyOnWrite=true 才创建目标拥有的新块、替换 VariantItem，并追加 copy_on_write_from，绝不写源块。
- 派生采用 source→target，VariantRelation 的 derived_from/copied_from/translated_from 由既有 DAG 触发器保护；references 不强制 DAG。独立复制同时记录 ContentBlock copied_from。初始来源、当前编辑权、使用关系和谱系分别表达。
- `set_primary_variant` 需要目标、节点和旧 primary 的预期修订及身份；在一个事务中清除旧 primary、设定新 primary、更新节点修订、追加历史与同组命令日志。唯一索引继续保证每节点至多一个 primary。
- 每个变更有 variant-only EditSession、content_variant 目标 EditOperation、独立 CommandReceipt 和专用 revision_subjects 下的 Revision。扩展通用 Command 的目标分派，旧文档命令 digest/调用方式保持兼容。
- `variant_history` 只返回哈希与作用域检查通过的快照。正文恢复明确只恢复文本，创建 pre_restore/post_restore，保留后续历史与当前稿；不会借正文历史回滚节点、primary 或文档呈现。引用稿的历史恢复仍须显式 COW。
- `check_variant_save` 是只读回执检查。前端保存失联后保留同一不可变请求；改稿时先核对旧请求，确认未提交才退役，已提交则用确认后的基线保存新稿，无法确认继续保护窗口。返回保存成功前验证身份、修订、文本和 COW 归属。
- React 工作区先保存小说，再以项目/Work/节点/Variant 身份编辑；切换和原生关窗均检查正文、未决写入、新建名称和输入法状态。明确放弃需二次确认，另存不会清除脏标记。切换重新从原生读取，避免把未决操作前的目录缓存当成磁盘现稿。

尚未实现：Variant 归档/删除、容器与多块变体编辑、跨 Work 派生、文档混合呈现与引用装配 UI。未提交变体恢复缓冲在后续恢复阶段实现，见 CREATIVE_RECOVERY.md。保留现有实体和文档不受影响；上述能力不以已实现宣称。Windows WebView2/真实 IME/文件句柄与原生关闭验收仍待 Windows 隔离合成项目。

阶段二已运行：`test-core` 21/21（其中 7 项变体 SQLite 回归）；`pnpm typecheck`；`pnpm test` 181/181；`pnpm build`；专用合成宿主 TypeScript 检查与 `node tests/variants-flow.mjs` 通过。该 React 流程覆盖丢回执后改稿、CRLF、引用 COW、关闭二次确认、合成 composition 事件和重开，仅为 Linux Chromium/合成 IPC，不代表 Windows 或真实 SQLite 前端联调验收。

## 小说正文保存失败后继续写作

P0-06-SAVE-RETRY · Development · 项目格式 028

- 写完立即按 Ctrl+S、切换文稿或关窗时，若首次保存因项目占用或写入错误被明确拒绝，磁盘正文保持原样。如果最后一次输入还没有确认暂存，应用会尝试暂存这份草稿。关窗受阻时会等你点「继续编辑」后再尝试。
- 暂存成功后仍需点「重试」或按 Ctrl+S 提交刚才保存失败的正文。取消输入法组词、回到相同稿件时不会自动重试。若写入期间另有新输入，继续编辑后会按正常节奏保存较新的稿件。
- 「草稿已暂存」只表示当前输入已写进恢复缓冲。若保存结果无法确认，应用会撤下这条提示，保留窗口和原请求。相同正文重试时复用命令编号。改写或撤回后先核对原请求，再从已确认的修订继续。核对失败时可另存副本，避免强制退出。
- 在 `apps/desktop` 运行 `node tests/studio-save-retry.mjs`，可用合成稿件验证输入法组词保护、拒写、重试、丢回执、重开和草稿恢复。设置 `VSS_STUDIO_DIST=1` 时先运行 `pnpm build`。浏览器模拟输入法与关窗事件，Rust 服务读写临时 SQLite 文件。Windows 系统输入法、窗口销毁和 NTFS 文件锁需另行实机验证。

## 逐份核对未保存的正文草稿

P0-06-DRAFT-INBOX · Development · 项目格式 028

- 打开项目时，单份草稿直接显示全文对照。多份草稿会列出作品、文稿、章节序号和可恢复状态。点选任意一份或用方向键切换，核对上次暂存的全文、磁盘正文和两者的版本。进度只计算本次打开后已核实处理完毕的份数。
- 同一文稿的章节共用版本号。恢复一章会推进该文稿的版本。若其他章节因此失去直接恢复条件，确认前会显示受影响的份数。可先返回对照，为需要的每一份选择「仅备份 TXT」。备份保留待处理草稿和磁盘正文。
- 「需另存」的草稿仍可逐份阅读。「另存 TXT 并移除草稿」在副本写出成功后移除选中项，「继续使用磁盘正文」经确认后直接移除选中项。两者都保留磁盘正文。「稍后处理」返回项目库，重开时重新读取尚未处理的草稿。
- 如果 TXT 已经写出，项目明确拒绝移除草稿，提示中会显示上次另存的路径。再次另存时需要重新选择目录，写出新副本后才会移除草稿。取消选择会保留草稿。
- 应用以项目、作品、文稿、章节、暂存编号与摘要、草稿基线和当前版本核对选择。每次处理后重读项目，核对正文和其余草稿，才允许处理下一份。提交结果无法确认时，「重试原操作」沿用同一命令编号和已确认的副本路径。也可选择稍后重新打开核对。正文草稿核对结束后，继续处理项目中其他类型的待恢复草稿。
- 在 `apps/desktop` 下运行 `pnpm test src/draftRecovery.test.ts` 和 `node tests/studio-draft-inbox.mjs`。设置 `VSS_STUDIO_DIST=1` 时先运行 `pnpm build`。合成项目覆盖同名章节、多文稿、版本联动、事务回滚、丢失回执和重开。测试通过 Rust 服务读写临时 SQLite，模拟 TXT 另存和部分通信故障。Windows 原生目录选择和实际副本写入仍需实机验证。
