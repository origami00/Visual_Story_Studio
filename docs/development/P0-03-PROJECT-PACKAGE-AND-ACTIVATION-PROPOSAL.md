# P0-03 项目包与激活契约提案

状态 `proposed`，版本 V0.1，日期 2026-11-16。E02 主责，G01 独立复核，A01 协调，Owner 批准。代码基线 `01dd789d75461ec6ebfc4aa6135dbfc8717cb57d`（PR #26 合并提交）。

## 1. 已批准约束与当前授权

PR #25 的 D1–D5 已获 Owner 批准。D3 已确定宿主可信注册、Windows 句柄身份、持久操作意图、最后切换唯一激活位置，以及离线恢复使用新路径和代次。包布局、注册存储格式、跨包切换、资产一致性和恢复激活的细则由 P0-03 决定。当前统一路线图和任务板均为 `proposed`。本次授权为设计稿，以下具体字段、策略和首批支持范围是提交 Owner 决定的建议。PR #26 提供已绑定数据库的标准 001–004 检查、迁移和数据库级备份恢复，宿主注册与包生命周期还没有产品实现。[P0-02 决议依据](P0-02-PRODUCTION-MIGRATION-PROPOSAL.md) · [当前路线图](https://chatgpt.com/space/page_e81e6792fd7481918b6094ee6a321d4d) · [原始 P0-03 范围](https://chatgpt.com/space/page_53db5d0fae5081918b5f2df6d40783d1) · [任务板](../../DEVELOPMENT_TASK_BOARD.md) · [PR #26](https://github.com/origami00/Visual_Story_Studio/pull/26)

## 2. 项目包 v1

| 包根相对路径 | 用途 |
|---|---|
| `project.vss.json` | UTF-8 包描述。固定文件名，缺失或未知版本进入诊断或显式接纳 |
| `data/project.sqlite3` | 正文 SQLite。WAL、SHM、rollback journal 与数据库同目录，由 SQLite 管理 |
| `.vss-migration.lock` | 包内持久互斥。创建后保持同一文件及身份，释放锁只关闭句柄 |
| `assets/` | 已纳管且不可重建的文件，包括已纳管的派生产物。业务路径以包根相对表示 |
| `backups/pre-migration/backup-*/` | Runner 当前发布的数据库和 manifest pair |
| `backups/package/snapshot-<uuid>/` | 拟议的已发布包快照。保存快照清单、确切 DB pair 与受管文件副本，快照初始范围排除其他快照，避免递归 |
| `exports/`、`cache/` | 导出结果和可重建缓存。导出成果若需要作为项目资产持久保留，必须显式纳管 |

包描述最低字段为 `package_format_version: 1`、`project_id: string`、`environment_id: enum`、`application_id: int32`、`database: "data/project.sqlite3"`、`registration_id: UUID`、`generation: positive int64`、`operation_id: UUID`。对尚未接纳的标准包，原包描述中的注册与操作字段只作为输入证据。新激活用本机注册记录与包描述逐项核对；包描述可复制，其相同 ID 与内容不能授予访问。显示名来自 Project 元数据。改显示名走业务 revision 校验，改目录名走 MOVE。普通复制只生产离线材料；保留原 Project 身份的副本只接受显式 MOVE 或 RESTORE，有独立业务身份的项目复制和跨环境搬运各需专门契约。

只接纳本机固定 NTFS 卷、可信本地父目录下的普通包。拒绝安装目录、同步目录、可移动盘、网络/UNC、外部输入的设备路径、路径穿越及重解析点。相对路径以 `/` 分段，拒绝空段、绝对路径、盘符、反斜杠、`.`、`..`、冒号、控制字符、Windows 保留名及尾部点/空格。路径按 Windows 实际寻址、大小写和别名检查碰撞，并复核最终句柄，避免仅凭字符串前缀或预先规范化判断包含关系。在注册目录、包根及相关祖先、DB、现存 sidecar、锁、备份、资产和恢复目标检查对象类型和归属，对纳管文件要求单硬链接，拒绝替代数据流（ADS）。验收须覆盖路径指向 ADS 以及受管对象已有非默认流；无法可靠枚举或固定身份即拒绝写入。注册目录和维护暂存由当前 Windows 用户控制，验证实际 owner/ACL 来路及预期继承，冲突或宽于产品预期的可写权限转人工；AppUserModelID 不构成 ACL，同用户下的任意程序也不属于本契约能防御的篡改边界。对目录和文件保留可用的稳定句柄并验证共享标志，打开 DB/锁和提交前后回读最终身份；测试 SQLite 自行通过路径打开的 sidecar 与宿主句柄之间的实际边界。[已批准的路径政策](P0-02-PRODUCTION-MIGRATION-PROPOSAL.md#4-windows-可信注册与绑定契约) · [Windows 文件身份](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_id_info) · [按句柄回读路径](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfinalpathnamebyhandlew)

## 3. 本机可信注册和事务

Rust 宿主由 `FOLDERID_LocalAppData` 取得当前用户目录，从 `VisualStoryStudio/<AppUserModelID>/` 得到环境根，验证 FND-009 的 `identity.json`。提议使用 `projects/registry.sqlite3` 和持续保留的 `projects/.vss-registry.lock`，与创作库物理分离。注册库拟使用专用 SQLite `application_id`（候选 `0x56535247`，标记 VSRG）、`user_version=1`、单一注册头以及固定表结构，核对当前用户环境根与注册头的环境和 AppUserModelID。该头部标记独立于项目库和 Foundation fixture，拟用 rollback journal 和 `synchronous=EXTRA`。只有在受信宿主显式执行首次注册初始化、有可信首次设置证据、确认目标从未注册时，才独占发布新注册库。既有注册的库缺失时按丢失处理，缺少可信首次证据时按状态未确认处理；两种情况下均停止准入。坏库或恢复结果未确认也停止，普通打开不创建注册库或从磁盘扫描推断激活指针。[FND-009 环境隔离](ENVIRONMENT_ISOLATION.md) · [Windows Known Folder](https://learn.microsoft.com/en-us/windows/win32/shell/knownfolderid)

| 编译环境 | AppUserModelID | 项目 SQLite application_id |
|---|---|---|
| `development` | `com.visualstorystudio.desktop.development` | `0x56535344` |
| `staging` | `com.visualstorystudio.desktop.staging` | `0x56535353` |
| `production` | `com.visualstorystudio.desktop.production` | `0x56535350` |

注册记录最低类型与约束如下。

| 记录 | 字段及约束 |
|---|---|
| 注册头 | `format_version: uint`、`environment_id: enum`、`app_user_model_id: string`，必须与启动环境及应用根一致 |
| 当前绑定 | 以 `(environment_id: enum, project_id: string)` 为唯一键。含 `registration_id: UUID unique`、`application_id: int32`、`generation: positive int64`、`package_format_version: uint`、`root_path: normalized absolute string`、`database_relpath: normalized relative string`、根和 DB 各自的 `{volume_serial: u64, file_id: 16 bytes}`、`verified_schema_version: uint`、`last_operation_id: UUID`。这一行就是激活指针，写入准入要求已验标准 schema 4 |
| 操作意图 | `operation_id: UUID unique`、操作类型、阶段、注册键、预期旧代次和旧绑定快照（新建为空）、目标代次、暂存位置、最终位置、可核验的目标身份和 DB/清单摘要、备份快照引用（如适用），以及最后一次诊断。每注册键只允许一条进行中意图。失败、弃置及已退役信息保留，已分配代次不重用 |
| 提交记录 | 操作 ID、旧绑定（如有）、新绑定及提交代次。与当前绑定、意图状态在同一事务提交，便于丢失回执后的幂等重查 |
| 已确认捕获 | `snapshot_id: UUID unique`、注册键、捕获代次、操作 ID、快照清单和 DB pair 的 SHA-256、经核验的位置。目录发布并回读后登记；MOVE 通过记录已核验的新位置保留捕获来源，不能靠复制清单替代注册证明 |

普通打开仅凭注册 ID 或可信宿主解析的 Project 键取得上下文。先回读注册、包描述、根和 DB 句柄身份，再验库头、唯一活动 Project、迁移登记 checksum、实际 schema 4、完整性及归属。应用版本与 SQLite 能力沿用已批准的稳定 0.1.0/SQLite ≥ 3.53.0 准入，当前 Runner 锁定 SQLite 3.54.1，Foundation 的 fixture ID 不可作为项目库身份。陌生路径、离线副本、换库、跨环境或同 Project 重复副本先停止。已有健康标准包首次登记必须有明确同环境接纳意图、来源记录和只读谱系检查，确认资产可解释且无活动冲突，随后用同一意图与指针协议登记；需要改变现有绑定的副本改走 MOVE 或 RESTORE。路径普通录入只用于定位候选，不能触发 provision。

任何 Production NEW、MOVE 或 RESTORE（含离线目标）先通过已批准 D2 的完整产品能力预检。宿主使用编译时环境与内置版本，经纯 `product_preflight` 确认稳定版本至少 0.1.0、实际 SQLite 至少 3.53.0、Production 项目应用 ID 及内嵌标准迁移完整覆盖 001–004。身份和版本等无副作用探针可先执行。预检必须先于任何持久副作用，包括初始化注册库、获取可能创建锁文件的锁、写入操作意图、建立暂存和打开可能写 sidecar 的 SQLite 连接。能力不满足则在该边界返回，操作不会留下待激活意图或候选。[产品能力策略](../../crates/migration-runner/src/policy.rs)

### 并发和故障

统一顺序为环境注册锁 → 包锁 → 包内写事务。拟议首版让生命周期操作持有环境注册锁直至结果确认，大包复制可能让同环境写入长期无法取得锁，竞争请求可返回忙。普通写服务按该顺序获取锁、回读活动代次和句柄身份，在同一持锁窗口完成本批写入。后台任务只携带注册键和预期代次，每批重新取上下文，代次变化即停止并由调度方重建任务。维护进入前排空业务连接与资产写入器，关闭可续写的缓存连接，防止退役副本被旧 SQLite 句柄继续写。多包操作先锁来源，再锁本操作独占创建的非活动暂存包；未来若需同时锁多个既有包，先制定统一稳定排序。普通准入拒绝有未决维护意图的 Project，其他进程不得绕开 Rust 服务写库或受管资产。每个业务写连接继续启用 `foreign_keys`、`recursive_triggers` 并验证 revision。

当前 `MigrationRunner` 的公开 inspect/plan/verify/migrate 和 `RestoreService::restore` 会各自拿 `.vss-migration.lock`。宿主先持有再调这些入口会自竞争。建议 D3 的实现 PR 增加受控的、不可伪造的已锁包能力，由一方持锁并将同一能力交给内部操作，含已经校验的环境、身份和路径范围。能力须在调用期间借用且绑定入参，普通入口保留现有自加锁行为并共用实现。Restore 另校验新目标能力，生命周期的锁在组件返回后仍保留到最终回读。需要验证此接口与 Windows 文件稳定化可同时工作。[Runner 入口](../../crates/migration-runner/src/lib.rs) · [包锁与路径检查](../../crates/migration-runner/src/paths.rs) · [RestoreService](../../crates/migration-runner/src/backup.rs)

通过预检后，生命周期先持久登记意图，再建暂存。宿主固定受信目的父目录及其句柄身份，以实测共享标志、命名空间控制和操作锁保持父目录及其祖先稳定。关闭业务和 SQLite 连接，刷新暂存文件，持久记录已验证的暂存根、DB、锁文件身份及摘要。发布前释放阻碍改名的暂存文件/目录句柄，或使用实测兼容改名且保持身份保障的共享方式；在这段窗口维持操作与命名空间控制。执行同卷无覆盖改名，立即重新打开最终根、DB 和锁，按句柄核对最终位置、已记录身份、包绑定和清单。若无法稳定父目录或无法安全跨越暂存至最终位置的句柄窗口，停止并保留现场。在持有验证后的最终绑定时，以单个注册事务对旧键/代次做条件更新，同时写提交记录与关闭意图，重新打开或读取可靠事务结果及最终绑定，再允许业务访问。备份来源和暂存占用通过操作 ID 对账。注册和包所在卷可以不同；刷新、无覆盖改名、SQLite 提交各有单独失败面。Windows 调用成功只证明该操作返回成功，不能证明跨卷或多个对象断电后同进同退；进程终止和真实 NTFS 刷盘/断电需独立取证。[Windows 移动](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-movefileexw) · [Windows 替换](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-replacefilew) · [Windows 刷新](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-flushfilebuffers)

| 重启发现 | 允许行为 |
|---|---|
| 意图已落盘，尚未发布 | 若确认注册仍是旧代次且旧绑定有效，可显式结束本次意图后恢复原位置；或重验暂存并继续。新建没有旧位置 |
| 已发布，旧指针仍确认有效 | 场景未接收目标写入。仅在意图、最终句柄、暂存记录与摘要一致时显式完成切换；放弃时至少核验旧绑定并保留候选 |
| 指针已提交，回执丢失 | 按同一操作 ID 查提交与最终身份。证据一致只放行已提交代次。目标异常则冻结操作并报告，任何恢复旧内容都走新的明确 RESTORE，避免抹去目标可能已提交的写入 |
| 注册结果未确认、意图丢失、根/DB 身份变更、证据矛盾或双重候选 | 受影响 Project 暂停业务写入。若注册完整性无法确认，则环境级停止准入。保持证据交 A01/F02 诊断，禁止凭目录时间、单个包清单或 SQLite 可打开就选库 |
| 磁盘满、I/O、命名冲突、锁占用或陈旧句柄 | 提交前停止，目标既有对象保留；提交结果不确定则按重启对账处理。只在确认旧状态后允许重试，永不自动覆盖目标或清理源、部分副本与未知证据 |

## 4. 生命周期状态

### NEW / provision

| 阶段 | 转换条件和操作 | 中断结果 |
|---|---|---|
| 意图 | 用户明确新建，批准父目录和从未占用的目标名。确认注册键无冲突，分配 Project、注册和操作 ID | 无活动位置 |
| 暂存初始化 | 目的同卷独占创建暂存包，固定锁。在同一初始化事务真正执行原字节 001、创建合法 Project、写正确 application_id、登记 001 并写 `user_version=1`。用 Runner 的标准 002–004 连续升级，保留该路径产生的已发布预迁移备份 | 任一阶段失败保留未活动材料；不可只写头部或登记冒充执行 |
| 验证与发布 | 核对实际 schema 4、完整性、归属，生成绑定描述与初始资产捕获证明。关库和刷新后无覆盖发布，回读身份和记录 | 未提交的最终包只可按操作意图重验 |
| 激活 | 对空旧绑定条件提交唯一注册指针并回读 | 回执丢失按同一操作 ID 查询，无第二次 provision |

### MOVE / 目录重命名、同卷或跨卷

| 阶段 | 转换条件和操作 | 中断结果 |
|---|---|---|
| 意图与冻结 | 用户确认注册位置和目标名，保持同一 Project/环境与下一代次。排空和关闭写入器，复核旧绑定和新父目录，捕获同一一致快照 | 旧指针可核验，意图期间暂停普通打开 |
| 目标暂存 | 建议首版同卷与跨卷均在目的卷生成候选；以 SQLite 一致副本和精确受管资产库存组装，保留须迁移的已发布备份且逐项验证，排除可重建缓存与独立导出结果。跨卷仅复制至目标暂存；同卷首版也保留完整源，其性能代价是额外读写与空间 | 源保留；磁盘不足或有未知目录内容先报告，用户确认后再推进 |
| 发布与切换 | 暂存验证及同卷无覆盖发布，最终校验新根、数据库与锁的文件身份，提交仍为旧代次时的唯一切换 | 旧、新材料共存；提交前只按意图继续或恢复可证实的旧绑定，提交后旧包退役，不接受旧任务写入 |

同卷原目录直接改名会在注册提交前移走旧位置，且必须证明旧副本保留、实际共享标志、大小写改名以及中断恢复。该优化留待独立证据与批准；表中复制暂存是首批建议。

### OFFLINE RESTORE / 恢复后激活

| 阶段 | 转换条件和操作 | 中断结果 |
|---|---|---|
| 申请与来源 | 保存恢复意图和预期当前激活代次；明确选定同 Project、同环境的已发布备份及捕获代次，区分只恢复到离线位置与另行确认激活。允许选取来源可证实的旧代次快照。捕获代次绑定历史内容，预期当前激活代次约束指针提交，两者分别验证。故障原库和 sidecar 原样保留 | 只允许诊断已确认来源；不猜测备份，来源不足停止 |
| 离线恢复 | 在原包外新建受控暂存包。将已核验数据库恢复到不存在的文件名和 sidecar 集合。完整包恢复还原确切资产并核对缺失清单，必要的标准版本升级仅在授权目标上运行；激活前 schema 4 全量验证 | 不完整或证据不足时仅保留离线结果，禁止产品写入 |
| 发布与激活 | 回读最终包身份、同源快照证明和新绑定描述。用户确认使用该恢复点后，宿主才执行有旧代次条件的指针提交，回读后允许新代次 | 旧故障包保留；注册不明时冻结而非尝试覆盖恢复 |

只做离线恢复时，将候选和证据登记为未激活并关闭维护意图，已有健康绑定可继续使用。随后选择激活时建立独立意图，锁下重新读取当前代次、候选和全部来源证据；若用户确认时所见绑定已改变，重新呈报恢复将替代的状态。

当前 RestoreService 只接受可信源包下 `backups/pre-migration/backup-*/database.sqlite` 与同目录 `manifest.json`，排斥已有离线目标或任一同名 sidecar。目标文件用无覆盖发布，源包无需改写正文；公共入口允许创建源锁，因此绝对源字节保全要使用另行设计的只读取证路径。拟议包快照在不同目录，原包不可用的场景也无法假装存在受信源根。D3 后续须提供经独立批准的宿主恢复路径，验证快照来源记录、持有已锁能力和严格源/目标包含关系后复用 DB 校验与复制核心；保持现有公开 RestoreService 的约束。来源注册与捕获证据均遗失的包应保留诊断，便携归档接纳另行设计。[数据库备份恢复实现](../../crates/migration-runner/src/backup.rs)

## 5. 备份、资产一致性与导出

Runner 的 pair manifest 字段为 `project_id`、`environment_id`、`schema_version`、`app_version`、`application_id`、`created_at`、`backup_sha256`。Runner 使用 SQLite Online Backup 得到包含已提交 WAL 内容的一致 DB，备份目标转为 standalone rollback 模式，检查版本、谱系/完整性并校验 SHA-256；先刷新暂存文件，再用同卷目录发布 pair 并读回。它没有包代次、资产清单或完备性字段。不能把任意较晚复制的 assets 配给较早的 pair；备份原始 WAL/SHM 文件也不能替代 Online Backup。[SQLite Online Backup](https://www.sqlite.org/backup.html) · [Runner 备份实现](../../crates/migration-runner/src/backup.rs)

- **包捕获。** 自动调度和手动备份发起同一 Rust 捕获，进行中互斥；建议首版自动触发仅在项目进入可维护空闲窗口，忙则延后，人工可重试。生命周期持锁期间冻结 DB 及资产写入，生成 `snapshot_id`，对同一 Project、环境、application_id、注册代次和一致窗口绑定标准 DB pair、pair manifest SHA-256、库存文件 SHA-256、每项长度及 SHA-256、资产核验/缺失状态。持久登记捕获关联与来源，在发布后重新读回清单和哈希。即使文件已刷新也需检查库存完备性：D09 可用后在同一 DB 快照枚举受管记录、引用与需要保存的历史/保留对象并对账磁盘。未知受管内容或记录无法解释即标记不完整，保留材料。任何坏摘要或无法访问均阻断完整恢复，旧完整快照保留。自动周期、备份数量和清理授权待后续产品细化，空间不足记录失败，不由本契约自动淘汰备份。
- **当前迁移谱系中的外部载荷。** 同一快照还需纳入受管的持久外部载荷，包括 002 支持的 `revisions.snapshot_ref`、`save_checkpoints.buffer_ref`，按现有摘要语义核验并另存实际文件 SHA-256。001 的 `story_nodes.cover_asset_id` 非空意味着至少需要解释一个资产引用。只有获准的引用格式和定位规则可解析；不能将未知格式直接解释为磁盘路径，不能证明内容、路径或引用的包保持不完整状态。[001 SQL](../../crates/migration-runner/database/schema_vss_p0_baseline_retrieved_20261115.sql) · [002 SQL](../../crates/migration-runner/database/migrations/002_d10_history.sql)
- **首批零资产候选。** #26 schema 4 无 D09 Asset 表。建议仅对本宿主从 NEW 建立、其创建凭证受信且全代次都禁用资产写入/接纳、没有外部导入或旁路来源的包开放零资产捕获。在稳定锁下核对受信初始化和每代沿革，证明 `assets/` 为空且无未经解释的文件、资产来源或引用；在同一 DB 快照验证上述三个字段无非空值，并检查获准载荷中的全部持久外部引用，历史和软删除记录同样参与。若载荷不能可靠核验，应把首批缩到可验证的空业务数据集。快照必须保存和复核上述证明、DB 摘要与空库存；表或目录不存在、旧 Runner 备份或手写空清单均不足以满足。既有 DB pair 可做 scratch 恢复与诊断，只有绑定到经过核验的一致包快照或获批准的零资产证明才可激活。D4 导入目标的资产范围单独核验。
- **缺失与校验。** 冻结 D09 的 `available`、`missing`、`hash_mismatch`、`unverified` 分开记录。读取清单时未知状态不降格成已知缺失。初始激活建议要求受管资产均已验证，或明确满足零资产证明。已知缺失须记录捕获当时的权威记录、路径、预期哈希与核验结果，随证据保留为不完整包；缺失、错哈希或未知分别报告。核验失败保留 Asset、AssetLink、历史与业务元数据。后续显式修复先核对候选字节和引用，找回原字节后重新校验，合法替换经受控资产流程留档。保持解除引用、替换与物理删除为独立操作；物理清除另立任务。
- **完整与轻量导出。** 完整导出含固定快照的 DB、绑定描述、资产与校验清单，用其证明完备性，排除缓存、历史备份及独立导出成果。轻量导出含 DB 与清单，明确记录省略的受管资产以及捕获前缺失或错配；只供传递与离线诊断，待确切资产补齐并完成独立接纳后才考虑恢复激活。导出产物的复制身份不直接进入本机注册；便携归档、格式签名和跨环境导入另立任务。

[全局数据架构 V1.1-Frozen](https://chatgpt.com/space/page_7059699c173081918493ef64e73249da) · [D01–D10 实体字典 V1.1-Frozen](https://chatgpt.com/space/page_d1fa59635c688191a010629a67db2d21)

## 6. 实现与验收门槛

Owner 批准本提案具体合同并完成审查后，由 A01 另派 D3 实现 PR 和 G01 独立验证。F02 参与真实 Windows 启动与注册边界，B03 协调 Runner 能力接口。Windows Release 与渠道、实际安装和覆盖安装、LocalAppData 实例隔离须独立验证；本稿无真实数据访问授权。D4 另立依赖 D3 的实现 PR：仅显式授权的精确 001 profile，`application_id=0`、`user_version=0`、存在且为空的标准 `schema_migrations`，只读取证和结构比对，合成样本逐一对账源库及原有 sidecar 字节不变，原来不存在的 sidecar 不能被创建。新目标真实执行标准迁移并核对各业务行、历史快照和批准映射，拒绝不明结构或无法无损接纳者。旧 002、原始 v2/v3 和 43 项测试对应的历史 profile 保持 `deferred`。

| 合成检查 | 独立实施后所需证据 |
|---|---|
| PM-01 与 PM-05 | 产品原生入口三环境 NEW、六个有方向跨环境打开/恢复，拒绝 fixture ID。覆盖注册丢失/恢复不确定、同 Project 副本、同路径换库、卷/File ID 与别名差异，记录拒绝前后摘要和唯一指针 |
| PM-06 | Windows 多进程锁竞争、避免 Runner 二次加锁、旧 worker/连接不能续写；用 junction/重解析点、ADS、硬链接、锁与 sidecar 替换、文件改名竞争证明从路径定位到 SQLite 操作均无逃逸 |
| PM-07 | 在持久意图、刷新、无覆盖发布、身份重读、注册事务及回执各边界杀进程，注入磁盘满、文件/目录冲突、读写失败、损坏注册、指针提交不确定。真实 NTFS 独立检查持久化与断电场景，记录可重现证据；只接纳唯一可证实代次，保全源和未知目标 |
| PM-13 与 PM-15 | committed WAL、未提交记录剔除、热 journal、错误 ID、已发布 pair/清单篡改、目标/sidecar 已存在、恢复新代次。验证包快照跨代混拼、受管文件缺失/错配/未知、零资产证明和 scratch/完整包的不同准入 |

独立报告应固定 SHA、安装环境、Windows/NTFS/SQLite 版本、源与候选身份和摘要、命令/退出码、故障注入点和重启判定。合并 PR #26 与固定提交主干检查是 Runner 基线，D3 的宿主实现和上述验证尚待派发。本文为文档交付，未运行构建、SQL、迁移或运行时验证。

## 7. Owner 待决定

1. **P0-03-01 包格式。** 是否采用 v1 固定目录、`project.vss.json` 字段，以及已发布备份保留、缓存与导出的范围。
2. **P0-03-02 注册与准入。** 是否采用按用户/环境的 `projects/registry.sqlite3`、字段与事务表、显式登记和 schema 4/句柄/代次准入。独立实现须确定注册库身份编码与 ACL 测试。
3. **P0-03-03 并发边界。** 是否采用环境注册锁先行、生命周期排空业务会话、首版同环境写等待或返回忙，以及宿主持锁能力接入 Runner。
4. **P0-03-04 移动与切换。** 是否采用同卷和跨卷均在目标卷复制暂存、无覆盖发布、最后提交指针、旧副本保留；按持久证据恢复，证据不足冻结。
5. **P0-03-05 备份与恢复。** 是否采用同快照 DB pair 和资产库存、受限零资产证明、完整/轻量导出和离线恢复后显式激活；是否接受首批对缺失、错配或未知资产的完整激活阻断。

评审以上细则不会重新开放已批准 D1–D5；本稿未批准实施 PR、D4 数据导入、实际生产写入或资产销毁。
