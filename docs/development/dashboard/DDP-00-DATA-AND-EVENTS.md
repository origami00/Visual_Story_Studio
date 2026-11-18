# DDP-00 数据、事件与桥接契约

任务 DDP-00，A02 主责，G01 独立审查，状态 review。所有者已确认 DDP-D01 的身份范围和 DDP-D02 的独立任务执行事件。物理字段、约束、索引和其余协议规则仍待审查。本文作为驾驶舱 DDP-01 的建模输入。[架构范围](DDP-00-ARCHITECTURE.md)

## 1 通用物理约定

候选内部实体主键为 TEXT UUID。任务公开编号 `task_id` 在项目内唯一。Agent 的公开岗位号 `agent_id` 在同一环境实例内唯一，例如一个实例只登记一个 `A01`，两个项目可以分别分配该岗位。物理层用 `task_uuid/task_id`、`agent_uuid/agent_id` 区分内部标识和公开编号。岗位号、执行主体和每次运行的会话身份分别记录。[DDP-D01 裁决](DDP-00-ROUND-ADMISSION.md)

每张项目所属表均持有 `project_id`，通过父表 `(project_id, id)` 唯一键与复合外键约束同项目归属。Agent 在环境实例登记。任务分配和 AgentSession 通过同一项目与岗位的关联引用该登记。会话引用的任务也须属于该项目。审查证据保留项目、实际执行主体、岗位和被审查的 head。时间保存 UTC ISO 8601，客户端显示本地时区。可变投影带 `row_version`、`last_event_sequence`，历史实体追加记录。归档用 `archived_at`，不级联删除事件或验收证据。外键在每个连接启用，缺失父记录不采用关闭外键方式导入。

## 2 实体与索引账本

下表字段是最小物理增补，V1.0 已给定字段仍保留。所有列的非空、枚举、长度和 JSON 结构由 DDP-01 DDL 与契约测试逐项落实。索引按具体查询定义，不把本表数量冒充已创建索引数。

| 表与实体 | 关键归属及新增字段 | 关键不变量 | 拟建索引或唯一键 |
|---|---|---|---|
| projects / Project | UUID、环境身份、仓库 ID、当前阶段 | 不含主应用创作 Project，当前阶段同项目 | app identity + repository identity 唯一 |
| project_modules / ProjectModule | project_id、module_id、名称、归档时间 | 模块跨项目引用拒绝 | project_id + module_id 唯一 |
| development_phases / DevelopmentPhase | project_id、phase_id、排序、权重版本 | 权重未批准为 null | project_id + phase_id 唯一，项目 + 排序 |
| development_tasks / DevelopmentTask | task_uuid、公开 task_id、父任务、阶段、模块、负责人、审查人、版本、验收条件版本 | 同项目父子，负责人和审查岗位已绑定本项目，树无环，九态 CHECK，不自我独立审查 | project_id + task_id 唯一，项目 + 状态 + 更新时间，父任务 |
| task_dependencies / TaskDependency | task_uuid、depends_on_uuid、依赖类型 | 无自依赖、同项目、有向图无环 | 两端联合唯一，depends_on_uuid 反向索引 |
| agents / Agent | agent_uuid、公开 agent_id、角色、model_id、enabled | 一个环境实例内共用岗位目录，模型缺失保持 null | 同一实例库内 agent_id 唯一 |
| project_agents / 项目岗位关联 | project_id、agent_uuid | 外键引用项目与环境实例岗位。分配按此关联校验 | project_id + agent_uuid 唯一 |
| agent_sessions / AgentSession | UUID session_id、project_id、agent_uuid、development_session_id、当前任务、执行态、心跳能力、连接代次 | 项目、已分配岗位、开发会话及当前任务的归属一致，终态不因晚心跳复活 | agent_uuid + started_at，development_session_id，执行态 + last_heartbeat_at |
| development_sessions / DevelopmentSession | UUID session_id、项目内 session_number、initiator、session_status、report_id | 会话可含多任务，finalize 不验收任务 | project_id + session_number 唯一，项目 + started_at |
| development_events / DevelopmentEvent | V1.0 字段、principal_id、canonical_hash、source_epoch、source_sequence、原类型 | event_id 与幂等键不可复用为不同内容，sequence 单调递增 | event_id 唯一，项目 + 来源 + 幂等键唯一，项目 + sequence，任务 + sequence，会话 + sequence |
| file_changes / FileChange | git_snapshot_id、相对路径、两字符 Git status、观察范围 | 路径是元数据，不自动读取内容，rename 可拆分 | git_snapshot_id + 路径 + 状态唯一，任务 + 观察时间 |
| git_snapshots / GitSnapshot | worktree_id、HEAD、branch、detached、clean、采集起止、snapshot_atomic | 分离已提交与未提交状态，原 INT-002 为非原子快照 | worktree_id + 采集结束时间，HEAD |
| build_runs / BuildRun | task_uuid、session_id、source_sha、环境、命令证据、exit_code、日志证据 | 开始记录不能充当通过，源码不匹配时标陈旧 | task_uuid + finished_at，source_sha + 环境 |
| test_runs / TestRun | 同 BuildRun，加总数/失败/跳过数与报告格式版本 | 缺失字段不推断 0，测试数一致性检查 | task_uuid + finished_at，source_sha + 环境 |
| quality_checks / QualityCheck | 检查种类、主体、head、审查人、结论、Evidence | 内部 QA、CI、所有者复核与正式验收分开 | subject_id + head + 检查种类 |
| issues / Issue | 类别、严重度、概率、负责人、状态、关联证据 | 风险未评估为 null，解决须有依据 | 项目 + 状态 + 严重度 |
| architecture_decisions / ArchitectureDecision | ADR 编号、版本、来源 URL、内容摘要哈希、批准证据 | 索引外部权威，Agent 不能自批 | 项目 + ADR 编号 + 版本唯一 |
| evidence / Evidence | kind、来源、可信级别、内容哈希、受控 locator、采集时间、命令参数数组、退出码 | locator 不是任意文件读取能力，证据不因报告改写 | project_id + evidence_id 唯一，内容哈希，主体 + 时间 |
| development_reports / DevelopmentReport | session_id、revision、cutoff_sequence、A–G、覆盖声明、来源列表、哈希 | 修订追加，finalize 后晚到证据不改旧报告 | session_id + revision 唯一 |
| state_snapshots / StateSnapshot | project_id、watermark、schema_version、projection_version、payload_hash | 只包含同一读事务状态，水位不超过提交事件 | project_id + watermark + projection_version 唯一 |
| notifications / Notification | 类别、severity、source_event_id、acknowledged_at | 同一事件同类通知幂等，确认不解决源风险 | source_event_id + 类别唯一，项目 + acknowledged_at |
| dashboard_settings | 环境、key、value、配置版本 | 不保存秘密，不允许 HTTP 改环境根 | 环境 + key 唯一 |
| integration_connections | source_id、类型、能力、凭据引用、last_success_at、同步游标 | 只有受信登记可绑定来源，凭据只存安全存储引用 | source_id 唯一，类型 + enabled |

多对多关系建议增设 `development_session_tasks`、`evidence_links` 和 `report_sources`。任务与会话均按项目复合外键校验。依赖数组作为 API 投影，不在任务行重复存一份可独立修改的 JSON。基础设施建议增设 `schema_migrations`、`projection_checkpoints`、`request_receipts` 与 `worktree_registry`，分别保存迁移校验和、已投影水位、REST 幂等结果和授权工作树身份。这些新增关联表与基础设施表均为 proposed，不扩张主应用 D01–D10。

## 3 事件信封与幂等

| 字段 | 赋值主体与校验 |
|---|---|
| event_id | 上报方持久生成 UUID，重试保持不变。唯一性在该环境实例数据库内强制 |
| event_type / schema_version | 校验注册目录和精确 schema，未知版本返回 422，不猜测降级 |
| source_type / source_id | 由认证身份与登记连接决定，不信任请求冒名 |
| project_id / task_id / agent_id / development_session_id | 服务核验同项目、已分配任务与会话所有权，允许项目级事件缺 task。任务执行事件还须绑定所属 `agent_session_id` |
| occurred_at | 来源声称发生时间，保留原值并提示时钟偏差，不用于覆盖顺序 |
| received_at / sequence_number | 服务在事务中分配 UTC 时间及全库递增整数，客户端无权设置 |
| correlation_id | 同一操作链的关联 UUID，不作为授权或幂等依据 |
| idempotency_key | 来源持久键，唯一作用域为项目 + source_id + key，跨重启不清空 |
| payload_json / canonical_hash | 按版本规范化受信来源、经验证的客户端信封和 `expected_version`。排除服务分配的接收时间和序号。DDP-01 固定编码、哈希算法与测试向量 |
| source_epoch / source_sequence | 可选来源顺序，适配器支持时用于发现重复、回退和间隙，不能替代服务 sequence |

在写事务内核验当前主体对项目、来源及事件结果的权限，再分别查 `event_id` 与 `(project_id, source_id, idempotency_key)`。任一键命中时，须核对两键、受信身份范围和按既有版本计算的规范化内容，匹配后复用原 sequence 与结果。两键指向不同事件或有内容差异时返回 409 `IDEMPOTENCY_KEY_REUSED`，响应不暴露不可见记录。只有新事件才按当前投影核验 `expected_version`。DDP-01 的向量至少包含字段重排、重复 JSON 字段、拒绝超出规范范围的数值、双键分叉、权限撤销及响应丢失后重试。

### 事件目录 V1.1 增量

2026-11-18 所有者批准 DDP-D02。`agent.task_started` 表示某个 AgentSession 开始执行某项项目任务，可以在同一会话中分别关联多项任务。`agent.started` 记录会话启动，`task.started` 沿用项目任务状态转换。SSE 的 `task.updated` 通知已提交任务投影的变化。

`agent.task_started` 须携带完整的版本化事件信封，并解析出同项目的 Agent、AgentSession、DevelopmentSession 与任务。§5.4 示例中的 `session_id` 在适配器中解析为 `agent_session_id`。缺失归属或未知 schema 按正式错误契约拒绝。验收使用一个会话、两项任务，核对一条会话启动与两条任务执行事实。重投同一事实复用原结果，项目任务的状态由原流程控制。

## 4 原子摄取与确定性投影

1. 在事务外验证凭据、大小限制、JSON、来源能力和字段格式。未知来源直接拒绝，不自动注册。
2. 获取单写入队列槽位并开启写事务。重新核验当前授权，查两类幂等键并处理重试或冲突。
3. 对新事件核验当前任务版本、状态迁移、同项目外键、验收证据与事件顺序，再插入并获取 sequence。
4. 在同一事务写投影、证据关联、通知和检查点。投影算法只依赖已验证事件、规则版本及显式事实，不能读取当前时钟来重写历史结果。
5. 提交成功后应答并唤醒 SSE。提交结果不明时按幂等键重查，绝不换键盲重试。提交前崩溃应无事件无投影，提交后崩溃应两者皆有。

任务 PATCH 的旧 `If-Match` 返回 412，缺少该头返回 428。事件摄取携带的业务 `expected_version` 若与当前投影不符，返回独立的 409 `EVENT_VERSION_CONFLICT`，它不是 HTTP 条件请求失败。非法状态转换与幂等键冲突也返回 409，但使用各自错误码。任何一种冲突都不自动 last-write-wins。晚到测试结果可新增历史记录，但不能取代较新 SHA 的结果。Agent 心跳以来源序号和会话终态防止回退，支持心跳缺失的来源只显示最近观察。GitHub 快照按同一来源资源版本、采集窗口和 head 核验，出现无法排序的冲突保留双方并产生 Issue。

长期保留已提交事实、重建输入、报告修订和正式证据。重建从经校验的快照及其水位开始，将之后的事实重放到影子投影，核对各投影行数、任务版本和确定性哈希后切换。重放只更新需要恢复的派生数据，外部通知和执行命令在恢复流程中保持禁用。序号允许有间隙。正常进程重启沿用 `data_generation`，离线恢复发布时与新数据代次对应的投影一并原子生效。DDP-03 可推进热重放下限，历史查询和重建继续使用完整事实。

## 5 任务转换门禁

| 转换 | 执行者与必需证据 |
|---|---|
| proposed → ready | 有任务管理能力的人类身份确认范围、唯一主责、独立审查人、允许路径、验收标准与已满足依赖 |
| ready → in_progress | 已登记会话和已分配执行者，基线 SHA 与工作树已绑定 |
| in_progress → review | 交付物、实际修改范围、声明与观察分开、验证已执行或明确未执行 |
| review → validation | 独立 QA 结论与需验证条目已绑定当前 head/产物版本 |
| validation → accepted | 必需验证成功、无未解决阻断、独立审查及正式验收证据齐全，需所有者批准时必须存在明确记录 |
| accepted → done | 发布/交付引用齐全，验收对象版本不变，由有权管理者确认收尾 |
| ready/in_progress/review/validation → blocked | 指明阻塞原因、证据、责任人，保留 previous_status |
| blocked → 原状态 | 原因已解除且重新检查依赖和版本，记录解除依据 |
| proposed/ready/in_progress/blocked/review/validation → deferred | 有权管理者记录暂缓理由，不删除进行中会话证据 |
| deferred → ready | 重新检查依赖、分配和基线 |
| review/validation → in_progress | 审查或验证要求返工，保留原失败记录 |
| accepted/done → in_progress | 必须显式纠正决定并使旧验收不再适用，保存原因与旧证据，不静默降级 |

表外转换拒绝。Agent 只能请求其执行范围内的开始、阻塞和提交审查，不获得 ready、accepted、done 或他人任务管理权。所有者复核不能伪装为独立技术审查，内部 QA 不能伪装为所有者正式验收。

## 6 INT-002 v0.1 桥接与 A–G

读取现有导出器确认 schema 为 `vss.development-session.bridge`、version 为 `0.1`、schemaStatus 为 `proposed`。导入器须显式选择该版本，保留原包字节哈希、导出 schema、导入映射版本与可信来源登记。文件来自本机不等于内容可信，默认定位为外部陈述。导入不得重新执行 Evidence 中命令或通过 repositoryPath 扩大采集根。[现有桥接说明](../SESSION_EVIDENCE.md) [实际导出器](../../../scripts/development/Export-DevelopmentSession.ps1)

| 区块 | 输入映射 | 必须保留的限制 |
|---|---|---|
| A 本轮概览 | DevelopmentSession.sessionId/taskId/roleId/captureStartedUtc/captureEndedUtc | roleId 映射岗位，不假造 AgentSession 或心跳。缺项目阶段为 null |
| B 开发成果 | DevelopmentReport.B.summary，source 为 operator_declaration | 声明保持归因，不改写成已验证交付。文件观察另从 FileChange 引用 |
| C Git 变更 | GitSnapshot.head/branch/detached/clean、FileChange.path/status、暂存与未暂存路径 | snapshotAtomic=false，PR 与 remoteSync 为 null，不能声称原子快照或远端同步 |
| D 质量验证 | Evidence 的 executable/arguments/startedUtc/endedUtc/exitCode | 这些是 Git 查询命令。testResults 空数组表示未采集，review=null 不等于通过或失败 |
| E 项目进度 | 保留 coverage、progress 空数组和 heartbeat=null | 不生成状态转换或完成百分比 |
| F 风险和问题 | 保留未评估覆盖说明及空数组 | 空集合不代表不存在风险 |
| G 下一步 | 保留 next_actions 空数组及未采集说明 | 不把算法建议当作任务派发 |

同一项目 + schema + sessionId + 原包哈希重复导入返回原映射结果。同一 sessionId 的不同内容返回冲突，需显式修订，不覆盖原包。内部 ID 通过持久映射生成一次后复用。无来源的缺字段写 null 与覆盖说明，不从当前 Git HEAD 补入历史包。

正式报告每个段落带 source_ids、事实或声明类别、cutoff_sequence。A–G 全部存在，未知内容保留未知理由。报告生成读取同一事务水位并记录任务版本与源码 SHA。晚到证据形成下一 report revision，通过原 report_id 的版本列表访问，旧报告哈希保持不变。报告修订不能回写旧任务验收。[Session 与报告接口](DDP-00-API-AND-UI.md)
