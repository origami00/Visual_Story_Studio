# P0-05 原生业务主体与编辑授权准入提案

状态 `proposed`。2026-12-01，C01。基线 `affaa715812079a9ae55821be2a50bd4a92ea818`。首个用例限定为非 Production 已认证交互用户对已选文档执行 `document.rename`。12 月 1 日交接把业务主体签发、编辑授权授撤和合法会话的正常入口实证列为下一项工作。[交接记录](https://chatgpt.com/space/page_5644d8efcfb081918b7a2081f455af29) · [首条原生命令契约](P0-05-NATIVE-COMMAND-CONTRACT.md)

## 已有边界

P0-03 以环境、登记号、活动代次、包身份与受锁读取或批事务确定当前项目。Windows SID、ACL 及数据库文件身份仅支撑这一层准入。Document 必须归属有效 Work，Project 通过 Work 确定。ADR-009 定义命令收据与幂等语义。私有 Windows 测试预览已在查收据前检查当前主体。调用者认证属于 `CommandService` 之外的宿主职责。现有 `permit` 和 `seed_document` 是测试夹具。普通 Tauri/CLI 尚未交付该认证和编辑链路。[P0-03 项目激活](P0-03-PROJECT-PACKAGE-AND-ACTIVATION-PROPOSAL.md) · [ADR-010](ADR-010-DOCUMENT-WORK-SCOPE.md) · [ADR-009](https://chatgpt.com/space/page_81d238e552fc8191a0ac0739dca244c0) · [预览编译条件](../../crates/migration-runner/src/windows_host/mod.rs) · [服务实现](../../crates/migration-runner/src/windows_host/command.rs)

## 建议先贯通一个交互用户的改名

1. **签发主体。** 由所有者指定可信的业务身份签发方及首次登记依据。候选方案由原生认证组件验证已登记用户的凭据，用签发方维护的稳定映射取得业务主体 ID，并为本次认证建立可注销、有期限的宿主会话。重启后须重新认证，同一主体可取回同一 ID。显示名、Windows 登录名、环境变量、窗口参数和客户端声明均不能签发主体。证明缺失、过期或签发方不可验证时拒绝。
2. **选择范围。** Tauri 由原生宿主持有每个已认证窗口的选择上下文。CLI 的每次调用也须通过受信原生入口重新取得或验证同一业务认证及显式选择。调用者传入的项目标识只用于定位。宿主从自身应用身份取得 Environment，从已登记并激活的项目取得 `ActivationReceipt`，核对当前 registration_id、generation、项目、文件身份与 schema。切换窗口项目、注销或恢复到新代次后清除旧上下文。CLI 自动化客户端不能仅凭运行在本机就取得交互 User 来源。
3. **打开文档与授予权限。** 在所选项目通过正常业务入口选择或创建 Work 及其 Document，验证同项目归属，再由有权开启编辑的业务入口取得绑定目标的 EditSession。由受信授权方核验既有编辑资格，明确授予该主体对指定环境、项目、注册代次、Work、Document、EditSession 的改名权限。只有获准的授予者可以创建或撤销权限。会话 ID、合法打开一份文档或仅拥有包目录均不足以自授。策略每次按当前主体、操作和完整目标核验授权，未知范围、过期、撤销和策略读取失败一律拒绝。
4. **调用与取回。** 两种适配器都传递原始业务信封。调用者给出环境/项目断言、命令类型与 ID、文档与会话 ID、预期修订和标题。宿主在已核对的选择上下文中解析目标与授权，生成 `CommandPrincipal { id, source: User }`。拒绝额外 actor 字段。首次改名检查活跃会话、租约、归属和修订，在同一事务提交标题、主 EditOperation 与收据。已封存请求的 execute 回放及只读 recover 都先查活动绑定和当前授权，再比较含主体的摘要。有效权限下关闭编辑会话后可取回原结果，新编辑须另行取得可编辑会话。未命中的已授权 recover 返回空且不执行。主体、当前授权或活动绑定未通过准入时，跳过收据查询，不透露收据是否存在。通过准入后，同一作用域中已有相同命令 ID 的收据时，若规范化业务请求或当前主体导致摘要不同，返回 `IDEMPOTENCY_KEY_REUSED`，不返回封存结果。恢复包后重新选择新代次，重新取得当前授权。原业务主体与请求一致时方可取回原结果。[业务请求与结果](P0-05-NATIVE-COMMAND-CONTRACT.md) · [收据准入](P0-02-COMMAND-ACCEPTANCE.md)

## 撤销与并发

现有 `run_bound_write_batch` 在取得并验证活动绑定后执行 `admit`，随后才开启 SQLite IMMEDIATE 事务。项目锁提供包身份保护。若授权方使用独立存储，单次回调返回的许可不能证明撤销与命令提交已经排序。[宿主事务顺序](../../crates/migration-runner/src/windows_host/project.rs)

候选方案让原生授权组件统一协调窗口、CLI 和管理端，以同一授权范围的跨进程同步机制将撤销、注销、写入与结果读取串行化。操作持有效授权直至事务提交或封存结果读取完毕。撤销先完成时，后进入的 execute、回放和 recover 均拒绝。写入先完成时保留收据，撤销完成后的新查询仍拒绝。恢复包不能恢复旧权限。建立统一锁顺序，等待超时、授权服务断连或无法判定先后时关闭准入。提交状态不明按原请求经当前授权查询，禁止换命令键盲重试。另一候选是同一可信事务核验授权版本并提交。采用该方案需证明备份恢复不会复活已撤权限，且外部身份注销也能参与排序。

## 独立验收

使用隔离 Development 临时根与合成用户 A/B、两个项目、不同 Work/Document/EditSession。普通构建经真实适配器操作。不得以直接插库或固定许可替代正常入口。下列函数名均指基线的私有合成测试，本提案仅核对其源码。[测试来源](../../crates/migration-runner/src/windows_host/command_service_tests.rs)

| 场景 | 现有预览证据 | 普通宿主尚须取得的通过证据 |
|---|---|---|
| 正常签发、打开与改名 | `documented_native_rename_example_matches_the_private_command_service` | A 经正常登记、认证、选项目、打开文档与会话并获授权限。Tauri/CLI 分别发起新命令，各得一次修订、一次主操作、一张收据。 |
| 伪造主体、缺凭据或来源错误 | `duplicate_members_and_forged_principals_are_rejected_before_authorization`、`codex_writes_and_production_commands_are_rejected` | 两种入口对伪造 actor、仅有 SID、过期认证、无权 B 均拒绝，权限故障时也须拒绝。检查标题、修订、主操作、收据均无变化。 |
| 项目、文档或会话越界 | `another_valid_session_needs_its_own_authorization`、`scope_and_revision_rejections_leave_the_command_key_unused` | 覆盖跨环境、换项目后重用窗口、跨 Work 文档、其他合法会话。授权与目标不符时拒绝，命令键仍可用。 |
| 丢响应、重认证及会话关闭 | `lost_reply_after_commit_can_be_resolved_after_process_exit`、`rename_replays_even_after_the_edit_session_closes`、`recovery_miss_does_not_execute_and_hit_returns_the_sealed_result` | A 重新认证且授权仍有效，原请求取回逐字相同结果及版本。同作用域同键改载荷或由另一个同样获准的主体提交时，execute 及 recover 均返回 `IDEMPOTENCY_KEY_REUSED`，无封存结果及新增写入。未获准的主体在查收据前被拒绝。关闭会话后同键可回放，新键编辑失败。未知键恢复为空且无写入。 |
| 撤销、注销和旧代次回读 | `revocation_blocks_receipt_replay_and_recovery`、`an_old_registration_cannot_recover_a_receipt_at_the_new_generation` | 跨窗口及 CLI 验证旧会话、旧代次和已撤权限下均无法探知收据。恢复后 A 须重新绑定且取得新代次授权才能取回。 |
| 撤销与事务竞争 | `edit_log_failure_rolls_back_the_receipt_and_the_title` 验证事务回滚。`competing_process_gets_busy_then_the_same_key_replays_on_retry` 验证项目竞争 | 用受控同步点分别让撤销和提交先完成，再覆盖撤销与 recover 竞争。按上节次序核对收据可见性、修订和操作数。故障时无部分提交。 |

## 待所有者裁决

先裁定业务身份的首次登记、签发、重认证和注销责任，以及谁有权授予、撤销、重新授予编辑资格，同时确定 CLI 与 Tauri 共享哪一项可信认证依据。再裁定授权存储的位置、跨进程排序、断连语义和恢复后的授权重建。受信本机组件便于离线开发，采用时须验证跨进程撤销生效。外部签发方可集中管理身份，采用时须明确离线状态下如何判定当前权限。任何新增持久化实体或冻结架构变更均须另行完成版本化设计和审批。裁决前保留普通入口拒绝默认值。通过以上正常入口验收后，再评估接入其他命令与来源。
