# DDP-00 驾驶舱详细架构

任务 DDP-00，主责 A02，独立审查 G01，正式决策与验收由仓库所有者承担。本文状态 review。初稿日期为 2026-11-16，仓库依据为 `887bb976ba152c001f4e79b30e5309a562c5fd89`。DDP-D01 和 DDP-D02 的业务决定已由所有者确认，见[首版准入记录](DDP-00-ROUND-ADMISSION.md)。新增物理字段、状态转换、限制值、目录、错误码和其余协议选择仍为 proposed。

## 1 来源与阅读范围

本轮完整读取 Dashboard V1.0 当前页面、统一路线图当前页面与单人治理修订。V1.0 决定独立 Windows Web 服务、六层结构、React/TypeScript/Vite、Rust/Axum、SQLx/SQLite、notify、REST/SSE、实体名称及 DDP-00 至 DDP-09 范围。以下详细选择只补齐工程契约，不修改主应用 D01–D10、ADR-007/008/009/010，也不补造 P0-02 迁移源码。[Dashboard V1.0](https://chatgpt.com/space/page_6af8c6bf787881918c1ea0a78cca0d43) [统一路线图](https://chatgpt.com/space/page_e81e6792fd7481918b6094ee6a321d4d)

单人治理保留所有者对指定 PR/head 的复核与明确合并授权。内部 G01 审查、CI 和正式验收分别保存。required approvals 的目标值不作为线上已经生效的证据。本任务只交付设计，不执行审批、合并或权限修改。[单人治理修订](https://chatgpt.com/space/page_6af9da7a134c819180d21f22615b0ee5)

## 2 系统边界与部署决策

| 边界 | 拟采用结构 | 不变量 |
|---|---|---|
| 主应用 | Tauri 创作应用及其业务数据库 | Dashboard 不打开其数据库，不共享 Project 主键、不读生产创作内容 |
| Dashboard | 独立 Rust 进程，提供静态前端、REST 和 SSE | 关闭浏览器不停止服务，服务故障不影响主应用 |
| Cargo 解析图 | Dashboard 独立 manifest、lockfile 与 target | 不将 SQLx 与主应用 rusqlite 合并到一个原生 SQLite 链接解析图 |
| 前端 | React 仅调用 Dashboard API | 不直接读 SQLite，不拥有任务验收或命令执行权 |
| 采集器 | 受信本地适配器，声明能力与来源 | 外部文本、Agent 自述和 GitHub 内容不成为指令 |
| 治理 | 文档/PR/CI 事实索引与独立证据 | 事件不能自动批准 ADR 或合并 PR |

驾驶舱使用独立 Cargo 解析图。Windows x64 的首版兼容探针使用 SQLx 0.9.1 与 bundled SQLite 3.54.1，锁定版本及证据见[首版准入记录](DDP-00-ROUND-ADMISSION.md)。[历史依赖审计](../audits/2026-11-15-tauri-dependency-audit.md)

## 3 六层职责与调用方向

| 层 | 输入和输出 | 写入权限 |
|---|---|---|
| Frontend | REST 快照、SSE 投影失效通知、用户操作 | 无数据库权限 |
| Local API | 身份、授权、请求契约、速率限制、错误映射 | 只调用应用服务 |
| Event Engine | 校验来源与版本、幂等检查、事件事务、恢复 | 唯一事件写入口 |
| Project State | 任务门禁、投影、报告、快照与一致性检查 | 与事件同事务更新投影 |
| Collectors | Git/文件/Test/Build/Agent/GitHub 观察 | 只提交有来源的观察，不能直接改投影 |
| Security | Windows 本机身份、授权范围、凭据与路径策略 | 不接受客户端传入的角色提升 |

正常链路为适配器观察 → 身份和格式校验 → 应用服务校验 → 单一 SQLite 写事务 → 事件与投影提交 → SSE 读取已提交事件。SSE 推送失败不撤销已提交事实，浏览器通过持久游标补读。源事件的接收成功仅表示已持久化，不表示其陈述已获正式验收。[数据和事件契约](DDP-00-DATA-AND-EVENTS.md)

## 4 Windows 身份和路径

下面是待 FND-009 所有者核对的 Dashboard 专用候选命名，不是已配置的主应用身份。三环境分别拥有实例锁、数据库、日志、配置、缓存、备份和凭据命名空间。路径由可信启动上下文计算，客户端不能提交任意根目录。

| 环境 | 候选 app identity | 候选数据根 | 回环绑定 |
|---|---|---|---|
| Development | `vss.dashboard.development` | `%LOCALAPPDATA%/VisualStoryStudio/Dashboard/Development/` | `127.0.0.1:4310`，V1.0 默认 |
| Staging | `vss.dashboard.staging` | `%LOCALAPPDATA%/VisualStoryStudio/Dashboard/Staging/` | `127.0.0.1:4311`，proposed |
| Production | `vss.dashboard.production` | `%LOCALAPPDATA%/VisualStoryStudio/Dashboard/Production/` | `127.0.0.1:4312`，proposed |

每个根目录下候选布局为 `config/`、`data/dashboard.sqlite`、`logs/`、`cache/`、`backups/`，运行记录置于 `runtime/`。Production 指驾驶舱发布环境，采集范围为已登记的研发资源。合成测试使用专用临时根。可信启动上下文给出预期应用标识、环境和库实例 UUID。DDP-01 拟在启用 WAL、迁移或业务写入前核验既有文件身份，首次初始化须由受信流程独占创建。ACL、重解析点、回环端口和实例锁由 DDP-02 验证。

同一 127.0.0.1 主机的不同端口不能隔离 cookie。推荐认证改为每个精确 origin 独立的短期内存凭据，通过 Authorization 头提交，服务校验实例、环境、项目及角色范围 audience。浏览器不自动携带会话 cookie，不能只靠端口或 cookie 名区分三环境。bootstrap 交付机制仍待 F02/G01 审查。[RFC 6265 第 8.5 节](https://www.rfc-editor.org/rfc/rfc6265.html#section-8.5)

绑定固定 IPv4 回环地址，未评审前不追加 `localhost`、IPv6、局域网或公网监听。被占用端口返回明确错误，不自动换端口或终止未知进程。实例锁按 Windows 用户 SID、环境及规范化数据根确定。第二次启动只在经认证的状态响应匹配同一实例时打开既有页面，否则保留现场并报告冲突。

## 5 启动、关闭和恢复

1. 解析可信配置，核对环境身份、受信仓库根、目录 ACL 和独占实例锁。
2. 核验已有库的类型、环境、实例身份和版本，或由受信流程独占创建新库。通过后启用 WAL 与逐连接外键，再进行迁移前备份和校验。未知身份或未来版本拒绝写入。
3. 校验快照版本、哈希及事件水位，在投影影子区域重放。完整性失败时停止服务写入并保留恢复证据。
4. 建立 API，注册受信采集器，重新观察 Git 和远端状态。恢复旧 AgentSession 时先显示最后观察与连接未知，不伪造正在运行。
5. 服务就绪后打开浏览器。启动脚本目标仍为 `scripts/dashboard/start-dashboard.ps1`，本任务不创建该脚本。
6. 关闭时拒绝新写请求，等待有界在途事务完成，关闭 SSE、采集器及连接，释放锁。超时退出后以事务日志恢复，不把未响应请求推断为失败或成功。

保留已提交事件，重复请求以原幂等键查询结果。恢复损坏数据库时先保存原文件和诊断副本，校验备份后在离线新位置恢复，禁止服务运行时复制单个 WAL 数据库文件覆盖当前库。[迁移与恢复验证](DDP-00-SECURITY-AND-VALIDATION.md)

## 6 设计决策与待裁决事项

| 决策 | 本稿推荐方案 | 另一方案与影响 | 责任 |
|---|---|---|---|
| DDP-D01 标识 | 内部用 UUID。公开任务号在项目内唯一，公开岗位号在环境实例内唯一。任务和会话经项目与岗位的关联校验同项目归属 | API 保留公开编号。岗位详情和历史按凭据授权的项目读取 | 所有者于 2026-11-18 裁决，A02 登记，G01 复核 |
| DDP-D02 事件目录 | 所有者选择独立 `agent.task_started`，记录 Agent 会话开始执行具体任务。事件目录 V1.1 增量保留独立的 `agent.started` 会话启动和 `task.started` 项目任务状态流程 | 完整信封、归属、鉴权与幂等随实施复核 | 所有者于 2026-11-18 裁决，A02 登记，G01 复核 |
| DDP-D03 快照 | 在既有 overview 增加 `snapshot=full`，携带一致性水位 | 新增 snapshot 端点改变 V1.0 端点集合 | C03/G01 |
| DDP-D04 环境身份 | 采用上述 Dashboard 独立命名与 4310/4311/4312 | 同端口互斥运行更简单但阻止三环境并存 | F02/FND-009/G01 |
| DDP-D05 认证引导 | 受信启动器与一次性本机 bootstrap，精确 origin 短期内存凭据及服务端 audience 绑定 | cookie 需另审不同主机和传输边界，不能依赖不同端口隔离 | F02/G01 |
| DDP-D06 保留 | 事实事件长期保留，SSE 重放窗口可裁剪 | 删除事实事件需单独归档恢复设计 | B03/G01 |
| DDP-D07 进度 | 未批准权重前返回 null 和缺失原因 | 任意任务比例会制造未授权完成度 | A03/所有者 |

DDP-D02 的版本化信封、DDP-D04 库身份和 DDP-D06 事实保留是 DDP-01 的候选输入。DDP-D03、DDP-D05、DDP-D07 由对应责任人在各消费阶段前完成审查。详细请求、UI 状态和桥接映射见两份契约。[API 与 UI](DDP-00-API-AND-UI.md) · [数据和事件](DDP-00-DATA-AND-EVENTS.md)

## 7 实施准入

FND-011 与 G1 已获所有者批准。DDP-01-ROUND 还需 DDP-00 的数据契约独立审查、相同锁文件的 Windows 兼容证据和登记的任务范围。正式服务、DDL 与迁移从各自任务进入验收。[验收矩阵](DDP-00-SECURITY-AND-VALIDATION.md)
