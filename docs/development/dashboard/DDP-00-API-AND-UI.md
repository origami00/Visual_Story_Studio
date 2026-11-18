# DDP-00 REST、SSE、Agent 与 UI 契约

任务 DDP-00，A02 主责，G01 独立审查，状态 proposed。保留 Dashboard V1.0 的路径及方法。下面的查询参数、返回字段、错误码、大小和时间限制都是待审查的具体选择，并非已实现 API。[架构和待裁决项](DDP-00-ARCHITECTURE.md)

## 1 通用请求和响应

请求使用 JSON 与明确 schema_version。响应携带 request_id、instance_id、environment、project_id、schema_version、observed_at 和 data。集合返回 next_cursor 与 snapshot_watermark，游标绑定身份范围、查询条件和排序。错误返回 code、可读 message、request_id、retryable、冲突的 current_version，不回传秘密、堆栈或用户路径。API ID 按 DDP-D01 同时返回公开编号与内部 UUID，路径保留 V1.0 示例的公开任务与岗位号。岗位号在环境实例目录中解析，岗位、会话和证据的查询受已授权项目及对象权限约束。

修改请求须携带 `Idempotency-Key`，PATCH 另带 `If-Match` 对应 row_version。相同主体、方法、规范化路径和键复用时，内容相同返回原结果，内容不同返回 409。幂等收据与对应事实同事务提交，权限撤销后不能凭旧键读取越权结果。新任务返回 201，重复提交返回 200，已接受事件返回 201 或重复时 200，finalize 返回 200 与不可变 report revision。

| 状态码 | 条件 | 客户端行为 |
|---|---|---|
| 400 | 语法错误、非法游标、Last-Event-ID 与 after 同时出现 | 修正输入，不自动换参数重试 |
| 401 | 身份不存在或失效 | 清除运行缓存并重新本机认证 |
| 403 | 已认证但无此项目、任务或来源权限 | 显示只读原因，不提示升级系统权限 |
| 404 | 不存在或为防枚举隐藏的跨域对象 | 保持当前页面并允许返回列表 |
| 409 | 幂等键内容冲突、非法转换、事件业务版本冲突、来源冲突 | 按独立错误码显示原值与新值，由有权人员处理 |
| 410 | SSE 游标早于可重放窗口或实例数据代次已更换 | 请求一致性全量快照，原游标作废 |
| 412 / 428 | If-Match 已过期 / 缺失 | 重取对象后由用户重新确认修改 |
| 413 / 422 | 请求过大 / schema 或语义非法 | 显示具体字段，禁止截断后悄悄提交 |
| 429 / 503 | 限流 / 服务未就绪或写队列满 | 遵循 Retry-After，以原键有界退避 |

任务 PATCH 的旧 If-Match 只使用 412。事件摄取中的 expected_version 是业务字段，其冲突使用 409 `EVENT_VERSION_CONFLICT`，不与 If-Match 条件失败混用。非法转换、幂等冲突分别使用 409 `INVALID_STATE_TRANSITION` 和 `IDEMPOTENCY_KEY_REUSED`。

候选限制为每次最多 100 条事件、请求体 1 MiB、单事件 64 KiB、列表默认 50 最大 200 条。批次任一项非法则整批拒绝，不能部分提交却返回整体成功。正式阈值须经合成压力测试确认。

## 2 保留端点与读取契约

| 方法与路径 | 核心响应与约束 |
|---|---|
| GET `/api/v1/project` | 项目身份、仓库、阶段引用，不返回私人创作数据 |
| GET `/api/v1/project/overview` | 总览聚合、观测时间和水位。proposed 参数 `snapshot=full` 返回第 4 节一致性快照 |
| GET `/api/v1/project/progress` | 已批准权重版本、有效验收依据、数值或 null + unavailable_reason |
| GET `/api/v1/project/phases` | 正式路线图来源版本、阶段和依赖，不新建权威阶段 |
| GET `/api/v1/tasks` | 支持 parent/status/module/agent 筛选、稳定游标分页 |
| GET `/api/v1/tasks/{task_id}` | 目标、负责人、审查人、依赖、范围、验收条件、版本、状态历史引用 |
| POST `/api/v1/tasks` | 有权管理者创建 proposed 任务，重复公开编号拒绝 |
| PATCH `/api/v1/tasks/{task_id}` | 字段级授权与任务转换表校验，正文不得夹带角色或项目变更 |
| GET `/api/v1/tasks/{task_id}/history` | 以 sequence 排序的追加历史，分页固定上界 |
| GET `/api/v1/tasks/{task_id}/evidence` | 可见证据元数据、可信类别、源码版本、覆盖范围 |
| GET `/api/v1/agents` | 已授权项目所分配的岗位及该项目内最近观察，未接入显式未知 |
| GET `/api/v1/agents/{agent_id}` | 已分配且授权可见的岗位角色、模型、能力和本项目连接情况，未知资源指标为 null |
| GET `/api/v1/agents/{agent_id}/sessions` | 已授权项目与对象权限过滤后的 AgentSession 历史 |
| POST `/api/v1/agents/events` | 只能报本人/授权适配器的事件，不能利用 payload 改其他 Agent |
| POST `/api/v1/agents/heartbeat` | 已登记会话、连接代次、心跳序号与能力检查，不能自动创建会话 |
| GET `/api/v1/git/status` | 指定已登记 worktree 的快照、采集窗口、HEAD、clean 观察范围 |
| GET `/api/v1/git/branches` | 本地分支与远端观测分开，远端带 last_success_at |
| GET `/api/v1/git/commits` | 以已登记仓库和受控 ref 查询的提交元数据 |
| GET `/api/v1/git/changes` | 相对文件名与状态，不提供任意路径内容读取 |
| GET `/api/v1/git/worktrees` | 授权工作树、基线、占用任务和冲突，不接受任意绝对路径 |
| GET `/api/v1/git/pull-requests` | PR/base/head、CI 同提交关系与同步时间，只读 |
| GET `/api/v1/quality/overview` | 不同验证类型分列，未知不计通过 |
| GET `/api/v1/quality/builds` | BuildRun、源码 SHA、命令/日志 Evidence |
| GET `/api/v1/quality/tests` | TestRun、实际数量与缺失字段，不用命令成功代替所有测试成功 |
| GET `/api/v1/quality/checks` | 内部 QA、CI、所有者复核和正式验收分类 |
| GET `/api/v1/quality/history` | 固定查询水位的历史趋势，过滤同环境/同源码范围 |
| POST `/api/v1/sessions` | 创建 DevelopmentSession、关联已授权任务和 initiator，分配 session_number |
| GET `/api/v1/sessions` | 开发会话分页，不混入单 Agent 执行会话 |
| GET `/api/v1/sessions/{session_id}` | 任务、AgentSession、事件水位、报告 revision 引用 |
| POST `/api/v1/sessions/{session_id}/events` | 验证 session 归属，供已登记适配器摄取，不能成为通用管理后门 |
| POST `/api/v1/sessions/{session_id}/finalize` | 按第 3 节生成 A–G，不改变任务 accepted/done |
| GET `/api/v1/sessions/{session_id}/report` | 默认最新 revision，可指定 revision，返回覆盖缺口与哈希 |
| GET `/api/v1/events/stream` | 已授权 SSE，Last-Event-ID 续传，第 4 节契约 |
| GET `/api/v1/events/history` | after/before/limit 固定上界分页，只返回授权事件 |
| GET `/api/v1/events/{event_id}` | 用 UUID 查不可变事实及其来源，不接受任意文件 locator |
| GET `/api/v1/system/health` | 匿名仅返回最小存活信息，不披露路径、版本和环境 |
| GET `/api/v1/system/status` | 认证后返回实例、环境、DB/投影就绪、最近错误和水位 |
| GET `/api/v1/system/integrations` | 接入能力、同步时间、错误摘要，凭据仅显示已配置与否 |
| GET `/api/v1/system/config` | 脱敏且只读的有效配置，永不返回密钥 |

V1.0 未列出风险、ADR、通知、完整快照独立端点。本稿推荐由 overview 的完整快照提供这些只读集合，事件 history 提供其历史。页面不得自行拼造写 API。若数据规模要求独立分页端点，由 G01 审查版本化扩展后加入，不能暗中修改端点基线。

## 3 Agent 和 Session 生命周期

DevelopmentSession 的 proposed 运行态为 open、finalized、interrupted，独立于九态任务。AgentSession 保留 V1.0 的 idle、starting、running、waiting、succeeded、failed、cancelled、disconnected。界面的未知连接情况用独立 connection_state 表达，不新增任务状态。

受信适配器先由本机配对登记 source_id、允许的 agent_id、任务、项目、会话和能力。AgentSession 创建通过 Session events 的受限 `agent.started` 处理，必须关联已存在 DevelopmentSession 和派发记录。服务给出 session UUID，后续 Agent 事件的 session_id 明确指该 AgentSession，外层 development_session_id 始终指开发会话。输入示例的歧义在映射层解决，不能从同名字段随意猜测。

心跳建议每 15 秒一次，超过 45 秒未见心跳显示失联，阈值等待验证。没有 heartbeat 能力的适配器不启动失联倒计时。心跳只是活跃观察，不代表正在写代码。终态会话的迟到心跳保留为诊断或拒绝，不恢复 running。服务重启后已运行会话显示最近观察和连接未知，新的合法心跳或重新登记才能恢复连接。

finalize 请求包含 expected_session_version、待核验交付摘要及 Evidence 引用。服务在单个一致性事务选取 cutoff_sequence，检查任务/HEAD/CI/测试/ADR 冲突并生成 A–G 和 coverage。未执行测试、失联 Agent 和无远端数据允许形成带缺口报告，不能形成通过结论。重复 finalize 用同键返回原 revision，晚到事件需显式新 revision。会话 finalized 不阻止记录晚到事实，晚到事实标记不属于旧报告水位。

## 4 快照、游标和 SSE 恢复

事件 ID 是 UUID，SSE `id` 是持久化 sequence_number 的十进制字符串。序号不以 JavaScript Number 储存，避免大整数精度损失。本稿采用 proposed 的应用管理型同源 fetch/SSE 客户端，按 SSE 帧规则解析响应流，由应用控制 AbortController、超时和有界重连，不启用原生 EventSource 自动重连。fetch 只向固定同源地址发送短期内存 Authorization 凭据，设置 credentials=omit 和 redirect=error，不依赖跨端口 cookie，服务逐次核验 audience。收到 id 与持久化完成是两个不同阶段，只有后者能成为恢复位置。

每个浏览器标签页生成独立 cache_id，其 IndexedDB 缓存和游标按 cache_id、data_generation、environment、project_id、scope_binding 隔离，不共享可相互覆盖的投影或写入游标。刷新后只在完整原子缓存和绑定均有效时续用。data_generation 是数据库恢复或重建数据身份时更换的持久非秘密 UUID，正常服务重启不更换。scope_binding 是服务器按已认证主体、项目、权限版本和过滤范围计算的非秘密绑定值，不是权限凭证。快照返回这两个值，每次流连接使用 `X-VSS-Data-Generation` 和 `X-VSS-Scope-Binding` 传回。服务重新从认证状态计算实际权限，客户端不能用这些头扩大可见范围。绑定失效但仍有读取权返回 410 要求重取快照，身份失效返回 401，无读取权返回 403。

流中正常进度使用命名事件 `cursor` 发布授权范围扫描水位，避免全库过滤导致永远停留旧游标，cursor 也只能在先前可见事件处理完成后持久化。

首次加载按以下顺序完成，整个过程不依赖先开流再碰运气获取快照。

1. 认证后请求 overview `snapshot=full`。服务在同一 SQLite 读事务读取投影、权限范围及最大已提交水位 H，返回 snapshot_id、projection_version、watermark=H、retention_floor、data_generation、scope_binding 和 initial_cursor。
2. 快照包括核心页面状态和所有需要首屏展示的集合。若需分片，所有分片绑定同一不可变 snapshot_id 和 H，过期则整个快照重取，不允许每页各读当前状态冒充全量一致快照。
3. 客户端先原子安装完整快照和 H，再用同源 fetch 打开 `events/stream?after=H`，首次不发送 Last-Event-ID。重连时请求无 after 参数的 `events/stream`，显式设置 Last-Event-ID 为 IndexedDB 已提交的 last_applied_cursor。每个连接恰好使用一个游标通道，两者并存即 400。两个绑定头在首次与重连时均必需。
4. 服务先登记提交唤醒，再查询数据库中 sequence 大于游标的已提交事件，并周期性继续扫描。唤醒只是优化，持久库是完整来源，解决历史补发与实时订阅之间的空档。
5. 客户端按序应用投影变更，已处理 sequence 直接丢弃，不能要求整数连续。更新该标签页缓存和 last_applied_cursor 在同一 IndexedDB 事务持久化。收到帧 id 后、事务提交前断开或崩溃，重连仍使用旧的已提交游标，重新接收并应用该事件。若仅保存游标而未保存状态，刷新页面必须重新取快照，禁止用空状态加旧游标续跑。

SSE 推送候选负载为 event_id、sequence_number、entity_type、entity_id、row_version、change_kind、projection_delta 和水位。大集合只发 invalidation，客户端重取对应数据并检查响应水位不低于触发事件。重取未完成时收到的 id 仅留在有界内存队列，不持久化为恢复游标。队列满则中断流，以最后已提交游标重新连接。所有正常事件遵守同一可见性过滤，角色或分配撤销后关闭旧流并清除对应缓存。

服务为每个项目公布 `retention_floor=F`，定义 F 为可续传的最小 last-applied cursor。cursor=F 可续传，cursor<F 返回 410。cursor 超过当前最大 H 返回 400，绝不等待未来序号。数据库恢复后换数据代次，旧代次游标返回 410。初始取快照后到开流前若窗口已裁剪，同样 410 并重新取快照。

fetch 在解析 SSE 前检查 HTTP 状态。410 清除当前快照与恢复游标并重新获取一致性快照，401 停止重连并显示重新认证，403 停止重连、清除被撤销范围缓存并显示无权访问。已建立 SSE 后发现缓冲区溢出或窗口过期，发 `resync_required` 控制事件并关闭连接，控制事件不推进已应用游标。心跳为 SSE 注释，不推进游标。慢客户端不能持有 SQLite 长事务，服务和客户端单连接缓冲各建议最多 1000 条或 4 MiB。浏览器网络故障退避建议 1、2、4 秒到最大 30 秒并加抖动，连续 10 次失败后暂停自动重连并显示手动重连入口。

事实事件长期保留与 SSE 热重放窗口分开。候选热窗口为 7 天，裁剪仅影响快速流读取，不删除事实事件、ADR、验收证据或必要历史。日志与临时文件观察另设保留策略，清理必须检查引用保护。快照哈希与水位确认前不清理重建所需输入。[事件存储和恢复](DDP-00-DATA-AND-EVENTS.md)

## 5 页面与交互流

| 页面 | 正常展示与关键操作 | 空、错误、断线与权限表现 |
|---|---|---|
| 项目总览 | 当前阶段、状态计数、最近会话、风险、验证证据 | 无权重显示尚未定义进度，断线保留最后快照并标时间 |
| 开发阶段 | 路线图依赖、阶段证据和文档版本 | 来源版本冲突并列展示，不自动改阶段 |
| 任务管理 | 树/表/看板/甘特/依赖图共享同一筛选与详情 | 无计划日期不伪造甘特条，版本冲突显示差异并阻止覆盖 |
| Agent 监控 | 注册数、实跑数、连接情况、会话和异常 | 未接入显示未知，无心跳能力单独标识，资源指标缺失为 null |
| Git 监控 | worktree 选择、HEAD、未提交路径、PR/CI 对应 head | 无远端权限显示本地观察范围，旧 CI 不算当前 HEAD 通过 |
| 质量中心 | 测试/构建/静态检查/QA/CI 分列与 Evidence | 未运行和失败区分，日志失效标证据缺口，不自动消失 |
| 风险中心 | 分类、严重度、负责人、来源事实和处理记录 | 未评估风险与无风险区分，只读来源不能直接修改 |
| 架构决策 | ADR 版本、方案、批准依据、替代关系 | 未批准显示待决策，不能用普通 Agent 上报切换基线 |
| 开发历史 | 会话/任务/Agent/Commit 时间线、A–G 修订 | 延迟事件标晚到，旧报告保持可追溯 |
| 系统设置 | 只读环境、连接、保留和版本信息 | V1.0 端点未授予设置写入，配对与管理留在受信本机流程 |

全局视图依次经历加载、空数据或正常展示、断线保留、重连同步、已恢复。错误不清空最后已知状态，页面顶部始终显示环境、观测时间和连接情况。上述 UI 状态标签不写入任务 status。任务提交操作在服务确认前显示提交中，超时显示结果待确认，并使用原幂等键查回，不乐观显示 accepted/done。

键盘可遍历导航、表格操作和详情面板，弹层管理焦点并可关闭，筛选具备文字标签，错误与状态不只靠颜色。SSE 更新不抢焦点，适度通过 live region 通报聚合变化。深色优先并验证文本对比度、200% 缩放与窄屏阅读。树和依赖图均提供等价表格，保持任务编号和证据可直接访问。多窗口各持缓存，服务版本是冲突裁决依据。

## 6 冲突提示与执行边界

本地与远端 HEAD 不同、报告声称测试通过但无执行记录、代码变更无任务、Agent 成功无产物、任务 done 无验收、ADR 文档冲突均创建独立一致性通知。UI 展示双方来源、时间、SHA 与缺失项，由有权限者处理，不自动选择较新时间为真。

V1.0 的 Git/质量页面以只读监控为交付边界。既有规范允许未来通过审核后的白名单触发测试或构建，但当前没有对应执行端点。本稿不新增通用 shell、任意 Git 操作、任意文件下载、权限修改或 PR 合并 API。任何白名单触发方案须另行审查固定可执行程序、参数模板、工作树、环境、授权、超时和日志契约。[安全契约](DDP-00-SECURITY-AND-VALIDATION.md)
