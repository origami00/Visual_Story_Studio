# 正式资料继承与实施边界核对

- 任务：INT-001-SRC
- 主责岗位：A02 系统架构师（资料核对）
- 状态：review
- 核对日期：2026-11-15（Asia/Shanghai）
- 分支：`codex/source-audit`
- 起点提交：`9868b68e078ff526bd1138b8be1778221dd4a696`
- 允许路径：`docs/development/audits/2026-11-15-source-audit.md`
- 范围：主应用正式逻辑架构、实体字典、SQL 专项、D10 物理规范、MigrationRunner 契约及其版本继承。Dashboard、GitHub 实况与 Windows 工具链由主控及其他专项报告负责。

## 1. 结论与执行边界

**本轮后续裁决：** 本报告形成后，用户明确选择 A，批准 ADR-010：所有 Document 属于一个 Work，可独立于故事骨架。SRC-02 的架构待决策已解除，下面保留发现时的原始审查记录；实现/迁移验证仍未执行。有效决定见 [ADR-010](../ADR-010-DOCUMENT-WORK-SCOPE.md)。

主应用应继续继承 V1.1 冻结逻辑架构、已批准 ADR 与后续生效修订。已存在的 P0/D10 SQL 验证结果是固定源码和迁移夹具的历史执行证据，不是当前仓库已拥有全量数据库、Rust 服务或可运行桌面应用的证据。

数据库技术主线的下一执行顺序为：工具链/依赖兼容审计与 Foundation 门禁 → 恢复并核验唯一 SQL/测试源码基线与 checksum → MigrationRunner → CommandService/CommandReceipt → Tauri Commands/CLI → 受控迁移恢复演练 → D04–D09 物理扩展。具体交付分支和入口仍由主控调度。Foundation 的审计、文档、隔离策略和受控试验可先推进，不以本次资料核对替代 FND-011 独立验收与人工批准。

已解决的历史文档差异按明确的继承/修订记录处理。Document 是否允许无 Work 归属仍存在需要架构负责人澄清的差异，见第 5 节；该差异只阻塞相应归属行为的实现，不阻塞本轮工程审计与路线图整理。

## 2. 完整阅读覆盖

通过 Pages 的 `read_page({page_id})` 无筛选读取完整正文，按返回的 canonical blocks 顺序读取；大页面分段显示并补读被工具输出截断的区段。字符数是各 Markdown block 以两个 LF 拼接后的 JavaScript 字符串长度，包含 Markdown 标记，不是中文汉字数或测试覆盖率。时间为服务端返回的 UTC 更新时间。以下 9 项均已完整阅读，未仅依据预览或搜索摘要作结论。

| # | 来源 | 返回更新时间 UTC | blocks | 字符数 | 版本/效力 |
|---|---|---|---:|---:|---|
| 1 | [Visual Story Studio｜核心数据模型与实体关系规范 V1.0](https://chatgpt.com/space/page_4aa2d815f9a481919321cdb170370981) | 2026-11-14T16:23:48.885821Z | 725 | 18542 | V1.0 初始基线，后续专项与 V1.1 对冲突处有继承规则 |
| 2 | [Visual Story Studio 全局数据架构与实体关系规范 V1.1（正式冻结版）](https://chatgpt.com/space/page_7059699c173081918493ef64e73249da) | 2026-11-14T17:57:12.073364Z | 432 | 34053 | V1.1-Frozen，含 ADR-007/008 正式修订附录 |
| 3 | [Visual Story Studio｜D01–D10 全量实体字典 V1.1（正式冻结版）](https://chatgpt.com/space/page_d1fa59635c688191a010629a67db2d21) | 2026-11-14T17:45:40.116384Z | 403 | 39490 | V1.1-Frozen-Entity-Catalog；物理实现未验收 |
| 4 | [Visual Story Studio｜故事骨架与文本内容系统详细设计规范 V1.0（最终修订稿）](https://chatgpt.com/space/page_1b38f4bc4318819191119b4bd339072c) | 2026-11-14T16:26:12.249435Z | 408 | 16505 | V1.0 最终修订稿；后续 SQL 专项有模型深化 |
| 5 | [故事骨架与文本内容系统 SQL 数据库结构设计 V1.0（Q1–Q4 修订版）](https://chatgpt.com/space/page_5d6e8328428881918d7ded1db1c10a91) | 2026-11-14T17:37:19.310481Z | 499 | 35675 | V1.0 Q1–Q4 修订版；含多轮历史实施附录 |
| 6 | [Visual Story Studio｜D10 物理数据库规范 V0.3（ADR-009 修订版）](https://chatgpt.com/space/page_34d7321f3a308191a304ae1377d8d868) | 2026-11-14T21:17:33.711543Z | 50 | 3947 | V0.3 当前 D10 物理实施规范 |
| 7 | [Visual Story Studio｜Rust MigrationRunner 实施契约 V0.1](https://chatgpt.com/space/page_a6ad739903f4819191623614a8bd9e9c) | 2026-11-14T21:21:49.513737Z | 95 | 8605 | V0.1 可交付开发契约，Rust 实际实现未开始 |
| 8 | [Visual Story Studio｜ADR-009 CommandReceipt 独立幂等收据](https://chatgpt.com/space/page_81d238e552fc8191a0ac0739dca244c0) | 2026-11-14T21:15:32.167163Z | 54 | 2552 | ADR-009 用户批准方案 A |
| 9 | [Visual Story Studio｜D10 物理模型与迁移候选差异审查 V0.1](https://chatgpt.com/space/page_7e6111305210819181df75752f94dd85) | 2026-11-14T21:09:17.483366Z | 41 | 4611 | V0.1 差异审查，部分待办已被后续 V0.3 覆盖 |

为澄清生效关系与源码证据，另完整阅读：

| 来源 | 返回更新时间 UTC | blocks | 字符数 | 用途 |
|---|---|---:|---:|---|
| [P0-02 源码恢复与 D10 迁移候选验证报告 V0.1](https://chatgpt.com/space/page_8e32a941b44481918ceb77db680e6b31) | 2026-11-14T21:03:03.859235Z | 37 | 2226 | 解释 33/43 基线差异、manifest 不匹配与恢复包 |
| [D10 历史、编辑会话与恢复事务详细设计](https://chatgpt.com/space/page_047afe6b0d2081919088e0667cc8b474) | 2026-11-14T17:58:31.496409Z | 126 | 12510 | 正文 V0.2；ADR-007/008 正式方案 A |

本报告未读取、下载或执行页面内 sandbox ZIP 的源码字节；不能把页面链接存在视为当前 Windows 已取得实施包。源码恢复的历史事实与本轮源码物化完成是两项不同事实。恢复报告已明确 Library 有源文件，不应因仓库缺失就要求用户重新上传。

## 3. 依据层次及已生效决策

1. **产品与领域基线：** V1.1 冻结规范及其实体字典；V1.0 用于理解历史和未被替代的原则，不从头重建模型。
2. **D03 模型深化：** 全局 V1.1 §2、§4–5 明确继承 SQL 专项的 Q1–Q4、关系决策和来源谱系；旧内容归属与呈现模型只保留历史意义。
3. **ADR-007/008：** 全局 V1.1 文末《架构决策修订附录｜2026-11-15 ADR-007/008 用户正式修订》明确附录优先于旧冻结正文对后续 D10 物理实现的约束。采用 Revision 专用 `revision_subjects`；V0.1 不建立全局 `entity_registry`；Comment、AssetLink 不得默认复用专用历史目录。无需再次询问方案选择，也不得直接改写原冻结正文。未来统一注册中心必须另行 ADR 与架构版本升级。
4. **ADR-009：** 独立 `command_receipts` 保存请求幂等收据，与实际业务修改/EditOperation 职责分离，采用方案 A。D10 V0.3 把 migration 002 + 003 定为当前物理测试基线。
5. **物理草案继承：** D10 早期 V0.2 独立 DDL 草案不能替换已测 migration 002，也不能混合执行。较早差异审查中“不新增独立收据表”的阶段性建议已由后续 ADR-009 覆盖。
6. **实施契约：** MigrationRunner 契约规定单连接事务、锁、一致性备份、版本/checksum、失败恢复和 MR-01–14；API async/sync 形态与 crate 版本仍要在兼容性审计后锁定。

冻结实体字典仍展示 EntityRegistry 旧 ADR、ER 边和待办；这是应由下一版整合修正的历史正文，不是重新引入全局 Registry 的授权。参照 [全局修订附录](https://chatgpt.com/space/page_7059699c173081918493ef64e73249da)、[D10 专项 §13](https://chatgpt.com/space/page_047afe6b0d2081919088e0667cc8b474)、[D10 V0.3](https://chatgpt.com/space/page_34d7321f3a308191a304ae1377d8d868)。

## 4. 必须写入统一路线图的设计不变量

| 范围 | 必须继承的规则 | 后续验证重点 |
|---|---|---|
| D01/D02 | Project 为系列 IP 根；多个 Work；模板属 Project；节点父子同 Work/模板且相邻层级；模板版本变化不静默重释节点 | 复合归属键、循环检测、子树移动、排序、软删/恢复顺序 |
| D03 | ContentBlock 的 origin 不可变、owner 受控可变；VariantItem 是使用；DocumentItem 是呈现实例；谱系独立 | 不把 origin 当 owner；引用默认只读、编辑 COW；同 Variant 不重复块；同文档允许重复呈现 |
| D03 文档 | Document 可脱离故事骨架；混合节点/正文版本；排序独立；删除呈现不删除源内容 | 自动/自定义切换预览；跨归属行为；多实体 revision 校验 |
| D03 编辑器 | 小说/剧本底层服务统一、编辑器独立；创作变体与 Revision 分离 | 自动保存、操作日志、历史检查点三分；失败不丢缓冲；恢复追加历史 |
| D04 | Project 级 StoryEvent + EventWorkLink；事实、呈现、时间、因果分离 | 同项目复合约束；事实改变时新建事件并追踪来源；合法因果环不可用 DAG 拒绝 |
| D05 | World/Timeline 分离；Timeline 普通父子限同 World；跨世界使用 TimelineTransfer | 自定义历法、未知/不可比较时间；Transfer 与 EventTime 作用域；闭环语义 |
| D06/D07 | Character/LoreEntity 为 Project 级身份；Work 显式使用与局部覆盖；规则三级继承并保留冲突 | 改编事实分歧新建规范身份；StateChange 可追溯；规则来源链和冲突列表 |
| D08 | CurveDefinition/Series/Point 分层；点显式指向父节点直接子节点；五级是模板能力而非硬编码限制 | 人工锁定值不得被自动汇总覆盖；同 Work 和量纲范围校验 |
| D09 | Asset 文件与元数据分离；同项目真实 FK 的分类型 Link；画布连线不改领域事实 | 项目内相对路径、符号链接逃逸、文件 hash、解除引用/删记录/删文件分离 |
| D10 | 配置与创作数据分层；RevisionSubject 只供历史；Session、Checkpoint、Operation、Revision 各司其职 | Project/Environment 隔离、只追加历史、事务原子性、崩溃恢复和保留策略 |
| 程序化操作 | Codex 经过 Rust 正式服务、权限和 expected_revision；不能直接写正式 SQLite | 同一服务驱动 Tauri/CLI；冲突不静默覆盖；有限命令面与可审计来源 |

上表依据 [V1.1 全局架构](https://chatgpt.com/space/page_7059699c173081918493ef64e73249da)、[冻结字典](https://chatgpt.com/space/page_d1fa59635c688191a010629a67db2d21)、[SQL 专项](https://chatgpt.com/space/page_5d6e8328428881918d7ded1db1c10a91) 与 [D10 V0.3](https://chatgpt.com/space/page_34d7321f3a308191a304ae1377d8d868)。

## 5. 差异登记与处置

| 编号 | 事实与来源位置 | 分类及本轮处置 | 阻塞边界 |
|---|---|---|---|
| SRC-01 | 字典 §18/ER 仍为 EntityRegistry；全局正式修订附录及 D10 §13 已改专用 revision_subjects | 已有批准修订可判定；保留旧冻结文档，建立有效依据索引；下一版整合同步实体目录/ER | 不阻塞 D10；禁止全局 Registry 扩义 |
| SRC-02 | SQL 专项后期 §24.2 允许 Document.work_id=NULL 并跳过 Work 相等检查；冻结字典 §4.1/4.8 规定 Document 属于 Work，文档/节点/Variant 同 Work | 未发现明确批准的后续 ADR 解决此差异；“独立于故事骨架”不能推导“无 Work”；需架构负责人决定并形成版本化澄清 | 受影响的无 Work Document、跨 Work 组装和 Session 归属实现；工程审计继续 |
| SRC-03 | ADR-009 §9 写新增 8 项、66/66；更新的 D10 V0.3 §7 为 9 项、67/67 | 统计滞后；路线图引用 V0.3 的固定基线范围和 67/67，保留来源差异；本轮不宣称重跑 | 源码恢复后按字节/manifest 重跑才能成为当前执行证据 |
| SRC-04 | 恢复报告：原 manifest 的 D10 SQL/测试哈希不匹配；README 24 项与发现 25 项不同 | 使用恢复包重新生成 manifest 绑定字节，不把旧 manifest 视为已校验 | SQL 入库/Runner 集成前必核验 |
| SRC-05 | SQL 专项含两段编号 24，42/43 项；全局旧摘要出现 23/29/33 等历史计数 | 不把不同版本测试数相加；保留历史，当前固定恢复基线为 33 P0 + 25 D10 + 9 Receipt | 全局数据库验收不能据历史摘要标 done |
| SRC-06 | 早期文本专项拆分保留首块、合并保留首 ID；SQL §19.6 采用新结果块和谱系 | 全局 §2 明确继承 SQL 第19章，路线图采用后者；实现任务须引用该演进，避免照抄旧段落 | 拆分/合并服务测试需包含身份与来源链 |
| SRC-07 | 字典 schema_migrations 为 status/started/completed；Runner 契约为 execution_state/applied_at/app_version | 物理字段映射尚需核对真实基线 SQL；不能把两套字段凭名字拼接 | Runner 持久化映射与 migration manifest 冻结前检查 |
| SRC-08 | D10 专项标题 V0.1、正文 V0.2；差异审查仍有已被 V0.3 完成的待办 | 版本以正文与后续正式修订为准；状态索引保留来源 URL/更新时间 | 不阻塞，但不能只用页面标题判断版本 |

SRC-02 是需要决策的逻辑边界差异。其余项目主要是明确修订、物理映射或证据版本问题，不应扩大为对全部冻结架构的重开讨论。

## 6. MigrationRunner 与 CommandReceipt 的执行门禁

### 6.1 源码和环境

恢复固定 P0、migration 002/003、对应测试和 manifest；保留原 manifest 与 recovered manifest 的区别。实际选择的 Rust/Tauri/SQLite 驱动版本、bundled/system linkage、Online Backup、JSON1、WAL、MSVC/SDK/WebView2 必须有测试。当前 rusqlite + backup 是候选，不是已经冻结的依赖。不能用独立 Rust 程序可运行替代 Tauri build/launch。

### 6.2 MigrationRunner

按 [实施契约 §5–11](https://chatgpt.com/space/page_a6ad739903f4819191623614a8bd9e9c)：

- 环境 ID 由可信运行配置注入；校验项目路径、数据库真实路径、application_id、user_version 与 schema_migrations；已有项目迁移不得静默新建空数据库。
- 项目跨进程锁 + SQLite 单连接事务；锁冲突返回 PROJECT_BUSY。
- SQLite >= 3.46.1；事务外启用 foreign_keys、有限 busy_timeout、按策略启用 WAL 与 synchronous=FULL。
- WAL 下使用 SQLite Online Backup，不单独复制主文件；验证备份 FK/integrity、fsync、hash manifest、原子 rename；备份不可信则不得迁移。
- migration 002 通过同一连接的 TEMP vss_migration_context 注入真实环境；旧 Revision 无法映射 Project 必须 fail-closed。
- 每版本单独 BEGIN IMMEDIATE；SQL 不嵌套自行提交；旧快照按 UTF-8 原始字节补算 SHA-256；FK 空集、integrity 仅 ok；同事务登记版本/checksum。
- 002 成功、003 失败时保留可验证 v2；重启核对 registry 判断提交事实，不盲目重放；禁止删除或覆盖唯一原数据库。
- MR-01–14 必须覆盖 no-op、checksum/newer schema/gap、环境缺失、旧目标映射、WAL 备份、终止注入、FK/integrity 失败、部分升级、恢复和双进程锁。

MR-01“新建空 P0 库”是测试/初始化夹具，不得用于绕过现有项目迁移的 DATABASE_NOT_FOUND 保护。

### 6.3 CommandService 与 Receipt

按 [ADR-009](https://chatgpt.com/space/page_81d238e552fc8191a0ac0739dca244c0) 和 [D10 V0.3 §3–5](https://chatgpt.com/space/page_34d7321f3a308191a304ae1377d8d868)：

- 幂等范围为 environment_id + project_id + command_id。
- 请求按 RFC 8785 JCS 规范化后 SHA-256；不含重试次数、传输时间戳等非业务字段。
- 先验证可信环境、权限、项目锁和输入；事务内查 Receipt。相同 hash 回放结果，异 hash 返回 IDEMPOTENCY_KEY_REUSED。
- 写命令 Receipt 先于 primary EditOperation，延迟复合 FK 在提交时验证；同组其他 Operation 的 command_id=NULL。
- 只读命令允许无 Operation；成功收据 append-only；任一步失败业务与日志/Receipt 整体回滚。
- 提交之前不能向调用方声明成功。UI、CLI 和 Codex 使用同一正式业务边界。

真实创作数据不作为 Agent 默认测试数据。恢复演练应先用合成/脱敏夹具；任何真实项目副本的选择、使用与高风险迁移须遵守项目授权和人工批准要求。

## 7. 对三条建设主线的路线图影响

- **A 主应用：** P0-01 保持既有冻结结论；P0-02 保持 in_progress。67/67 只放到固定基线迁移范围的历史证据栏。Foundation 未验收与工具链未冻结时，不开始业务工程 scaffold。
- **B 驾驶舱：** 研发 Project/Session/Event/Evidence 是研发管理数据；与主应用的创作 Project/StoryEvent/Revision 不混库、不混主键语义、不共享正式创作数据。当前可先准备来源索引和证据导出，不能因此声称 DDP-01/03/07 已验收。
- **C 多智能体：** 保留 30 岗位/9 部门与本轮用户再次确认的模型分工；FND-004 不重开选型测试。小规模并行审计只有实际任务/会话证据意义，不能替代 FND-006 云端链路、FND-010 独立 QA 与 FND-011 人工验收。
- **跨线统一：** 正式来源 URL、版本/更新时间、任务、commit、运行命令/退出码、独立审查与批准分别记录。来源中的“已测”、当前本地“已测”和正式“accepted/done”不能合并成一项完成度。

## 8. 本任务交付与验证

- 变更：新增本来源核对报告；未修改正式资料空间、冻结设计、SQL 或业务代码。
- 实际读取：11 个完整 Pages 正文；本 worktree 的 AGENTS.md、Foundation 基线和任务板。
- 实际命令：`git status --short --branch`、`git rev-parse HEAD`、`Get-Content`；初始分支 codex/source-audit，起点 9868b68，工作区 clean。
- 文档检查：提交前执行 `git diff --check`；结果随最终交接返回。
- 未运行：SQLite/Rust/Tauri/浏览器测试。原因：本任务仅文档核对，未取得迁移源码并未修改可执行实现；历史 67/67 不记为本任务测试通过。
- 独立审查：等待主控分配 reviewer；本任务保持 review，不自行 accepted/done。
- 后续：主控纳入统一路线图/决策索引；SRC-02 澄清；恢复源代码字节与校验清单；满足 Foundation/版本审计门禁后启动 Runner。
