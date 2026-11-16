# P0-02 生产迁移与项目身份提案

状态：proposed。版本：V0.1。日期：2026-11-16。

任务：P0-02-PRODUCTION-MIGRATION-DESIGN。主责：B01 数据库架构师。方案审查人：Project Owner。A01 核对并提交文档 PR。未来实现由 G02 独立验收。本提案不授权运行迁移、接触正式项目、发布产品或修改冻结逻辑架构。

代码基线：PR #24 合入后的 `ed9af87c33ac2225082144df730ec21e3592ea52`。分支：`codex/p0-02-production-migration-design-20261116`。本次唯一新增文件为本文。

## 1. 建议与证据边界

建议采用固定三环境项目库 application_id、可信宿主注册、内置产品版本策略和新增 migration 004。正常 Runner 仅接受已注册的标准谱系。无标识原型通过独立离线导入建立新标准库，首批兼容范围仅为精确 P0 基线。旧 002、无标识 002/003 和未知结构暂不接纳为可写项目，先保留来源与诊断，待专门兼容任务证明完整保全后再扩大范围。

以下是核对依据，不把历史报告当成本轮执行结果。

| 依据 | 本轮用途与边界 |
|---|---|
| [冻结全局架构 V1.1](https://chatgpt.com/space/page_7059699c173081918493ef64e73249da)、[冻结实体字典 V1.1](https://chatgpt.com/space/page_d1fa59635c688191a010629a67db2d21) | 使用 A01 导出的相关摘录核对 Project、Work、Document 和历史归属，不宣称重读全库 |
| [ADR-010](ADR-010-DOCUMENT-WORK-SCOPE.md)、[原决策页](https://chatgpt.com/space/page_6ff1513aa2988191bbf2971ef4965604) | 已 accepted 的 Work 必属决定，本文只提物理实现与恢复策略 |
| [P0-02 接续](https://chatgpt.com/space/page_82b82645ff5c8191bbf6902a393295b7)、[D10 V0.3](https://chatgpt.com/space/page_34d7321f3a308191a304ae1377d8d868)、[Runner 契约](https://chatgpt.com/space/page_a6ad739903f4819191623614a8bd9e9c) | 已导出的全文。部分段落停留在实现前或 PR review 阶段，当前代码事实以固定 SHA 为准 |
| [Runner 源码](../../crates/migration-runner/src/lib.rs)、[谱系](../../crates/migration-runner/src/lineage.rs)、[路径](../../crates/migration-runner/src/paths.rs)、[检查](../../crates/migration-runner/src/checks.rs)、[备份恢复](../../crates/migration-runner/src/backup.rs) | 当前接受宿主传入 app_version、三项 minimum_app_versions 和非零 expected_application_id，尚无产品级权威常量与注册生命周期 |
| [Foundation 隔离](ENVIRONMENT_ISOLATION.md)、[统一路线](UNIFIED_DEVELOPMENT_ARCHITECTURE_V1.md) | Foundation 隔离已 accepted。P0-03 最终项目包布局、P0-08 首发范围仍 proposed |
| [来源与历史验证 A–G](reports/2026-11-16-g1-acceptance-development-report.md)、[固定主干原生 CI](https://github.com/origami00/Visual_Story_Studio/actions/runs/43841647229/job/133211514607) | 001–003 来源、原始与修订 002、已有 Runner 验证。均不包含本文的 004 或生产绑定验收 |

A01 于 2026-11-16 查得 GitHub Releases 为空，远端 tags 无条目。这仅支持“未发现该仓库已发布的版本依据”，不证明 GitHub 以外没有分发或用户库。产品版本 `0.1.0` 在本文是待批准的首发政策，不能从 crate 的同名版本或历史文档标题推导为已发布事实。

## 2. 项目库身份

建议固定下表，不随 schema 版本、单个 Project 或安装次数改变。

| 环境 | 环境 ID | Windows 应用身份沿用 FND-009 | 项目 SQLite application_id | Foundation 合成夹具 ID 保留原值 |
|---|---|---|---|---|
| Development | `development` | `com.visualstorystudio.desktop.development` | `0x56535344`，VSSD | `0x56535301` |
| Staging | `staging` | `com.visualstorystudio.desktop.staging` | `0x56535353`，VSSS | `0x56535302` |
| Production | `production` | `com.visualstorystudio.desktop.production` | `0x56535350`，VSSP | `0x56535303` |

application_id 识别应用文件类型及本产品环境，不是 Project 主键、权限凭证或 schema 版本。`projects.id` 是创作项目身份，`user_version` 是物理迁移序号。EnvironmentProfile 仍在应用配置层，不增加项目数据库环境实体。现有 FND-009 夹具库和其 ID 不升级、不改号，也不得被项目 Runner 接纳。

SQLite 将 application_id 存在主文件头偏移 68 的四字节大端字段。2026-11-16 核对官方 magic 列表未发现上述 VSSD/VSSS/VSSP 值。这不是全局保留证明。发布前再核对冲突，若需改值，应在首个产品发布前重新评审，不能对已发布项目随意改号。[SQLite application_id](https://www.sqlite.org/pragma.html#pragma_application_id) · [官方 magic 列表](https://raw.githubusercontent.com/sqlite/sqlite/master/magic.txt)

宿主必须同时验证注册环境、编译环境、application_id、唯一活动 Project 行、标准迁移登记和业务归属。002 以后再检查 Revision、Session、Operation、Checkpoint，003 以后检查 Receipt 的 Project/Environment。v1 无独立环境字段，必须依赖受信注册与头部，不能从目录名或用户输入猜测环境。一个环境的库即使 Project ID 与另一环境相同，也拒绝跨环境直接打开、恢复或改号。跨环境搬运另立经过授权的数据导出任务。

只读 inspect/plan/verify 不修复头部、不补迁移登记、不触发主动热日志恢复。`SQLITE_READONLY_ROLLBACK` 返回 `DATABASE_RECOVERY_REQUIRED`。migrate 的恢复分支只能在有效注册、稳定路径和独占锁下核对主文件 SQLite magic 与预期 application_id，再以可写连接交 SQLite 回滚热日志，随后重验登记、Project、环境与完整性。恢复本身可能改文件，必须属于已授权维护操作。头部不符即停止，不能因为文件名像项目而允许恢复。[当前恢复逻辑](../../crates/migration-runner/src/lib.rs)

读 SQLite 的逻辑状态必须包含已提交 WAL。主文件原始头部仅作恢复前的身份门槛，不能替代通过 SQLite 读取 user_version 和登记。严格只读接纳不能借机创建 WAL/SHM 或用 `immutable=1` 隐藏仍需恢复的 sidecar。只读条件不满足时停止，保留整组文件，走单独授权的离线副本诊断。[SQLite 只读 WAL 条件](https://www.sqlite.org/wal.html#read_only_databases)

## 3. 产品版本与 SQLite 版本

建议首个正式产品 `0.1.0` 包含 001–004。四项最低产品版本均为 `0.1.0` stable。这表示“该正式产品开始支持这些物理版本”，不追认原型或 Runner crate 为正式产品。

| Migration | 最低正式产品版本 | SQLite 能力下限 | 本轮已存在的验证范围 |
|---|---|---|---|
| 001 P0 baseline | `0.1.0` | `3.46.1` | 历史固定 SQL 与当前 Runner 相关验证 |
| 002 D10 history | `0.1.0` | `3.46.1` | 当前 SHA-256 谱系，不含旧 002 兼容 |
| 003 CommandReceipt | `0.1.0` | `3.46.1` | 固定增量迁移 |
| 004 Document Work scope | `0.1.0` | `3.53.0` | proposed，尚未执行 |

004 使用 SQLite 3.53.0 起支持的声明式 ALTER COLUMN SET NOT NULL。保持旧库 inspect 与 001–003 的 3.46.1 能力下限，但执行 004 及正式打开 schema 4 的产品路径要求至少 3.53.0。实际产品构建继续使用已审计、锁定的 bundled SQLite 3.54.1，仍需专门验证 004。不能把表中能力下限解释为批准生产任意系统 SQLite 版本。[SQLite ALTER COLUMN](https://www.sqlite.org/lang_altertable.html)

版本权威采用一个受代码审查的产品发布记录，构建时嵌入产品版本、环境、渠道、允许的迁移清单及最高 schema。P0-08 批准首发记录，B01/B03 维护迁移能力映射，F01 将 Tauri/安装包显示版本与该记录对齐并在 CI 检查。宿主只从内置记录组装 MigrationContext。前端、CLI 参数、项目 manifest、环境变量或旧库中 app_version 均不能覆盖它。crate version、构建提交号、SQLite runtime 各自记录，不互相代用。首次生产发布后，已发布版本的支持范围与迁移字节保持不可变。

最高可支持 schema 必须同时满足：编译包实际内置、版本序列连续、依赖与 SQL hash 匹配、产品版本达到门槛、渠道允许、当前 SQLite 满足能力。拟议 `0.1.0` 的上限为 4，不因版本字符串大就推导支持 5。库版本高于上限时返回 `DATABASE_SCHEMA_NEWER_THAN_APP`，禁止降级写入。现有 main 的上限仍为 3，不能用本文把传入数组改成四项冒充已实现。

Production 操作另有完整目标路径预检。内置 004 的产品在开始 provision、升级或指定 profile 的导入前，必须先证明整条必需路径能够到达 schema 4。若当前引擎低于 3.53.0，返回 `SQLITE_VERSION_UNSUPPORTED`，本次 Production 操作在任何初始化、002/003、导入数据或恢复性写入之前停止，不能降目标为 3 后先写一部分。授权的旧库只读检查及既有 001–003 契约仍保留 3.46.1 下限，但不构成这次 Production 操作的降级通道。

版本比较遵循 SemVer precedence，比较 major/minor/patch/prerelease，忽略 build metadata。`0.1.0+sha.a` 与 `0.1.0+sha.b` 能力相同，构建元数据只作追溯。Rust 采用 `cmp_precedence` 或等价的明确比较，当前 `Version` 的普通排序不能直接作为最终产品政策。[SemVer 2.0.0](https://semver.org/spec/v2.0.0.html) · [semver 1.0.28 cmp_precedence](https://docs.rs/semver/1.0.28/semver/struct.Version.html#method.cmp_precedence)

Production 另设 stable 渠道门槛，任何带 prerelease 的版本均不准访问生产项目，即使 `0.2.0-alpha.1` 的 precedence 高于 `0.1.0`。Development/Staging 需要提前验证时，使用另行审查并编译入非生产构建的 preview 策略，显式列出版本、迁移上限和合成夹具环境，不降低生产表中的最低版本，不向正式库下发 preview。未知渠道或缺少发布记录时拒绝建立生产上下文。

如果 P0-08 决定 004 不进入首次发布，必须在发布前另行批准“001–003 首发产品版本、004 首个支持产品版本、旧产品拒绝 schema 4”的新映射。本文不预选 `0.1.1`，也不通过把 004 标成可选绕过 ADR-010。生产创作路径在 004 验收前不放行。

## 4. Windows 可信注册与绑定契约

### 4.1 权威来源与最小记录

建议由 Rust 宿主在所属环境的 Local AppData 应用根管理版本化注册记录。Windows Known Folder 获取用户本地应用数据根，沿用 FND-009 的应用身份路由。P0-03 决定实际注册文件名和项目包布局，本文只固定接口与安全性质。注册记录、备份和诊断不写入凭据或秘密，不加入 Git。

每条注册记录至少保存：格式版本、registration_id、Project ID、environment_id、application_id、注册代次、包格式版本、规范化项目根、数据库相对路径、根目录与数据库文件身份、当前激活位置，以及最近维护操作 ID。文件身份使用卷标识与 file ID，路径仅用于定位。项目包持有可核对的非秘密绑定描述及其代次，不能凭这个可复制文件自行授予信任。

注册是本用户本环境宿主执行的明确操作。UI/CLI 仅提交选择意图或 registration_id，不能直接构造 trusted MigrationContext。外来包、丢失注册记录、复制包和同一路径替换文件都进入重新接纳流程。注册存储由 Windows 用户权限保护，不声称同一 Windows 用户下的任意进程无法篡改它。受控入口、路径检查和锁用于防止误用及竞态，不提供密码学来源证明。

### 4.2 路径和并发

先在本环境注册锁下解析绑定，再取得包内持久 `.vss-migration.lock`，所有编辑器、CLI、备份、迁移和移动操作采用相同锁顺序。注册锁串行化激活位置变更，项目锁串行化包写入。不删除、截断或替换锁文件。现有 Runner 在 inspect 时也可能创建锁文件，因此“数据库只读”不等于“整个目录绝不写入”。严格原型取证使用另一个只读入口，不能复用该行为。

产品首批只接受本机固定 NTFS 卷的普通目录与文件。拒绝 UNC/网络盘、设备路径、ADS、路径穿越、任意祖先或文件的重解析点、数据库及现存 sidecar/锁文件的多重硬链接。同步目录、可移动盘和不能提供稳定身份的文件系统不进入首批生产接纳。检查覆盖注册路径、项目根、数据库、锁、WAL/SHM/journal、备份父目录和恢复目标。

从已打开句柄读取最终路径，按目录边界验证真实包含关系，使用卷号加 file ID 识别同一对象。大小写、短文件名或盘符别名不能制造第二个绑定。规范化字符串不是稳定句柄的替代品。[GetFinalPathNameByHandleW](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfinalpathnamebyhandlew) · [FILE_ID_INFO](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_id_info)

宿主持有能阻止重命名/替换的根目录与数据库句柄，并在 SQLite 打开前后重新比较文件身份。全部内部写入者遵守项目锁，维护期间排除外部写入、卷挂载变化和目录迁移。SQLite 仍按路径打开时，必须在 Windows 实测句柄共享标志与 SQLite/WAL 行为，无法建立稳定窗口即拒绝。当前 canonicalize 与文件锁本身不足以证明消除了检查后替换竞态，此项是实施验收门槛。

### 4.3 生命周期与跨存储中断

注册记录和项目数据库不共享事务。建议用本环境的持久操作意图、暂存包、最后切换注册指针的协议，不宣称两处文件原子提交。一个 `(environment_id, project_id)` 只允许一个激活位置。普通打开只认已完整提交且与包一致的注册代次。

| 操作 | 顺序与发布条件 | 中断后的唯一处理 |
|---|---|---|
| 新建 provision | 用户明确新建，目的路径不存在。持久记录操作 ID 和目标。在同卷暂存包真正执行精确 001，创建 Project、写 application_id、登记 001 和 user_version=1，处于同一初始化事务。随后经 Runner 顺序执行 002–004，完整验证后生成包绑定描述，关闭连接、刷新文件、发布包，最后持久切换注册指针 | 未完成暂存包不可打开。包已发布而注册尚未切换时，依持久意图和完整校验证据重验后完成注册，不能只因看到文件就注册。缺证据则隔离保留 |
| 打开 open | 从注册 ID 获得上下文，核对句柄身份、绑定代次、头部、登记、环境及 Project，进入准入矩阵 | 路径不见时返回缺失，绝不自动 provision。库或绑定被替换即停止 |
| 登记外来标准包 | 明确导入登记意图，先完成只读标准谱系检查，证明无本环境冲突。持久保存意图，发布本机绑定描述，再提交注册 | 若既有同 Project 激活位置，必须改走移动或恢复，不生成并行活动副本。未提交记录只能诊断 |
| 移动 move | 关闭全部业务连接，在维护锁下持久记录旧/新位置与代次。同卷维护操作切换目录，跨卷先创建一致完整副本。验证新位置和资产清单，发布新绑定，最后切换唯一注册指针 | 意图存在期间禁止普通打开两处。提交前可恢复旧位置或经证据完成新位置，提交后只认新位置。保留旧副本供人工核对，不自动删除源包 |
| 离线恢复 restore | RestoreService 仅输出到包外全新路径。核对已发布备份 pair 的 hash、身份和谱系，恢复后再验证。用户明确选择恢复激活后，宿主用新注册代次绑定新的恢复包 | 不覆盖故障库。未激活恢复副本不接受业务写入。恢复后文件 ID 变化是授权维护结果，必须通过代次切换，不自动相信相同 Project ID |

操作意图记录预期旧代次、新代次、源/目标身份、包描述摘要和阶段完成证据。每次改变指针前刷新并读回必要文件。恢复时先拿相同锁，按操作 ID 对账：指针仍旧且新包证据完整可完成明确记录的动作，指针已新则只核验新包，任一证据冲突或无法确定提交点均返回 blocked 诊断，不自动挑“最新修改时间”的副本。目标未发布或磁盘空间不足时不推进指针。

跨卷副本和离线恢复涉及资产时，必须由 P0-03 提供包清单、一致性冻结与缺失资产处理契约。Runner 的 DB 备份不等于完整项目包备份。Windows FlushFileBuffers、目录发布和断电持久性应以目标 NTFS 实测证据验收，不能仅凭 rename 成功宣称完成。包格式、注册文件布局和资产恢复实现仍需 P0-03 审查。

## 5. 准入矩阵与历史兼容

表中“允许”均指未来通过负责人批准与 G02 验证后的行为。当前 Runner 不新增隐式接纳。

标准谱系的接纳同时核对版本对应的实际 schema 清单，防止只保留正确登记却删改约束。当前 Runner 的登记 hash、FK/integrity 和归属检查不等于完整 schema 形状证明，后续实现须新增这个门槛。无待执行迁移也不能绕过核对。

| 输入状态 | 正常 Runner | 离线处理与最终条件 |
|---|---|---|
| 已注册、身份一致、标准 001–N 连续登记、正确 checksum、N 在能力范围 | 只读检查通过后可计划。写入前须备份、完整性与归属门槛通过 | N=4 no-op 也必须 verify，不能只检查版本号 |
| 已注册且标准谱系，但 Project、Environment、应用 ID 任一不符 | 拒绝，不改 header 或注册来迎合库 | 修正错误选择或独立调查，不重贴环境标签 |
| 标准头部和登记、正确结构，但没有受信本机注册 | 拒绝直接 migrate | 可按 4.3 明确登记，确认同环境、单 Project、来源与无重复激活后才能打开 |
| `application_id=0`、`user_version=0`、登记表存在且为空，精确固定 P0 结构 | 拒绝直接运行或原地补号 | 仅候选 P0 离线导入 profile，须满足下文全部证据，源文件不写入 |
| 同样 0/0/空登记，但结构为当前 002 或 003 | 拒绝 | deferred。没有登记不能证明脚本执行顺序、环境来源或历史真实性。单独批准并验证对应 profile 后才可导入 |
| 0/0/空登记，结构为已知独立的 43 测试 P0 修订 | 拒绝 | 已知独立来源，仍不在首批 profile 内。不能因为也叫 P0 就套用标准 001 |
| 旧 002 checksum `8617…ea227`，无论已登记还是无标识 | `MIGRATION_CHECKSUM_MISMATCH` 或离线分类拒绝 | deferred 的独立旧谱系，不别名成当前 002，不补执行当前 002 |
| application_id 与 user_version 只有一个为零，或空登记配正版本，或 0/0 配非空登记 | 拒绝 | 混合身份诊断，不能归入普通未登记 P0 |
| fixture ID `0x56535301/02/03`、未知非零 ID、缺登记表、未知结构/对象/扩展、登记缺口或 checksum 不符 | 拒绝 | 保留证据。空 SQLite 文件也不是 P0。新建必须走不存在目标的 provision |
| schema 高于编译能力，或 SQLite/渠道不满足要求 | 拒绝升级与降级写入 | 使用具备已批准能力的产品，不能改版本号绕过 |
| 热日志、WAL 条件不足、锁占用、路径无法稳定、校验失败 | 不自动接纳或修复 | 已注册标准库按恢复契约处理。未识别源保持只读，另行授权处理离线副本 |

### 5.1 首批仅支持精确 P0 的离线导入

建议先实现一个固定 profile：当前 001 原始 SQL 的 SHA-256 为 `22c352686eabfc42d07a9ad675ee322ed572411266c545090905ddf382783bab`。源为 0/0/空登记，且正向匹配此 profile。SQL 源码 hash 不等于源数据库文件 hash，也不能证明某库确实由该脚本产生。

A01 静态核对标准 001 为 33,232 字节、26 个触发器。独立 43 测试包中的 `vss_p0_schema.sql` 为 37,673 字节、33 个触发器，SHA-256 `fdfa7509b499cd6bbaf82cf14d175a06851bf7af7102cd611fe3a8a8e5997173`。两者都不初始化 application_id/user_version。后者保留为已知但未接纳的独立 profile，不能混用其测试数量或零头部来证明前者兼容。

接纳证据必须同时包括：

1. 源来源说明及取得时间、只读一致快照 hash、必要 sidecar 的保全记录。来源为用户库时另取明确的数据访问及目标创建授权。
2. 全部用户表、列、类型、NULL/default、CHECK、PK/UNIQUE、FK、索引、触发器和视图的精确结构清单，与固定 profile 的参考输出逐项一致。只允许经 profile 明列的 SQLite 内部对象，不能凭表名或数量通过。结构比较算法及允许的语法规范化单独测试，禁止执行源提供的 SQL。
3. 恰有一个活动 Project，其他 Project 行也不能存在。所有 Work、节点、文档、关联与旧 Revision 可唯一映射到它。完成 FK、integrity、ADR-010 全量检查，含软删除行。002 对旧 Revision 的映射与转换必须可保全。
4. 记录目标环境选择依据。源 P0 本身没有环境证据，不声称恢复了它曾经的环境，也不拿开发环境当默认。检测到可识别的跨环境来源时拒绝重新贴标。

源只供读取。新目标在非活动暂存包真正执行标准 001 并登记，再在受控导入事务中导入 P0 逻辑数据，保留全部业务 ID、内容、时间、删除标记、排序、重复呈现实例和旧 Revision 原始快照文本。迁移登记属于新目标实际执行事实，绝不复制伪造源的执行记录。导入顺序、延迟 FK 与现有触发器必须证明可行，不能关 FK、删触发器或 `INSERT OR REPLACE` 掩盖冲突。

导入完成后执行标准 002、003、004。002 对旧 Revision 只作已批准的映射及 hash/status 补算，快照文本保持原 UTF-8 内容，不重新序列化 JSON。比较源与目标每表 ID 集、业务字段、文本摘要和关系，列出每项获批准的转换，验证无丢行、无额外业务行。只有完整核对通过才发布新目标并登记。若旧数据在标准迁移约束下无法无损进入，整个目标保持未发布，源不变，返回不支持的具体记录，不承诺兼容所有看似 P0 的数据库。

### 5.2 旧 002 是分叉谱系

来源报告及 A01 静态字节比对：原包 002 为 31,456 字节，SHA-256 `8617eb0e9db031b471f521aaa1a1ac4ead7116d7a424b0b0a4eebfa4fc6ea227`。当前 002 为 33,177 字节，SHA-256 `2402719c6b477727fc25d3d948bbe7705642f4faa1a2394db6900676600f520d`。

当前版增加 `trg_edit_session_base_revision_scope_update`，并在 Revision INSERT guard 增加 Work、StoryNode、ContentVariant、Document 的活动祖先检查。旧测试缺少对应 deleted ancestor 场景。旧版允许的数据集合可能更宽，差异不只是注释或测试文件。[来源 A–G](reports/2026-11-16-g1-acceptance-development-report.md) · [当前 002](../../crates/migration-runner/database/migrations/002_d10_history.sql)

因此禁止修改 schema_migrations checksum、设等价 checksum 白名单、在源库重放新版 002、只补一个触发器就宣布同谱系，或重新计算历史内容使其“通过”。旧谱系即使通过当前 FK/integrity 也不足以获得兼容资格。

未来若实际需要兼容，另立只读源 intake 与新标准目标导入 profile，仍真正执行目标标准迁移。除精确旧结构和来源外，至少补齐：

- 每个 Session.base_revision 的 Project/Environment 证据，包含历史 UPDATE 后可能留下的错误引用。
- 历史 Revision 的 subject、Project、父 Revision、快照 hash、登记目录及生命周期证据。当前祖先软删除不证明生成 Revision 时已删除，不能以当前状态直接宣布历史非法或自动清除。缺少历史时序证据即报告“无法证明”，保留来源。
- 003 前合法存在的带 command_id 的 EditOperation。当前 003 的 INSERT guard 要求对应 Receipt，不能把这些旧行直接灌入 v3，也不能合成不存在的 Receipt。必须验证按标准 v2 导入后实际执行 003 的顺序是否可无损保留这些行，否则该数据 profile 拒绝。
- 标准目标触发器对已关闭 Session、已消费 Checkpoint、已删除 subject 和 append-only Revision/Receipt 的导入限制。不得通过暂停触发器、临时复活祖先、改写时间、丢弃历史或重放业务命令绕过。

这些证据目前不齐。旧谱系兼容实现为 deferred，不以本文批准生产接纳，也不让兼容开发阻塞标准新库与 004 的独立验证。

## 6. ADR-010 的物理落位：migration 004

建议新增 `004_document_work_scope.sql`，正式 manifest 名称 `document_work_scope`，依赖 003，物理版本为 4。现有 001–003 及原历史字节不改动。004 的实际原始字节 SHA-256 在实现审查时确定，本文不预填。配套物理说明作为 D10 V0.4/ADR-010 实施附录评审，不能静默改写旧 V0.3 或冻结实体字典。

001–003 固定校验和：

| 版本 | 原始 SQL SHA-256 |
|---|---|
| 001 | `22c352686eabfc42d07a9ad675ee322ed572411266c545090905ddf382783bab` |
| 002 | `2402719c6b477727fc25d3d948bbe7705642f4faa1a2394db6900676600f520d` |
| 003 | `f4067b9128a3331a6f9780b314787a94c169afcd7654cf82bdfa5573b73c2462` |

### 6.1 不变量与正反方向

| 对象 | 004 必须持久执行的约束 | 必须覆盖的写入方向 |
|---|---|---|
| Document | work_id 声明式 NOT NULL，指向存在的 Work。Project 由 Work 推导 | Document INSERT、work_id UPDATE，Work 的删除与 Project 归属变更 |
| DocumentNodeLink | Document、Node、Variant 同 Work，同 Project，Variant 与 Node 一致。允许同一节点重复呈现 | Link INSERT/UPDATE，Document.work_id、Node.work_id、Variant.node_id 变更 |
| DocumentItem | VariantItem、Link、Document、Variant 的既有复合关系与同 Work 规则不被破坏。独立内容项仍由当前 Document 拥有 | Item INSERT/UPDATE，以及其源 Link/VariantItem/ContentBlock 所属变化 |
| EditSession | Document/Variant 双目标同 Work，目标 Project 与 Session 一致，base Revision 同 Project/Environment | Session 目标与 base revision 修改，以及目标 Document/Variant/Node/Work 的反向归属变化 |
| Revision 与 revision_subjects | 保留既有 append-only、历史 Project 固定和目录映射。新 Revision 继续遵守活动目标/祖先检查 | 修改 Document Work、Node Work、Variant Node、Work Project 时不能使既有目录、Session 或历史跨 Project |

采用对既有 Document 列追加声明式 NOT NULL，加上必要 INSERT/UPDATE 和反向边触发器。多表 UPDATE 中每条语句都必须保持不变量，不能依赖后续语句修复短暂跨 Work 状态。若合法业务搬移需要新事务协议，另交业务任务设计，004 不新增跨 Work 搬移功能。

保留全部既有 NOT NULL、CHECK、唯一索引、复合 FK、删除限制、内容 origin/owner 区分、循环检测、目录维护与历史不可变触发器。004 如需替换某个 guard，须逐项证明保留原规则并新增归属规则。不能把所有触发器重建成一份未经对照的新集合。Node/Variant/Work 的反向变化和 PK/FK 更新同样纳入验证，不能只在 Document INSERT 阻断。

冻结实体字典的 DocumentNodeLink 含冗余 work_id，当前 001 表没有该列。004 本次用关联检查实现冻结同 Work 语义，不借机重建整个 P0 表或补齐全域字典。该物理映射差异在后续全局 ER/DDL 对照中继续登记，不将当前部分实现写成全域完备。

### 6.2 事务与执行步骤

建议直接使用已审计 3.54.1 的 ALTER COLUMN 能力，避免为 NOT NULL 重建 documents 并牵动大量入向 FK。完整实现仍需 Windows SQLite 实验确认，若不满足要求则停止并修订方案，不能偷偷退回 FK OFF、writable_schema 或仅由 Rust 检查。

1. 持有可信注册与项目锁，核对源为标准 001–003 连续谱系，SQLite 能力满足 004。只读预检完整数据集，不按 deleted_at 过滤归属问题。
2. 沿用当前 Runner 每个有待执行迁移的批次只创建一次备份的契约。批次首次迁移写入前，发布经过 hash、FK/integrity 与身份读回验证的一致性备份。若 004 是该批后续步骤，沿用已发布的批次起点备份，不声称自动产生了 v3 备份。WAL 数据使用 Online Backup，不只复制主文件。manifest 记录实际起点 schema 及三环境/Project 绑定，每次 004 尝试的报告关联该备份、恢复 schema 和进入 004 前确认的 v3。[SQLite Backup API](https://www.sqlite.org/backup.html)
3. 在同一连接、FK ON、synchronous FULL 下进入 BEGIN IMMEDIATE。事务内重验版本、归属和目标数据，执行 004 的 NOT NULL 与 guard 变更，不关闭 FK，不直接编辑 sqlite_schema。
4. 对全部表运行 FK/integrity 和归属检查，核对预期 schema 与触发器/索引差异。检查声明式 notnull 属性真实为 1。业务行 ID、内容、时间、删除状态、Revision 快照 hash、Receipt 和 Operation 记录保持不变。
5. 在同一事务登记 004、真实执行产品版本与 checksum，更新 user_version=4。失败回滚本版本。001–003 的登记不重写。
6. 提交结果不确定时保持项目锁，关闭重开并核对登记、schema 与完整性，只能确认 v3 或 v4。无法确认则 blocked，保留主库和 sidecar，不盲目重放或宣布成功。

从 v1 顺序升级至 v4 时，各版本仍独立提交，该批唯一备份的恢复点为 v1。004 失败并确认回滚后可能留下有效 v3，报告同时记录“当前已确认 v3”与“本批备份恢复点 v1”，两者不混用。不回写登记假装整个升级没发生，也不允许生产创作绕过 004 继续写。

重试视为新批次，先重开、verify 并确认实际版本。若已确认 v3，必须先新建并验证 v3 起点备份，再尝试 004，报告关联这次新备份，原 v1 备份保留。若重开确认 v4 且校验通过，则 004 已提交，不重放，也不创建虚假的“重试前 v3”备份。无法确认版本或验证失败时停止，不能将故障库包装为有效恢复点。

若负责人要求首次多版本升级在进入 004 前就必须拥有 v3 恢复点，应在执行前批准 v1→v3、v3→v4 两个批次的计划。第一批备份 v1，第二批完整核对 v3 并备份 v3，仍为每批一次备份。当前 Runner 不提供指定目标版本接口，这种分批需求须由后续实现任务显式加入可信宿主计划边界并验证，未具备时不执行要求 v3 恢复点的升级。禁止伪造产品版本或最低版本数组来截断计划。没有提前要求时采用原单批模式，不承诺失败后一定存在尚未创建的 v3 备份。

### 6.3 旧数据、软删除与补救

| 情况 | 迁移判定 | 补救边界 |
|---|---|---|
| Document 无 Node/Link，但有有效 Work | 允许 | 保持独立文档，不强行补节点、改变排序或内容 |
| work_id=NULL | 阻断，包括软删除 Document | 输出 Document ID、相关 Link/Item/Session/Revision 的诊断。不得自动选唯一候选 Work 或创建“收容 Work” |
| Work 不存在，或其 Project 不存在/不匹配注册根 | 阻断 | 不插入占位父行，不删除孤儿，不改 Project ID |
| Link/Item/Session 跨 Work 或 Project，历史目录映射不一致 | 阻断 | 给出引用链及冲突记录。另提逐记录修复清单，保留历史事实，不跨 Work 自动迁移 |
| Document/Work/Node/Variant 软删除但归属有效，既有 Revision 合法 | 允许保留历史 | 不删除、不恢复祖先、不修改历史快照。迁移验证区分历史存在性与新写入的活动条件 |
| 历史证据不足或现行 guard 无法无损导入 | 阻断该导入 profile | 保留源与诊断，不以数据清洗换取通过 |

修复不是 004 自动回填的一部分。先在单独授权的副本提出逐记录映射、理由、内容影响、历史引用影响和回退证据，负责人批准后才实施。即使所有关联指向同一 Work，也只是候选证据，不能代替用户决定。不可变 Revision/Receipt 不作事后改写，若拟议修复必须改变既有历史 Project 或快照，停止并请求独立架构裁决。

非法源可能无法通过当前 BackupService 的 ADR-010 验证，不能将它强行标成已验证备份。此时先拒绝正常迁移。另经授权停写后保留完整主库与 sidecar 的取证副本并记录 hash，清楚标为故障证据。取证副本不进入标准 RestoreService 的已发布备份集合。后续修复只在隔离副本进行，保留最初证据。

004 不提供原地 down migration。失败优先 SQLite 回滚，确认已提交后需要回退则 RestoreService 恢复到新的离线路径，再由宿主维护流程切换绑定。原库与新写入留存，恢复点之后的数据损失范围必须明确，经负责人选择恢复点，不自动覆盖当前项目。首次正式数据演练另取授权，只能用受控副本，绝不把正式项目当 Agent 测试夹具。

## 7. 数据安全门槛与实施顺序

实施分成以下小范围任务，全部在独立授权分支和合成环境推进。

1. 负责人审查本文 D1–D5。批准只确立方案，不等于批准真实数据操作。A01 记录明确决定与 PR head。
2. B01/B03 完成标准 manifest 产品策略与 004 的精确 DDL、正反向不变量清单、故障注入方案。G02 复核 001–003 字节不变并验证 004。
3. P0-03/E02/F02 实现宿主注册、初始化、稳定路径和生命周期。P0-08/A03 确定正式产品版本与渠道记录。将这些契约接到 Runner 后再验证生产身份，不能直接把测试 Context 当产品入口。
4. 单独实现精确 P0 只读 intake 与新目标导入，逐 profile 验证。旧 002、无标识 002/003 兼容保持 deferred，只有真实需求和历史保全证据齐备才派发。
5. G02 独立执行下表，核对同一 head 的原生 CI 和原始证据。负责人再审查实现 PR 的完整 SHA、风险与恢复点。任何真实项目副本演练另取数据范围授权。

放行生产写入的必要条件：方案已接受、对应实现已独立验证、产品版本与包/注册契约已批准、所有准入项通过、一致性备份与离线恢复成功、失败及提交不确定场景有证据。任一条件未满足都不生产试运行。

## 8. G02 后续验收矩阵

以下为未来要执行的验收，不是本次测试结果。现有 MR-01..14 全量保留。

| ID | 合成场景 | 必须观察到的结果 |
|---|---|---|
| PM-01 | 三环境各 provision，并互相打开/恢复全部有方向组合 | 自环境成功，跨环境拒绝，fixture ID 拒绝，拒绝前后源数据摘要相同 |
| PM-02 | 001–004 manifest、SQL 原始 bytes、断号、未知版本、改 checksum | 仅连续标准谱系可运行，001–003 hash 不变，旧 002 不被当作同谱系 |
| PM-03 | 低产品版本、stable、同版本不同 build metadata、0.1.0-rc、0.2.0-alpha、伪造 CLI 版本 | SemVer precedence 正确，Production 独立拒绝所有 prerelease，外部值不能扩大能力 |
| PM-04 | runtime 3.46.1/低于 3.53 的旧库检查、内置 004 的 Production provision/升级/导入、锁定 3.54.1 的 004 | 授权旧库检查保留原下限。Production 完整路径能力不足时，在初始化、002/003、导入或恢复性写入前拒绝，不先升级至 v3。候选运行时真正完成 NOT NULL 与完整性验证。未实跑版本不得记通过 |
| PM-05 | 注册丢失、同路径换库、同 Project 复制包、大小写/短路径别名、卷/file ID 改变 | 不误绑、不自动新建、不同时激活两个副本 |
| PM-06 | junction、symlink、ADS、硬链接、UNC、锁或 sidecar 替换、打开前后 rename race | 全部安全停止，稳定句柄和共享标志在真实 Windows 进程竞争下有效 |
| PM-07 | provision/move/restore 每个刷新、发布、指针切换边界强制杀进程，磁盘满/I/O 失败 | 重启从意图和真实文件对账，只认单一已确认代次，不凭时间选库，源不丢失 |
| PM-08 | 0/0/空登记精确 P0、未知多一触发器、缺一索引、混合头部、无标识 2/3 | 只有批准 profile 进入离线导入，其余不补号，源库及 sidecar 保持可验证 |
| PM-09 | P0 全类型业务行、重复呈现、独立文档、旧 Revision 快照、删除状态 | 新目标真实执行迁移，业务字段与来源全量对账，旧快照原文本和批准转换均可解释 |
| PM-10 | NULL、悬空 Work、跨 Work/Project 及软删除的非法归属 | 预检与事务内均拒绝，含坏行 ID，失败不丢原数据、不发布新目标 |
| PM-11 | 有效独立文档与合法软删除历史 | 成功迁移，NOT NULL 在 DB 声明中存在，不要求挂到骨架，不复活历史对象 |
| PM-12 | 文档及全部反向边 INSERT/UPDATE/DELETE/PK 变化 | 约束拒绝非法状态，原 unique/FK/CHECK/触发器、origin/owner 与历史不可变规则仍有效 |
| PM-13 | WAL 已提交未 checkpoint、热 journal、只读恢复请求、错误 application_id | 备份包含提交数据，只读不主动恢复，错误身份不进入可写恢复 |
| PM-14 | 004 中断、COMMIT 返回不确定、重启、003 成功但 004 失败、从确认的 v3 重试及要求 v3 恢复点的分批计划 | 只能确认 v3 或 v4，登记与 DDL 原子一致。v1 起始单批备份只承诺恢复 v1，v3 重试前必须新建有效 v3 备份，已提交 v4 不重放。要求 v3 恢复点但分批能力未验证时不启动。未完成 004 不开启生产创作 |
| PM-15 | 发布备份 pair 及 hash/manifest/绑定篡改、现存恢复目标和 sidecar | 只接受完整且匹配的备份，离线新路径恢复，原库不覆盖，恢复激活需新代次 |
| PM-16 | 未来旧 002 profile 的弱 guard 数据、历史 command_id 无 Receipt、终态历史 | 本次先证明拒绝。兼容另验合法历史无损进入或具体阻断，绝不合成 Receipt 或重写历史 |

G02 报告应包含固定 head、Windows/SQLite 实际版本、命令与退出码、每项断言、故障前后摘要、恢复路径和未覆盖项。通过内部技术验收仍不代替负责人审查，P0-02 也不因本提案自动成为 accepted/done。

## 9. 负责人需要作出的决定

| 决定 | B01 建议 | 实质影响 |
|---|---|---|
| D1 项目身份 | 接受三环境 VSSD/VSSS/VSSP，与 Foundation fixture ID 分离 | 决定正式项目文件识别方式，不重写现有夹具 |
| D2 产品版本 | 正式首发 0.1.0 支持 001–004，Production stable 独立门槛 | P0-08 若改变首发时点，必须重新批准版本映射 |
| D3 绑定与生命周期 | 接受宿主唯一激活注册、Windows 稳定文件身份、操作意图与最后切换指针 | P0-03 承接包布局、资产一致性和恢复激活，不预先冻结其最终文件布局 |
| D4 历史兼容范围 | 首批仅精确 P0 离线导入到新标准库。旧 002、无标识 2/3 和未知 profile 为 deferred | 不自动认领旧库。需要更广兼容时另提供数据样本授权与保全证据 |
| D5 ADR-010 物理版本 | 新增 004，SQLite 能力下限 3.53.0，锁定候选 3.54.1 验证，坏数据不自动修复，无原地降级 | 保留 001–003 字节和冻结语义，新增正式迁移、恢复及独立验收工作 |

不重新询问 Document 是否属于 Work、是否引入全局 entity_registry、CommandReceipt 是否独立等已有 ADR 决定。若某项建议被调整，只修改其相关提案与验收契约，再由负责人确认，不能将方案讨论视为运行数据迁移的授权。

## 10. 本次交付与验证范围

B01 本轮只新增本文。已读取指派工作树的 AGENTS、岗位定义、任务协议、Runner 及 SQL、ADR-010、FND-009、来源报告，以及 A01 指定目录中的 p0/runner/d10/adr10 全文与 road/entity/global 摘录。官方 SQLite、SemVer 和 Windows 文档仅作只读核对。未执行 SQL、迁移、Rust/Python 测试或正式数据库访问，未修改 Pages、元数据、代码或原始归档。

执行记录：`git rev-parse HEAD`、`git branch --show-current`、`git status --short` 返回指定 SHA、分支与起始干净状态，退出 0。使用 `Get-Content`、`rg --files`、`rg -n` 读取上述指派来源，成功退出 0。文档写入后 `git diff --check` 退出 0。针对未跟踪新文件的 `git diff --no-index --check -- NUL docs/development/P0-02-PRODUCTION-MIGRATION-PROPOSAL.md` 退出 1，代表新增文件差异，仅提示 Git 后续 LF 转 CRLF，没有空白错误。Python `-B` 静态全文 UTF-8 读回、16 项验收编号、5 项决定编号与本地链接存在性检查退出 0。`git status --short` 仅列出本文。这里的 Python 检查是文档静态检查，没有调用 SQLite 或运行业务测试。

Commit/PR：截至 B01 交接时，B01 未暂存、提交、推送或创建 PR。后续 A01 实际提交及 PR 引用以其交付回执为准，本文不替代该回执。实现测试未运行的原因是本任务仅授权方案，不存在 004、产品注册或兼容实现。剩余工作为负责人 D1–D5 审查、分任务实施和 G02 独立验证。
