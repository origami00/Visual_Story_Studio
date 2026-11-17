# Visual Story Studio 三大建设主线统一研发总架构与实施路线图 V1.0

**文档编号：** VSS-UNIFIED-001
**版本：** V1.0
**日期：** 2026-11-15（Asia/Shanghai）
**执行优先级修订：** 2026-11-17；DDP-PLAN-001；每轮开发面板优先
**状态：** review
**任务：** INT-001；主责 A01；独立审查 G01；正式验收 Project Owner。

> 本仓库版本保留 2026-11-15 审核基线及后续接续记录；当前调度按 2026-11-17 的[每轮面板优先实施计划](dashboard/DDP-PRIORITY-PLAN.md)。FND-007 的现行条款与回读见[Git 工作流](GIT_WORKFLOW.md)，当前三线任务状态见[资料空间统一路线图](https://chatgpt.com/space/page_e81e6792fd7481918b6094ee6a321d4d)与[任务板](../../DEVELOPMENT_TASK_BOARD.md)。

Visual Story Studio 继续沿用已经冻结的产品设计。三条建设主线分别交付 Windows 创作主应用、独立开发驾驶舱和多智能体研发体系，通过同一套任务编号、开发会话、事件、Git 与质量证据协作。2026-11-17 用户明确将每轮开发面板 DDP-07 提为下一批最高优先级；先补齐它在 DDP-00..06 中需要的基础能力，再交付真实会话、证据和 A–G 报告闭环。具体顺序和验收见[优先实施计划](dashboard/DDP-PRIORITY-PLAN.md)。

本文件统一实施顺序、边界和验收门槛，不替代全局逻辑架构 V1.1、实体字典或已批准 ADR，不宣告 Foundation、Dashboard 或主应用已经交付。时间安排采用依赖门槛，不承诺缺乏工程依据的固定工期或完成百分比。

# 1 权威来源与版本规则

| 来源 | 当前用途 |
|---|---|
| [全局数据架构 V1.1 冻结版](https://chatgpt.com/space/page_7059699c173081918493ef64e73249da) | 产品实体、归属、共享与生命周期的冻结基线 |
| [D01–D10 实体字典 V1.1](https://chatgpt.com/space/page_d1fa59635c688191a010629a67db2d21) | 全域逻辑实体规范附件 |
| [故事与文本详细设计](https://chatgpt.com/space/page_1b38f4bc4318819191119b4bd339072c)及[SQL 专项 Q1–Q4](https://chatgpt.com/space/page_5d6e8328428881918d7ded1db1c10a91) | 已确认文本操作与关系语义 |
| [核心模型 V1.0](https://chatgpt.com/space/page_4aa2d815f9a481919321cdb170370981) | 历史来源；已被 V1.1 更新的部分不重新实施 |
| [P0-02 接续包](https://chatgpt.com/space/page_82b82645ff5c8191bbf6902a393295b7) | 数据库最近实施顺序和证据范围 |
| [D10 V0.3](https://chatgpt.com/space/page_34d7321f3a308191a304ae1377d8d868)、[迁移差异审查](https://chatgpt.com/space/page_7e6111305210819181df75752f94dd85) | migration 002 + 003 当前物理依据；不以旧 V0.2 草案替换 |
| [ADR-009](https://chatgpt.com/space/page_81d238e552fc8191a0ac0739dca244c0) | 独立 CommandReceipt；已批准方案 A |
| [MigrationRunner 契约 V0.1](https://chatgpt.com/space/page_a6ad739903f4819191623614a8bd9e9c) | 项目锁、备份、校验、迁移、恢复与 14 项验收 |
| [Dashboard 设计 V1.0](https://chatgpt.com/space/page_6af8c6bf787881918c1ea0a78cca0d43) | 独立系统、事件协议、页面、接口、安全、DDP 阶段 |
| [原实施路线图](https://chatgpt.com/space/page_53db5d0fae5081918b5f2df6d40783d1) | 保留 P0/P1/P2 编号与范围；最新执行附录覆盖旧状态 |
| [30 岗位部署接续说明](https://chatgpt.com/space/page_6af946e235c0819195a5a8a7781ce857) | 已确认模型分工、配置审计和逐步部署入口 |
| [官方仓库](https://github.com/origami00/Visual_Story_Studio) | 已批准代码、PR、CI 和工程证据 |

正式决定以有权限人员批准的 ADR 和明确版本修订为依据，不能仅凭页面修改时间推翻冻结设计。已确认 ADR-007/008 的 Revision 专用 `revision_subjects`、ADR-009 的独立 `command_receipts` 保持不变。全局冻结文件中尚未合并的历史 EntityRegistry 描述，由正式 ADR 修订记录限定；下一架构版本集中合并，禁止静默改写原冻结稿。

本轮用户已批准 ADR-010：每份 Document 必须属于一个 Work，可独立于故事骨架；Document/Node/Variant 保持同 Work。该版本化澄清覆盖旧 SQL 专项中 work_id=NULL 的例外，保留冻结字典的归属规则。此决定已 accepted，数据库实现和迁移测试未执行。决策原文及影响见仓库 ADR-010-DOCUMENT-WORK-SCOPE.md。

出现未被正式修订覆盖的语义冲突时，记录冲突、影响、候选方案和决策责任人；只暂停依赖该决定的工作。资料完整阅读覆盖与细节审查另见仓库来源审计。

# 2 本轮核实的三条主线基线

2026-11-16 所有者按验收包确认 FND-002、FND-003、FND-003-DEPLOY、FND-005、FND-009，批准 `189c869a3ce8742a634c3d3571935a99da61acf2` 的 FND-011 与 G1。PR #22 合入 `7d9bdfa93b1bd201303694470e574cadceda3c26`。FND-006、FND-010 沿用原验收。[本轮回执](reports/2026-11-16-g1-acceptance-development-report.md)

| 主线 | 已有成果 | 当前未完成部分 | 状态 |
|---|---|---|---|
| A 主应用 | P0-01 逻辑架构冻结，固定 P0 + D10 002/003 已绑定源码、清单和合成复测 | P0-02 Rust MigrationRunner、业务服务和实际项目恢复验收 | in_progress |
| B 开发驾驶舱 | V1.0 设计、DDP-00 四份候选和 INT-002 过渡证据 | DDP-00 设计与独立 SQLx 依赖验证，之后进入 DDP-01 状态库 | proposed |
| C 多智能体研发 | 30 岗位配置、代表会话、云端交付、治理、隔离和并行试运行有验收证据，G1 已放行 | 按任务继续验证岗位实跑、独立权限及持续运行 | in_progress |

数据库历史指标为 SQLite 3.46.1、22 表、64 触发器、53 显式索引、67/67 测试，且 foreign_key_check 空集、integrity_check=ok。它们来自指定 P0 + migration 002/003。2026-11-16 同源 67 项在 SQLite 3.50.2 复跑通过，并用 bundled SQLite 3.54.1 验证了 Windows 迁移兼容性。17 表原型的 33 项和 43 项测试各对应一组源码字节。当前覆盖集中在 P0 与 D10 迁移。[复测证据](reports/2026-11-16-g1-acceptance-development-report.md#p0-02-源码证据)

### 初次接管快照 · 2026-11-15

本轮开始时本地 `foundation/bootstrap` 与远端 HEAD 均为 `9868b68e078ff526bd1138b8be1778221dd4a696`，工作区干净；`main` 为 `80bf79bd5490c10ec26824bc1f6a59f96237dd76`。Foundation [PR #1](https://github.com/origami00/Visual_Story_Studio/pull/1) 仍为 draft，未合并，审查列表为空。最新 [PR CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43682059403) 与 [push CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43682054281) 成功；仅验证 Foundation 文档/岗位/平台政策。

GitHub 分支接口实际返回 `main.protected=false`、required checks 关闭。保护明细接口返回 integration 403，rulesets 返回私有仓库套餐限制；因此不得将旧文档中的保护目标描述成已强制实施。FND-007 需由仓库所有者解决平台门禁，并提供独立审查与必过 CI 的实际验证。

用户在本轮再次确认：保留四模型分工、FND-004 accepted，不重开模型选型。正常代码 QA、配置发现验证、并发和任务交付演练继续进行。

# 3 三条主线的系统边界

```mermaid
flowchart LR
  S[正式资料与已批准 ADR] --> A[主应用 A]
  S --> B[开发驾驶舱 B]
  S --> C[多智能体研发 C]
  C --> W[独立任务 分支 Worktree]
  W --> G[GitHub PR 独立审查 CI]
  G --> A
  W --> E[开发事件与执行证据]
  G --> E
  E --> B
  B --> R[状态投影 每轮开发报告]
  R --> C
```

主应用拥有用户创作数据与业务规则；驾驶舱拥有研发事件、任务投影与证据索引；Agent 执行经过分配和授权的工程任务。驾驶舱只采集与研发相关的元数据，不直接读写正式创作项目数据库，不通过报告反向改变产品逻辑。

主应用的 Project 代表完整系列 IP，含多个 Work。驾驶舱的 Project 代表软件研发项目。两个上下文即使有同名实体，也不能共享创作项目主键、数据库或生命周期。驾驶舱的 SQLite/SQLx 和主应用迁移侧候选 rusqlite 属于不同访问场景；主应用依赖尚待兼容审计与锁定，不因驾驶舱选型自动替换。

主应用独立运行；驾驶舱独立绑定 `127.0.0.1:4310`，启动入口遵循 `scripts/dashboard/start-dashboard.ps1`。该入口目前是目标，不能作为已存在的启动能力。驾驶舱服务退出或重启不得阻断创作应用。两者均不依赖 Docker。

# 4 主应用 A 的架构与实施约束

前端采用 React + TypeScript；桌面桥接为 Tauri 2；Rust 业务服务统一承接 UI、Tauri Commands 与 CLI。Repository/事务层执行归属、权限、revision 和数据完整性检查。Codex 必须走相同业务服务，不能直接写正式 SQLite。

故事骨架 StoryNode、事实 StoryEvent、EventTime/Timeline 和因果关系分开建模。Project/Work、World、跨作品人物与设定共享边界按冻结字典和 ADR 实施，不根据 UI 便利修改。小说和剧本共享底层内容模型，编辑器保持独立；节点可有多份 ContentVariant，来源关系不触发自动同步。Document 可以混合节点和版本、独立排序并脱离骨架存在。ContentBlock 初始来源身份、当前 owned/reference 关系与派生谱系保留分离。

数据库实施顺序：

1. 完成 Foundation 准入、Rust/SQLite/Tauri 兼容矩阵与依赖决定；取得可追溯的迁移源码与 manifest，区分原始和恢复后的哈希。
2. 实现 Rust MigrationRunner：项目锁、SQLite Online Backup、迁移发现和 checksum、环境上下文、同连接 PRAGMA、逐版本 BEGIN IMMEDIATE、Revision hash 验证、完整性检查、schema_migrations 登记、回滚与提交不确定恢复。逐条执行契约的 14 项测试。
3. 实现 CommandService 与 ADR-009：Environment + Project + command_id 作用域；JCS 请求哈希；同 hash 原结果回放；异 hash 返回 IDEMPOTENCY_KEY_REUSED；收据与业务写入保持事务一致。
4. 通过契约和数据库 QA 后接入 Tauri Commands/CLI，保持相同授权、错误码和事务语义。
5. 先使用合成旧版本夹具完成升级/恢复/崩溃演练。真实项目副本只在用户单独授权、脱敏和隔离方案明确后使用；不得把生产项目作为默认测试数据。
6. 分域扩展 D04–D09、反向生成物理 ER、核验跨域约束，再进入创作功能纵向切片。

Tiptap、XYFlow、ECharts、Vite 保留预期技术方向；具体版本、license、MSRV、Node 和 Windows 组合由实际审计锁定。尚未通过审计时不创建正式业务 scaffold，不把“能装依赖”当成桌面运行验收。

# 5 开发驾驶舱 B 的实施架构

沿用六层结构：React 可视化、本地 Axum API、事件处理、状态聚合、外部采集、权限安全。持久化采用独立 SQLite，数据访问 SQLx，文件监控 notify，Git CLI 采集本地事实，GitHub API 采集 PR/CI，Serde 序列化；测试为 Rust Test、Vitest、Playwright。

核心实体保持设计原名：Project、ProjectModule、DevelopmentPhase、DevelopmentTask、TaskDependency、Agent、AgentSession、DevelopmentSession、DevelopmentEvent、FileChange、GitSnapshot、BuildRun、TestRun、QualityCheck、Issue、ArchitectureDecision、Evidence、DevelopmentReport、StateSnapshot、Notification。运行设置与接入连接独立保存。

事件进入持久存储后，在事务中更新状态投影，再通过 SSE 发布。唯一 event_id、来源、schema_version、idempotency_key、correlation_id、发生/接收 UTC 时间、递增 sequence_number 必须可核验。事件不可静默覆盖；重复事件不能重复计数；状态投影可由快照和事件重放重建。

SSE 沿用 `GET /api/v1/events/stream`，以 Last-Event-ID 续传；超过保留窗口则取完整快照后继续。GitHub 没有可用 webhook 时用 API 补偿同步并显示最近同步时间，不伪称实时。默认不为 webhook 开公网端口。

开发会话使用正式 Session API 和 finalize/report 流程。每轮报告 A–G 由任务、文件变更、Git、测试、构建、AgentSession 和证据索引关联生成。Agent 声称完成只生成待核对结果，不能直接变为 accepted/done。测试记录缺少实际命令、退出码、时间和日志时不能显示为通过。

页面保留项目总览、阶段、任务树/依赖、Agent、Git、质量、风险、架构、开发历史和设置。进度只有在阶段权重与验收计分规则获审查后计算；当前不显示虚构百分比。未接入的 Agent 显示未连接或未知，不能用“任务已分配”替代心跳。

服务仅监听回环；修改状态的 API 校验身份和权限，区分人类与 Agent；禁用通用 shell/任意文件读取接口。命令如需触发，必须由另行审核的白名单和固定参数模板承接。凭据放 Windows 安全存储，不写仓库；采集器排除数据库、私有资产、完整环境变量和秘密。

# 6 多智能体体系 C 与调度协议

保留 AGENT_ROSTER.md 中全部 30 岗位及 9 部门：A 管理架构 3、B 数据库 4、C 后端 4、D 前端 4、E 桌面集成 3、F 工程基础 3、G QA 5、H 文档 1、I 产品体验 3。

四模型正式分工保持：Astra 负责总体架构、核心 Rust/复杂事务和高风险审查；Sol 承担主力工程；Terra 承担 UI/视觉/交互与专项审查；Luna 承担边界明确的文档和 DevOps 辅助。岗位映射是默认调度规则，不是已经验证的并发上限或普遍能力排名。临时替换模型记录原因和实际结果。

A01 负责派发，每个任务只有一个主责和不同的独立审查者。领取任务前检查依赖、允许路径、基线 SHA、验收和锁定文件；并发写任务分别使用 worktree/分支。不得把提示词路径限制描述为操作系统沙箱；主机真实权限、工作树隔离与 PR 门禁分别核验。

每项派发记录至少包含：task_id、主线、父任务、唯一 owner、reviewer、依赖、source_document、base_sha、branch/worktree、允许/禁止路径、交付物、验收条件、执行命令范围、人工批准条件、失败接管人。执行开始/结束、工具错误、重试与产物提交关联 AgentSession；没有实际遥测的资源用量、token 或心跳保留为空，不估造。

配置部署顺序为客户端真实 schema 审计、A01 最小发现/启动、少量代表岗位、其余岗位配置解析、受控并发试运行。配置数量、发现成功数量、实际启动数量和已验收数量分别记录。当前会话可使用子代理，不等于项目已部署 30 个自定义 Agent，也不代替 Codex 云端演练。

失败时保留 worktree、未提交差异和原始日志，记录最后成功步骤与接管任务。不得 reset 用户工作、静默覆盖冲突或把失败任务改成完成。不同开发者的 PR 必须经独立审查；本轮子代理评审是内部证据，不等同 GitHub reviewer approval。

# 7 三线统一的数据与证据契约

事件是历史事实，状态是当前投影，正式文档是架构依据。三条主线沿用 FND、P0、P1、DDP 编号；本轮协调工作用 INT 子任务，不能取代原任务体系。

| 事实 | 权威来源 | 驾驶舱行为 |
|---|---|---|
| 架构与批准 | 资料空间正式文档、批准 ADR | 保存版本/链接/批准证据；不自行批准 |
| 代码与差异 | Git commit、工作树、PR diff | 采集 SHA、路径和任务关联 |
| CI | GitHub run/check 与实际 head SHA | 保存结论、运行链接和同步时间 |
| 本地测试/构建 | 启动命令、退出码、日志、时间、版本 | TestRun/BuildRun 关联 Evidence |
| Agent 执行 | 实际启动、会话和事件 | 保留真实与未知，不推断运行 |
| 正式任务状态 | 经过规则和审查的任务记录 | 投影展示；拒绝无证据完成 |

DevelopmentSession 关联多个任务和 AgentSession；每个 TestRun/BuildRun 关联任务、源码 SHA、环境及日志 Evidence；FileChange、GitSnapshot 与 PR 关联任务；DevelopmentReport 引用以上实体。一个报告不得把不同 HEAD 的测试冒充当前代码验证。

统一任务状态仅使用 proposed、ready、in_progress、blocked、review、validation、accepted、done、deferred。正式状态转换与证据门禁须在 DDP-00 详细规范中定义；本文件不擅自冻结额外状态机。accepted/done 必须有独立审查及所需验证，存在人工验收要求时还须用户批准。

驾驶舱实现前，仓库状态文档、受控任务表和版本化会话证据包构成过渡输入。INT-002 的本地导出器仅采集真实 Git，尚未实现测试结果导入，测试执行证据在本轮报告单独关联；不是已运行的事件服务，不宣告 DDP-01/05/07 完成。其格式为待 DDP-00 核对的 v0.1 桥接格式，导入正式数据库前须迁移适配。

# 8 阶段依赖与准入门槛

```mermaid
flowchart TD
  F[Foundation 缺口与配置部署] --> P[FND-010 受控并行试运行]
  P --> H[FND-011 独立 QA 与人工验收]
  H --> M[MigrationRunner 与 CommandService]
  M --> A[主应用纵向切片与全域扩展]
  D[DDP-00 详细设计与兼容审计] --> B[DDP-01 至 DDP-03 状态库 服务 事件]
  H --> B
  B --> U[DDP-04 至 DDP-06 页面 本地采集 GitHub]
  U --> R[DDP-07 至 DDP-09 会话 多Agent 验收]
  A --> I[三线集成验收]
  R --> I
```

G1 已有正式验收。下一批优先完成 DDP-00 设计收敛与驾驶舱独立兼容审计，再按 DDP 阶段顺序实现每轮面板所需最小能力。完整阶段依赖不变，首版子任务范围须经设计审查，子任务通过不等于父阶段验收。主应用新增扩展后移，已有成果、在途工作收尾和必要回归修复保留；Dashboard V1.0 全量验收不成为主应用开始任何工作的新增技术门槛。过渡证据包继续使用，直到首版通过验收。

| 门槛 | 必备证据 | 放行后工作 |
|---|---|---|
| G0 来源对齐 | 正式来源/决策索引、实际仓库快照、三线状态 | 可审查任务与 Foundation 辅助实现 |
| G1 工程 Foundation | FND-001..010 证据、环境/治理/云端验证、独立 QA、FND-011 人工批准 | 正式主应用与驾驶舱工程初始化 |
| G2 数据与服务 | 迁移恢复、幂等、归属/权限/并发契约、独立 DB QA | 主应用核心纵向切片 |
| G3 创作体验 | P0-03..08 设计/验收、编辑与保存恢复 E2E | V0.1 发布候选 |
| G4 三线交付 | Windows 构建/升级，DDP-09，Agent 协作、报告一致性与人工发布批准 | 正式交付 |

# 9 Foundation 剩余路线

| 任务 | 当前状态 | 主责 / 审查 | 必须补齐的证据 |
|---|---|---|---|
| FND-001 | accepted | A02 / G01 | 保留历史接受；每轮刷新仓库快照 |
| FND-002 | accepted | A01 / G01 | AGENTS 独立审查 |
| FND-003 | accepted | A01 / G01 | 30 岗位与唯一 ID 已验收 |
| FND-003-DEPLOY | accepted | A01 / G01 | 验收可信工作树发现、代表会话与权限样本 |
| FND-004 | accepted | A01 / G01 | 保留已确认分工；本轮用户再次确认停止选型 |
| FND-005 | accepted | E03 / F03 | 所有者验收 Windows x64 Foundation 范围。技术证据见 [PR #3](https://github.com/origami00/Visual_Story_Studio/pull/3) |
| FND-006 | accepted | A01 / A02 | 同 SHA 的云端与 Windows 交付已验收，沿用[PR #16 的确认](https://github.com/origami00/Visual_Story_Studio/pull/16)。 |
| FND-007 | accepted | F01 / G01 | [PR #17](https://github.com/origami00/Visual_Story_Studio/pull/17) 已合入并验收。main 生效规则已复核。 |
| FND-008 | accepted | F01 / G05 | 最新静态 CI 已核实；新增代码需新增相应 CI |
| FND-009 | accepted | F02 / G01 | [PR #7](https://github.com/origami00/Visual_Story_Studio/pull/7) 已合入，G01 已复核，最终主干[原生 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43826818530/job/133162516627)通过。所有者验收 Foundation 隔离与验收包所列秘密策略检查。 |
| FND-010 | accepted | A01 / G05 | 所有者已验收，#19、#20、#21 顺序合入并验证。[本轮 A–G](reports/2026-11-16-fnd011-prep-development-report.md) |
| FND-011 | accepted | A01 / G05 + 用户 | 所有者于 2026-11-16 批准 `189c869a3ce8742a634c3d3571935a99da61acf2` 的 FND-011 与 G1。[验收包](FND011_ACCEPTANCE_PACKAGE.md) · [回执](reports/2026-11-16-g1-acceptance-development-report.md) |

部署子任务 FND-003-DEPLOY 已按配置发现、代表样本与继承权限范围验收，状态 accepted；主责 A01，独立审查 G01。[部署状态](AGENT_DEPLOYMENT_STATUS.md)区分 30 岗位发现、实际启动和验收。不再次做模型选型，不以本结果代替 FND-010。

# 10 Dashboard DDP-00 至 DDP-09

**2026-11-17 调度修订：** DDP-07 是近期首要用户可见交付。先执行 DDP-00 及 DDP-01..06 的必要子集，形成 DDP-07-ROUND；首版相关质量检查由 DDP-09-ROUND 前移承接。其余功能和 DDP-08 后续排期。下表保留完整阶段范围，子任务清单与首版门禁见[实施计划](dashboard/DDP-PRIORITY-PLAN.md)，不将子集验收自动计为父任务 accepted/done。

| 阶段 | 主责 / 独立审查 | 依赖 | 交付与验收 |
|---|---|---|---|
| DDP-00 | A02 / G01 | 设计 V1.0、来源审计 | SQLite 详细模型、事件/Agent 协议、REST/SSE、UI/UX、安全和兼容审计；架构审查 |
| DDP-01 | B02 / G02 | DDP-00、G1 | 事件与状态库、注册表、迁移、约束、幂等与恢复测试 |
| DDP-02 | C02 / G03 | DDP-01 | Axum、回环端口、启动/重复启动/关闭、健康检查、授权 |
| DDP-03 | C03 / G03 | DDP-02 | 事务事件处理、SSE、游标重连、快照与重放；故障测试 |
| DDP-04 | D01 / G04 | DDP-03、UI 契约 | 核心页面读取真实 API；空/错/断线状态与可访问性 |
| DDP-05 | E03 / G03 | DDP-04 | Git/文件/Test/Build/Agent 适配；排除敏感路径、多 worktree |
| DDP-06 | F01 / G01 | DDP-05 | GitHub PR/CI/SHA/时间、权限限制和补偿同步 |
| DDP-07 | C02 / G03 | DDP-06 | Session finalize、A–G 报告、实体及 Evidence 关联、一致性告警 |
| DDP-08 | A01 / G05 | DDP-07、FND-010 | Agent 心跳/未知/失联、并行冲突、交接与失败恢复 |
| DDP-09 | G05 / G01 + 用户 | DDP-08 | 安全、性能、E2E、恢复、Windows 独立启动和正式验收 |

性能目标沿用设计：服务启动 5 秒内、首页 2 秒内、本地事件 P95 500ms 内、SSE P95 1 秒内、常规查询 P95 500ms 内。需要固定环境与数据规模的实际测量，不能作为本轮已达成指标。

# 11 主应用 P0 P1 P2 路线

主应用保留原任务编号、负责人、范围和技术依赖；下一批新增扩展让位于每轮开发面板。P0-01 的冻结状态保留；P0-02 及 P0-03 的已合入成果按实际版本与证据保留，后续派发不再由本节旧排期自动触发。P0-03 项目包/路径/备份恢复由 E02 主责，P0-04 工程持续交付由 F01 主责，P0-05 API/CLI 契约由 C04 主责，P0-06 UI/UX 由 I01 主责，P0-07 质量体系由 G05 主责，P0-08 V0.1 范围由 A03 主责；分别由 G01、G05、G03、I03、G01、A01 独立复核。最新实际状态见[资料空间路线图](https://chatgpt.com/space/page_e81e6792fd7481918b6094ee6a321d4d)，本规划不重置既有状态或扩大验收。

保留原路线图的 V0.1 候选范围：Project/Work、基础世界观和人物、故事骨架、多正文版本、小说/基础剧本编辑、自动保存与检查点、图片地图、基础工作空间、安全 CLI、ZIP 分发。它仍需 P0-08 正式冻结，不能将建议列表写成已批准完整发布范围。

P1-01 世界观、P1-02 事件因果、P1-03 多世界与时空闭环、P1-04 人物状态、P1-05 五级曲线、P1-06 地图、P1-07 资产与故事板、P1-08 工作空间全部保留。图片地图先于高级地图编辑器；曲线需明确数学/缺失值/聚合规则。高级程序化地图、语义检索、插件、高级合并等 P2 保持 deferred。各项实现前派发独立任务、允许路径、验收，不一次性开放全域写权限。

# 12 环境隔离与交付安全

Development、Staging、Production 的 app identity、安装/数据目录、配置、数据库、日志、缓存、资产和备份均隔离。具体标识与目录在 FND-009/P0-03 冻结并进行互不读取测试；本文件不把候选路径冒充已配置路径。

开发驾驶舱拥有独立研发数据目录与数据库，避免主应用升级改写。合成测试数据写临时隔离目录。测试和采集排除真实创作项目、用户资产、备份、凭据。迁移设计必须包含恢复分析、失败测试和文件/数据库一致性，不能只写 SQL down migration。

GitHub 不存本地 DB、用户素材和环境秘密。新任务 worktree 从明确 SHA 创建，既有用户工作树保持不变；所有交付走 PR，不直推 main、不自批、不自合。权限/套餐阻塞如需替代治理，必须得到正式决定，不能由 AI 降低独立审查门槛。

# 13 集成验收与证据要求

三线集成验收至少覆盖：分配两个互不冲突任务→各自 worktree 与 AgentSession→修改和测试→PR 与 CI→独立审查→状态门禁→DevelopmentReport A–G。注入一次失败、一次 SSE 断线、一次重复事件、一次服务重启和一次本地/远端冲突，检查无重复计数、无未授权命令、无虚假完成、无证据丢失。

主应用集成按原路线图覆盖多 Work、多 World/Timeline、人物与事件、事件呈现、不同正文版本、混合文档、曲线/地图/资产关联、安全 CLI 与关闭重开。所有场景使用合成夹具；数据持久化、迁移恢复与权限拒绝必须有机器可复验结果。

每个交付报告列出任务/岗位、允许与实际修改路径、commit/PR、命令与结果、未执行检查及原因、风险和后续工作。测试成功、内部独立审查、GitHub approval、人工验收分别记录。只有达到所需独立审查与验证后才可 done；FND-011 明确需要用户批准。

# 14 本轮交付与下一批执行

本轮 INT-001 交付统一总架构/路线图、真实状态与任务表、来源/决策索引和接续入口。FND-005-R1 执行 Windows 实测复验。INT-002 实现过渡会话证据导出及合成仓库测试，供 Dashboard 后续接入，不代替正式 Dashboard。

2026-11-17 下一批优先 DDP-00 收敛与独立 SQLx/Windows 兼容审计；随后按[每轮面板计划](dashboard/DDP-PRIORITY-PLAN.md)交付 DDP-01..07 必需子集与首版验收。G1 沿用[已批准记录](reports/2026-11-16-g1-acceptance-development-report.md)。本轮核对主干至 `ea8df42b65c07c4f01ce6e0c643c4634436ea05e`；Runner 和后续项目操作已有合入成果，不再作为本轮默认首任务。DDP-00 保持 review，技术候选和首版子任务保持 proposed。

本轮正式产物的审查、命令结果、PR 和剩余缺口以仓库 DevelopmentReport 为准。所有阶段保持有证据的状态，不以本文件发布代替任何工程验收。

## FND-009 工程接续 · 2026-11-16

当前主干为 cfcbcc0。FND-007 保持 accepted，单人治理见[Git 工作流](GIT_WORKFLOW.md)。FND-009 在 [PR #7](https://github.com/origami00/Visual_Story_Studio/pull/7) 中继续 review。

[Windows 隔离规范](ENVIRONMENT_ISOLATION.md)与[原验证记录](reports/2026-11-15-fnd009-development-report.md)记录三环境的进程与 SQLite 应用身份，以及配置、数据库、日志和资产经 Foundation 存储入口的隔离。安装包身份、产品接入和真实项目迁移按各自验收阶段处理。FND-010/011、主应用及 Dashboard 保持各自前置，见[本轮整合报告](reports/2026-11-16-pr7-main-integration.md)。
