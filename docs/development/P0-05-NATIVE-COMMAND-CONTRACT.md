# P0-05 首条原生业务调用契约 · `document.rename`

状态 `proposed`，2026-11-25。C04 主责，G03 独立复核。首批提案的对象是主应用中已认证的交互用户，操作为修改一个已选文档的标题。交付范围为请求、响应、权限来源与验收条件。Rust 预览的实证基线是 `225a54fdc5a3c1690175b1982a65d27c76cecad8`。 [P0-05 原路线图](https://chatgpt.com/space/page_53db5d0fae5081918b5f2df6d40783d1) · [ADR-009](https://chatgpt.com/space/page_81d238e552fc8191a0ac0739dca244c0) · [D10 V0.3](https://chatgpt.com/space/page_34d7321f3a308191a304ae1377d8d868)

## 调用上下文与业务信封

| 数据 | 可信来源与使用方式 |
|---|---|
| 环境、项目与活动代次 | 原生宿主取得环境身份。用户选择已登记项目后，组合层持有 `ActivationReceipt`。每次调用先解析业务信封、核对宿主环境，再以 `registration_id` 和 `generation` 查验现行注册与锁，并按已验证绑定比对信封中的 `project_id` 与 schema。 |
| 当前操作者与授权 | 组合层先独立认证当前业务操作者。授权策略接收 `CommandAccess` 中的环境、项目、注册、代次、命令 ID 和类型化目标，核对该主体对目标文档及请求中编辑会话的当前操作权限，返回受信 `CommandPrincipal { id, source }` 或拒绝。普通改名预览只接纳 `User` 来源。 |
| 文档、编辑会话与修改 | 调用者提交 `document_id`、`session_id`、`expected_revision` 和 `title`。首次执行由业务服务检查文档所属 Work、项目、会话状态与修订。`session_id` 标识业务会话，其本身不授予操作权限。 |

Windows 当前用户、受控目录 ACL 和包文件身份用于宿主与数据准入。业务主体的签发、可撤销授权的来源、合法 Document/Work 和 EditSession 的取得，仍是接入真实主应用的依赖。现有 `permit`/`seed_document` 仅用于合成测试。`read_project` 可在可信绑定下读取项目概览，`validate_write_batch` 可验证宿主批事务条件，两者都没有签发业务权限的职责。 [宿主批事务](../../crates/migration-runner/src/windows_host/project.rs) · [当前命令预览](../../crates/migration-runner/src/windows_host/command.rs)

### 首个接线方案

提议先接非 Production 原生窗口中的用户改名。宿主在能够独立识别当前业务用户后，才为该窗口保存所选项目的活动绑定。合法打开文档及编辑会话时，原生策略解析该用户在这个项目、文档、会话上的 `document.rename` 权限。适配器只将业务信封交给服务。授权的建立与撤销属于受信原生操作，不能通过改名信封自授。

注销、撤销授权或切换项目时撤掉相应的调用上下文。恢复包获得新代次时，重新取得活动绑定和当前授权。进程重开可以产生新的会话句柄，但同一业务用户经重新认证后应解析到稳定的主体 ID，否则原收据的摘要无法用于重试。关闭编辑会话与撤销业务权限分别处理，原封存请求的回放遵循下文语义。

接线前的设计决策是明确哪一项产品身份依据能产生稳定主体，以及哪一项授权记录准许该动作、由谁创建和撤销。本提案不指定新增用户表、凭据格式或身份供应商。只有已登记项目而缺少可靠主体或授权时，组合层按拒绝路径处理。

## 等价接口说明

| 服务操作 | 入参 | 成功结果 | 持久化语义 |
|---|---|---|---|
| `CommandService::execute` | 已选宿主上下文、原始 UTF-8 业务信封 | `CommandReply` 的 `result_json`、`result_schema_version`、`replayed` | 首次执行在同一事务写收据、文档与主操作。回放返回原封存结果。 |
| `CommandService::recover_receipt` | 相同业务信封、当前活动绑定与当前授权 | 命中返回 `replayed=true` 的封存结果。授权和绑定有效但未命中时返回 `None`，拟议序列化值为 `null`。 | 绑定只读查询。未命中不执行命令。 |

根 schema 描述请求。`#/$defs/reply`、`#/$defs/recovery` 和 `#/$defs/renameResult` 分别描述拟议的返回对象、回读结果与内嵌的改名结果。校验返回对象时还应解析内嵌 JSON 并按 renameResult 核对。传输展示可解析 `result_json`，重试及恢复须保留原结果字符串及版本。 [机器可读契约与样例](../../crates/migration-runner/contracts/document-rename-v1.schema.json)

```json
{
  "schema_version": 1,
  "environment_id": "development",
  "project_id": "selected-project",
  "command_id": "rename-example-001",
  "command_type": "document.rename",
  "payload": {
    "document_id": "doc",
    "session_id": "editor",
    "expected_revision": 1,
    "title": "第二稿"
  }
}
```

样例中的 `selected-project` 在契约测试中替换为真实合成宿主激活的项目 ID。输入上限为 64 KiB。原始字节直接交给严格解析器，以便拒绝重复成员和整数位置上的浮点写法，例如 1.0。普通 JSON 解析器把重复键折叠成一个值后，结构校验已无法识别原始重复。标识符沿用 `identifier` 规则。标题按 UTF-8 字节数校验，上限 4096，去除首尾空白后须非空，并拒绝 NUL。JSON Schema 的字符串长度按字符计算，结构检查成功后仍须执行这些原生校验，例如三个空格组成的标题和总长 4098 字节的 1366 个汉字均应拒绝。信封各层均限定字段，允许的 `transport.timestamp_ms` 和 `transport.retry_count` 只用于传输。 [JSON Schema 字符串约束](https://json-schema.org/draft/2020-12/json-schema-validation#name-maxlength)

## 执行、重试与恢复

1. 解析信封并核对环境，进入当前注册代次的受锁读取或批事务，检查项目、schema、类型化目标与当前授权。`actor.id` 和 `actor.source` 来自认证结果，业务信封不提供这两个字段。
2. 在 `(environment_id, project_id, command_id)` 作用域查收据。JCS SHA-256 包含业务版本、环境、项目、命令 ID、类型、载荷和当前主体，排除 `transport`。同一授权主体重试同哈希请求时，返回当时封存的结果，即使文档已有更新修订。若权限已撤销，回读和执行都拒绝返回收据。
3. 新请求检查目标归属、可编辑会话和 `expected_revision`，原子提交后给出新标题与修订。会话关闭会阻止新的编辑。对已封存的请求，当前权限仍有效时按回放路径处理。
4. 如提交结果不确定或响应丢失，使用原业务请求与当前有效绑定调用 `recover_receipt`。恢复到新代次后由宿主重新选择已激活的绑定。重开或重新认证时，同一操作者需要能重新辨识为同一个业务主体，且仍有相应权限。 [事务准入](P0-02-COMMAND-ACCEPTANCE.md) · [命令实现](../../crates/migration-runner/src/windows_host/command.rs)

## 调用方可区分的结果

| 现有代码或结果 | 调用方处理 |
|---|---|
| `COMMAND_INVALID` | 拒绝无效信封、未知字段或不支持的输入，先修正请求。 |
| `COMMAND_PERMISSION_DENIED` | 当前授权不足、来源不允许或 Production 预览被拒绝。不得返回已有收据内容。 |
| `ENVIRONMENT_MISMATCH`、`TARGET_SCOPE_MISMATCH` | 重新核对所选环境、项目和目标归属。 |
| `TARGET_NOT_FOUND`、`SESSION_NOT_OPEN`、`REVISION_CONFLICT` | 首次编辑须取得合法目标、编辑会话及最新修订再提交。 |
| `IDEMPOTENCY_KEY_REUSED` | 同一作用域的命令键已绑定其他摘要，拒绝把新载荷当作原操作回放。 |
| `PROJECT_BUSY`、`MIGRATION_COMMIT_UNKNOWN` | 前者按宿主忙状态处理，后者按原请求查收据。其他宿主绑定或恢复错误保留原有稳定代码。 |

服务中的纯读取用 `read_project`。命令 `project.summary` 即使不更改业务对象也会写入收据，须走相应事务与授权。错误详情供诊断，程序分支使用稳定代码。 [错误码来源](../../crates/migration-runner/src/lib.rs)

## 接入真实主应用的验收

| 需要交付的证据 | 通过条件 |
|---|---|
| 发布候选中的身份来源与授权撤销 | 指出原生业务身份由谁签发、如何验证和重新取得，以及哪个授权记录准许该主体操作这个项目、文档和会话。仅传入字符串主体、用户 SID 或固定允许回调不足以达到这一项。 |
| 合法文档与编辑会话 | 从主应用正常入口选定或建立已登记项目、Work、文档和编辑会话。首条改名由受信宿主调用同一事务服务，可核对来源、修订与收据。 |
| 稳定的回放与拒绝 | 响应丢失后可重新认证并用原请求取回原结果。撤销授权、改用无权会话或持旧注册代次时均拒绝。旧会话关闭与权限撤销分别验证。 |
| 传输边界 | 后续 Tauri/CLI 适配器传递业务信封并从各自受信上下文取得来源。Codex 写入的预览、确认、审计另行按 P0-05 任务接入。CLI 的命令名和退出码，以及其他业务命令列入 P0-05 整体契约。 |

当前契约样例由已有 `test + command-preview` 合成 Windows 服务校验，覆盖首次提交、回读以及未授权回读拒绝。该记录用于核对接口语义。主应用正常构建的调用者来源和上述接入验收仍待实现。 [预览范围](../../crates/migration-runner/README.md#commandservice-preview)

使用已具备 `jsonschema` 的 Python 环境，从仓库根运行 `python -B crates/migration-runner/contracts/verify_document_rename_schema.py` 可复验结构与文档样例。原生语义在 Windows 命令预览组的 `documented_native_rename_example_matches_the_private_command_service` 中复验。
