# DDP-01-ROUND SQLite 状态库

该 crate 为每轮开发面板保存项目、任务、岗位分配、开发会话、AgentSession、事件和证据。它使用独立的 SQLx 解析图。主干的 DDP-00 准入记录给出来源、消费顺序和验收边界。 [准入记录](../../docs/development/dashboard/DDP-00-ROUND-ADMISSION.md)

## 调用边界

- 启动器提供受信本地目录、应用标识、环境、实例 UUID 和数据代次 UUID。`RoundStore::create` 在首次启动时创建，`RoundStore::open` 检查已存在数据库。Windows 目录归属、ACL、重解析点和跨进程维护锁由 DDP-02 建立。
- 受信注册接口登记项目、任务、岗位、会话及执行来源。一个环境实例登记一个公开岗位号。任务公开编号在项目内唯一。开发会话与 Agent 会话的任务分配都有项目复合外键。来源撤销后，旧回执查询同样被拒绝。
- `append_event` 与任务投影使用同一写事务。V1 支持 `agent.started`、`agent.task_started` 和 `task.started`。Agent 启动任务的事实保留任务与执行会话，显式 `task.started` 才把已就绪任务推进至 `in_progress`。依赖任务须已经 `accepted` 或 `done`。
- 版本化回执对已认证来源、双键、事件作用域、`expected_version` 与解析后的 JSON 使用 SHA-256。JSON 对象按键排序，拒绝重复字段和超出互操作范围的数值。重投相同请求取得原序号与结果，新的任务变更检查当前版本。
- `save_checkpoint` 从持久事件和注册初始状态对账后才能封存。检查点保存经过核对的任务变化及项目水位。重建按水位补读后续事实，核对行和值后在一个事务内切换投影。
- 报告修订的证据关联与正文在一个事务中封存。写入方先暂存关联，再插入修订。新证据可随新修订保存。DDP-05/06/07 分别接入采集、远端观察和报告写入。

## 版本、回滚和恢复

首次初始化在目标目录的临时文件执行版本 1 迁移。DDL、身份、标识与迁移 SHA-256 同事务提交。迁移校验按 LF 计算，使 Windows Git 的 CRLF checkout 得出相同值。既有文件开库先检查主文件头、环境身份、版本与迁移记录。失败返回错误并保留已有文件。

`backup` 从已提交 WAL 视图生成一个独立备份。`restore` 校验独立备份、完整性及外键，写入调用方提供的新数据代次，然后发布到空闲路径。已有目标与源备份受保留。部署恢复时保全旧库和对应 sidecar，由启动器验证重建结果后切换活跃路径。

## Windows x64 验证

在仓库根目录执行。`--offline` 使用已安装的 Rust 工具链和本地依赖缓存。

```powershell
cargo +1.100.0 fmt --manifest-path dashboard/service/Cargo.toml -- --check
cargo +1.100.0 test --locked --offline --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc -j 1 -- --test-threads=1
cargo +1.100.0 test --locked --offline --release --manifest-path dashboard/service/Cargo.toml --target x86_64-pc-windows-msvc -j 1 -- --test-threads=1
```

测试使用临时合成数据库。覆盖归属与依赖约束、双键冲突、授权撤销、任务执行事实与项目状态分离、迁移与投影回滚、检查点重建、并发初始化及备份恢复。实际监听、浏览器认证引导、SSE 和真实项目路径随后续消费阶段验证。

## DDP-02-ROUND Windows 启动

在仓库根目录构建 Windows release 二进制。PowerShell 7 启动器的原生模式由 `-NoBrowser` 启用，默认选择 Development 并等待 Enter 后关闭。`-VerifyOnly` 完成已认证状态检查后关闭。

```powershell
cargo +1.100.0 build --locked --manifest-path dashboard/service/Cargo.toml --release --target x86_64-pc-windows-msvc -j 1
./scripts/dashboard/start-dashboard.ps1 -Environment Development -NoBrowser
./scripts/dashboard/start-dashboard.ps1 -Environment Development -ProjectId <现有项目UUID> -VerifyOnly
```

| 环境 | 回环端口 | Windows 用户目录 |
|---|---:|---|
| Development | 4310 | LocalAppData\VisualStoryStudio\Dashboard\Development |
| Staging | 4311 | LocalAppData\VisualStoryStudio\Dashboard\Staging |
| Production | 4312 | LocalAppData\VisualStoryStudio\Dashboard\Production |

可信目录由 Windows Known Folder API 解析。服务核验托管目录及文件的所有者、DACL、重解析点和链接身份。私有目录继承授权限于当前 Windows 用户 SID。信任范围包含该 SID 运行的本机启动器和服务。运行期间持有环境实例锁及目录句柄。

第一次运行在私有配置目录写入初始化记录，然后调用状态库安全发布逻辑。启动中断后按初始化记录继续，版本、环境、实例或数据代次有差异则拒绝开库。已标记就绪却缺少数据库时进入恢复检查。端口占用和二次启动报告明确错误，现有服务继续运行。

启动器通过重定向的私有输入管道交接一次性随机凭据。服务进程在实际 IPv4 回环 TCP 连接上核验 Windows 所属 PID，再在同一连接完成 nonce 兑换与认证状态检查。终端仅输出经检查的就绪元数据。nonce 有效期 60 秒，进程内只读 Bearer 有效期 300 秒。默认启动授予状态查询范围，显式指定已登记项目 UUID 后可读取该项目。

| 方法与路径 | 访问 |
|---|---|
| GET `/api/v1/system/health` | 匿名最小存活信息 |
| POST `/api/v1/auth/bootstrap` | 可信启动器的一次性兑换，校验精确 Host 与 Origin |
| GET `/api/v1/system/status` | 已认证的实例、环境、库就绪和范围 |
| GET `/api/v1/project` | 已认证且与令牌绑定的项目读取 |

请求和响应使用 Authorization 和进程内有效期。浏览器配对界面与持久游标分别随 DDP-04 和 DDP-03 接入。测试在临时目录和回环端口验证启动、认证、关闭及重启，实际安装目录由后续发布验收覆盖。

## DDP-03-ROUND 事件与恢复

`GET /api/v1/project/overview?snapshot=full` 返回 SQLite 同一读事务中的任务、开发会话和持久水位。客户端安装快照后通过 `GET /api/v1/events/stream?after=H` 首连。断线时使用已应用的 `Last-Event-ID`，并提交快照返回的 `X-VSS-Data-Generation` 和 `X-VSS-Scope-Binding`。游标使用十进制字符串。旧数据代次、旧作用域或热窗口之前的游标返回 410，客户端重取快照。

快照和 SSE 使用本实例的项目只读令牌。提交唤醒用于降低通知延迟，持久 SQLite 顺序扫描用于恢复。每次查询读取有限批次，发送阶段释放库锁。服务关闭和认证过期会结束流。热回放窗口使用七天的数据库接收时间边界，历史事实仍存于状态库。

`POST /api/v1/sessions/{session_id}/events` 接收同一开发会话的单个已登记 Agent 事件。原生受信宿主通过 `Runtime::with_adapter` 配置一个绑定项目、来源、主体、会话和任务的独立短期授权，运行时重新核验来源权限与任务归属。写请求需要精确 Host/Origin、专用 Bearer、独立 CSRF 及 `Idempotency-Key`。受信宿主为每个实例与授权独立生成新的密码学随机凭据，并在发送凭据之前核对连接所属进程。默认 PowerShell 启动模式使用只读范围。适配器凭据的实际分发和浏览器缓存分别由后续接入阶段交付。

重复事件使用原序号回执。状态投影与事件在同一事务提交。客户端提交本地投影及游标后可以用该游标续读。浏览器 IndexedDB、标签页缓存和页面集成在 DDP-04 验证。

## DDP-04-ROUND 浏览器面板

使用 [T04 已核验版本](../../docs/development/audits/t04-frontend-probe/README.md)构建浏览器资源。在仓库根目录使用 PowerShell 7 执行：

```powershell
Push-Location dashboard/web
pnpm install --frozen-lockfile --registry=https://registry.npmjs.org
pnpm typecheck
pnpm test
pnpm build
Pop-Location
cargo +1.100.0 build --locked --manifest-path dashboard/service/Cargo.toml --release --target x86_64-pc-windows-msvc -j 1
```

首次登记 Staging 项目时，在仓库根目录启动并验证该环境。随后使用当前构建的本机程序登记项目。由操作者核对 GitHub 仓库的数字 ID（`$repositoryId`）和项目名称（`$projectName`）。

```powershell
./scripts/dashboard/start-dashboard.ps1 -Environment Staging -VerifyOnly
$dashboardExe = './dashboard/service/target/x86_64-pc-windows-msvc/release/vss-dashboard.exe'
$registration = @{ repository_id = [string]$repositoryId; name = $projectName } |
    ConvertTo-Json -Compress | & $dashboardExe register-project staging
if ($LASTEXITCODE -ne 0) { throw 'Staging project registration failed.' }
$projectId = ($registration | ConvertFrom-Json).project_id
./scripts/dashboard/start-dashboard.ps1 -Environment Staging -ProjectId $projectId
```

登记返回 `project_id` 和 `created`。同一有效仓库和名称重复登记时会返回原项目 UUID。已归档项目和仓库名称冲突会得到错误。命令使用当前 Windows 用户已初始化的 Staging 库。任务、会话和采集来源继续沿各自的受信流程登记。

启动时为 `-ProjectId` 传入所选环境已登记的 Dashboard 研发项目 UUID。打开终端核验并打印的回环地址，在浏览器申请配对，再回同一终端输入 `pair CODE`。使用浏览器显示的八位大写十六进制码替换 `CODE`。终端隐藏键入内容，反馈配对结果。空行或 `stop` 关闭服务。无项目绑定的启动仍可用于原生实例状态检查。

```powershell
./scripts/dashboard/start-dashboard.ps1 -Environment Development -ProjectId <已登记的Dashboard项目UUID>
```

- 服务启动时加载可信构建目录的 `index.html`、`assets/app.js` 和 `assets/app.css`，固定路由从内存提供资源。浏览器通过同一回环源读取 API。
- `POST /api/v1/auth/pairing/request` 和 `POST /api/v1/auth/pairing/claim` 接收仅含 `nonce` 的 JSON 对象。配对请求保留 90 秒，同一实例同时接受一个待批准请求。私有输入管道批准后一次性发放 300 秒的只读令牌，绑定当前实例、环境、项目和数据库代次。刷新或过期后重新配对。
- `GET /api/v1/project/overview?snapshot=full` 同时返回范围内项目、任务、开发会话及证据公开字段。证据公开字段为 `evidence_id`、`kind`、`trust_level`、`captured_at`、`exit_code`。
- 面板在 IndexedDB 同一事务提交快照与已应用游标。网络中断时保留并标记最后一次已观察的数据。恢复使用已提交游标，410 触发重新取快照，认证失败停止续流。各标签页及刷新后的新页面使用独立缓存键。

开发、构建和合成测试使用可信工作树与固定构建配置。发布前复核 Vite/Vitest 的开发依赖公告与生产资产边界。 [GHSA-fc5q-39xc-vjpf](https://github.com/advisories/GHSA-fc5q-39xc-vjpf)

## DDP-05-ROUND 本地采集

Windows 原生入口为 `vss-dashboard.exe collect-local development`。参数选择已初始化的环境，标准输入管道接收一个最多 32 KiB 的 UTF-8 JSON 请求。项目、操作员来源、任务和开发会话须在该环境的 registry 中登记，且任务已分配给该会话。浏览器通过已有的项目快照和 SSE 查看采集结果。

在 PowerShell 7 中，下表三种操作共用同一组绑定。将示例变量取为本机已核对的登记值。`$dashboardExe` 指向本次构建的 `vss-dashboard.exe`。

~~~powershell
$binding = @{
    project_id = $projectId
    source_id = $sourceId
    principal_id = $principalId
    development_session_id = $sessionId
    task_uuid = $taskUuid
    worktree_id = $worktreeId
}
function Invoke-LocalCollection([hashtable]$action) {
    @{ binding = $binding; action = $action } |
        ConvertTo-Json -Depth 5 -Compress | & $dashboardExe collect-local development
    if ($LASTEXITCODE -ne 0) { throw "Local collection failed ($LASTEXITCODE)" }
}
Invoke-LocalCollection @{
    operation = 'register'
    paths = @{
        git_exe = (Get-Command git.exe).Source
        common_dir = $registeredGitCommonDirectory
        worktree = $registeredCheckout
        inbox = $privateEvidenceDirectory
    }
}
$captureId = [guid]::NewGuid().ToString()
Invoke-LocalCollection @{ operation = 'scan'; snapshot_id = $captureId }
Invoke-LocalCollection @{ operation = 'import'; run_id = $runId }
~~~

`register` 固定该项目/工作树下的来源、实际操作员、四个规范路径和 Windows 文件身份。证据收件目录由来源维护，位于 Git 工作树、Git 公共目录之外。每次主动补扫使用新的 `snapshot_id`，重试同一次采集沿用原 ID。命令从数据库时钟记录采集窗口。Git 查询或边界校验失败时返回非零退出码和诊断，事务保留上次成功观测。

`import` 从登记收件目录读取 `<run_id>.json` 和 `<run_id>.log`。两个文件使用同一个小写规范 UUID。生产回执的本地工具记录实际命令和结果，预先移除参数中的凭据。

| JSON 字段 | 取值和来源 |
|---|---|
| `schema_version`、`kind`、`run_id` | 版本 `1`，类型 `test` 或 `build`，本次运行 UUID |
| `project_id`、`source_id`、`worktree_id`、`development_session_id`、`task_uuid`、`environment` | 与受信绑定及目标数据库环境一致 |
| `source_sha`、`command` | 执行时的完整小写 Git 对象 ID，支持 SHA-1 和 SHA-256。命令用字符串数组表示，第一项是程序名 |
| `started_at`、`finished_at`、`exit_code`、`log_sha256` | UTC 时间（以 `Z` 结尾）、进程退出码、同名日志原始字节的 SHA-256 |
| `total_count`、`failed_count`、`skipped_count` | 测试运行可同时提供三项或全部省略。构建省略三项 |

JSON 上限为 64 KiB，日志上限为 16 MiB。已有运行 ID 和相同内容可重投。同 ID 的内容冲突会拒绝。SQLite 记录回执声明的源码 SHA，因此迟到的测试仍归属当时的版本。信任级别 `observed` 对应直接读取的 Git 事实，`reported` 对应运行工具提交的命令结果，`hash_verified` 对应已核对字节的日志。测试计数未知、零用例或全跳过时，成功退出仅更新项目证据，不产生 `test.succeeded`。

补扫适用于采集期间保持稳定的本地工程工作树。采集器过滤资产、凭据、数据库、备份和缓存，保留范围内的相对路径与两字符 Git 状态。Git 对象、配置、命令输出和读取时间均有上限。遇到配置 include、自定义规则重定向、作用于目标文件的外部转换过滤器、不支持的安装布局或文件身份变化时，会给出诊断。两次补扫之间出现又消失的修改属于观测空档。文件监听器及其 T03 验证列在完整 DDP-05 范围。 [采集与验收边界](../../docs/development/dashboard/DDP-00-ROUND-ADMISSION.md)

## DDP-06-ROUND GitHub 只读同步

`vss-dashboard.exe collect-github development` 从标准输入管道接收一个不超过 32 KiB 的 UTF-8 JSON 请求。先在本地 registry 登记项目、操作员来源、会话和已分配的任务。下面的 PowerShell 7 示例使用这些登记值。`$dashboardExe` 是已构建的本机程序，`$readOnlyToken` 由调用方的凭据提供方交付到当前进程内存。

~~~powershell
$binding = @{
    project_id = $projectId
    source_id = $sourceId
    principal_id = $principalId
    development_session_id = $sessionId
    task_uuid = $taskUuid
    pull_number = 43
}
function Invoke-GitHubObservation([hashtable]$action) {
    @{ binding = $binding; action = $action } |
        ConvertTo-Json -Depth 5 -Compress | & $dashboardExe collect-github development
    if ($LASTEXITCODE -ne 0) { throw "GitHub observation failed ($LASTEXITCODE)" }
}
Invoke-GitHubObservation @{ operation = 'register'; target = @{
    repository = 'origami00/Visual_Story_Studio'
    repository_id = 1458086705
    base_branch = 'main'
    interval_seconds = 300
} }
Invoke-GitHubObservation @{ operation = 'sync'; token = $readOnlyToken }
~~~

`register` 固定仓库名称及数值 ID、目标分支、PR、操作员和任务归属，间隔可取 60 至 86400 秒。公开资源允许省略 `token`。私有仓库可使用只安装到该仓库的 GitHub App，授予 `Metadata`、`Pull requests`、`Checks` 读取权限。`sync` 和 `watch` 在当前进程持有凭据。登记记录、事件和浏览器数据均只保存业务字段。 [PR 读取权限](https://docs.github.com/en/rest/pulls/pulls#get-a-pull-request) · [分支规则权限](https://docs.github.com/en/rest/repos/rules#get-rules-for-a-branch) · [Check Runs 权限](https://docs.github.com/en/rest/checks/runs#list-check-runs-for-a-git-reference)

`sync` 执行一次到期检查并输出当前观测 JSON。需要持续补偿时，运行 `Invoke-GitHubObservation @{ operation = 'watch'; token = $readOnlyToken }`。前台进程运行期间按持久化的 `next_sync_at` 续查，按 Ctrl+C 可停止前台进程。重启后复用已有重试期限。同一目标的并发进程共享 120 秒租约，完成写入前再次检查来源授权和领取版本。

采集器在固定的 `api.github.com` 上用 WinHTTP 发起 HTTPS GET。读取 PR、目标分支的生效规则集、同 head 的 check runs，最后重新读取 PR。检查分页每页 100 项，最多 4 页。连接直连 GitHub，每次请求最多 15 秒、响应体最多 2 MiB。整轮的 30 秒时间窗在请求之间以及处理响应时核对。VSS 的 `validate-foundation` 必须对应 GitHub Actions App `15368`。同名运行无法唯一归属、缺少检查、身份不匹配、重复或不完整的分页都会使结果留为未知。该视图的通过判断覆盖明确绑定 App 的规则集 check runs。传统分支保护、旧式 commit status 与完整合并资格另行核对。

已配对的只读浏览器可从 `GET /api/v1/git/pull-requests` 的 `data.pull_requests` 或项目完整快照的 `data.github_pull_requests` 读取同一项目下的视图。任务详情按开发会话和任务筛选。`last_success_at` 是最近一次成功同步时间，`last_success_head` 是对应提交。`fresh_until` 是当前观测的有效期，`next_sync_at` 是允许再次访问网络的时间。断线、权限拒绝、观测过期或 head 冲突会清除当前绿色结论，已提交的历史记录可追溯。出现 429 时，采集器结合 `Retry-After`、GitHub 的重置时间及本地退避安排下次尝试。私有仓库授权、代理网络和长时间运行的部署验证仍待实际环境复验。

## DDP-07-ROUND 每轮报告

`report-round` 在已初始化的 Dashboard 环境中创建开发会话。会话可关联一个或多个已登记任务。收尾时，服务用同一 SQLite 事务读取项目事件截止序号、关联任务、Git、质量与 GitHub 观察，封存 A–G 七节、来源索引及覆盖缺口。报告有稳定的 `report_id`，每个修订保留各自的截止序号、取证时间和 SHA-256。首次收尾的时间在后续修订中仍可追溯。

**创建与收尾。** 在 PowerShell 7 中把示例变量换为当前 Development 环境已登记的项目、操作员来源、实际主体和任务。`$dashboardExe` 指向本地构建的 `vss-dashboard.exe`。

~~~powershell
$sessionId = [guid]::NewGuid().ToString()
$binding = @{
    project_id = $projectId
    source_id = $sourceId
    principal_id = $principalId
    task_uuids = @($taskUuid)
}
function Invoke-ReportRound([hashtable]$action) {
    $json = @{ binding = $binding; action = $action } | ConvertTo-Json -Depth 8 -Compress
    $result = $json | & $dashboardExe report-round development
    if ($LASTEXITCODE -ne 0) { throw "Report command failed ($LASTEXITCODE)" }
    $result | ConvertFrom-Json
}
$createKey = [guid]::NewGuid().ToString()
$session = Invoke-ReportRound @{
    operation = 'create'; key = $createKey
    request = @{ session_id = $sessionId; task_uuids = @($taskUuid); goal = $publicGoal }
}

# 在此会话、任务范围内采集实际 Git、测试、构建与 GitHub 证据。
$finishKey = [guid]::NewGuid().ToString()
$first = Invoke-ReportRound @{
    operation = 'finalize'; key = $finishKey; session_id = $sessionId
    request = @{ expected_session_version = 0; summary = $publicSummary; evidence_ids = @(); revise = $false }
}
~~~

丢失响应时沿用原键、会话和请求内容。即使已发布下一版，重试仍返回原来的业务结果。相同键用于不同内容会返回冲突。迟到的测试或 GitHub 观察随原采集入口写入后，需要以新键、`revise = $true` 和上个 `session_version` 再次收尾才会封存新修订。证据 ID 必须属于本会话和任务范围。原始 Git/测试/构建及远端观察会自动归集，`evidence_ids` 用于明确引用其中的记录。`summary` 是供整个项目阅读的声明，受控原始参数、路径和凭据不宜写入。报告同时保留事实、声明、缺口与建议的类别。任务状态由既有任务流程维护。

**本机读回封存修订。** 使用同一操作员绑定读取已封存的报告。提供 `revision` 读取指定修订，省略时读取最新修订。服务在同一 SQLite 读取事务中核对来源授权、会话归属和任务范围，并验证正文、证据链接与内容哈希。此操作仅返回已封存的公开报告数据。

~~~powershell
$sealedReport = Invoke-ReportRound @{
    operation = 'read'
    session_id = $sessionId
    revision = $first.revision
}
if ($sealedReport.report_id -cne $first.report_id -or
    $sealedReport.content_hash -cne $first.content_hash) {
    throw 'The sealed report does not match its receipt.'
}
~~~

**导入 INT-002 v0.1。** 对既有导出包，创建会话时沿用包中的 `sessionId`，并使用受信登记的真实任务映射。私有管道提交原始 UTF-8 文本；以下代码保留 UTF-8 字节对应的字符、空白和换行。

~~~powershell
$utf8 = [Text.UTF8Encoding]::new($false, $true)
$original = $utf8.GetString([IO.File]::ReadAllBytes($exportPath))
$bridge = Invoke-ReportRound @{
    operation = 'import_bridge'; session_id = $sessionId; package_json = $original
}
~~~

成功结果含 `evidence_id` 和原包 `package_hash`。字节相同的重试复用记录，内容冲突会拒绝。输入上限为 1 MiB，公开投影上限为 60 KiB。导入器把公开任务号、岗位声明、受支持的 Git 观察和缺口映射到本会话。包内目录、命令和日志保持为外部数据。完整报告上限为 1 MiB，超限有明确错误。

**浏览与 API。** 常规配对浏览器可选择会话、修订和 A–G 段落，并沿来源 ID 查看该版封存的来源说明。查看历史版时，SSE 收到新事件仍保留所选版本。历史详情默认列出最近 100 版，超过该窗口可直接输入版本号。`GET /api/v1/sessions` 按会话编号倒序分页，默认 50、每页至多 100，`before` 为排他游标。`GET /api/v1/sessions/{id}` 返回任务、已登记的 AgentSession、会话水位与修订引用。`GET /api/v1/sessions/{id}/report?revision=N` 校验后返回指定封存版本，省略 `revision` 时读取最新版本。历史格式不兼容或完整性校验失败时返回对应错误，仍可在会话列表发现其记录。

需要通过 HTTP 写入的原生调用方可在 `Runtime::with_report_writer` 安装 `ReportWriterOptions`，或以 `vss-dashboard.exe development <project-uuid> --report-writer` 启动服务。原生启动器在原有 bootstrap 行之后，通过同一私有 stdin 管道写入第二行 JSON，字段为 `binding`、`bearer`、`csrf`。后两者是各自独立随机生成的 32 字节值，以 64 位十六进制传入，并与 bootstrap 及现有事件适配器密钥区分。该能力限时 5 分钟。已配对的浏览器凭据继续只读。

`POST /api/v1/sessions` 接受上例的 `request` 对象。`POST /api/v1/sessions/{id}/finalize` 接受收尾或修订的 `request`。两者需要精确 `Origin`、`Authorization: Bearer …`、`X-CSRF-Token`、`Idempotency-Key` 和 `application/json`。正常首次创建返回 201，重复创建及收尾返回 200。写入、重放和来源读取均重新核对当前授权。 [本轮证据与验证限制](../../docs/development/reports/2026-11-18-ddp07-round-development-report.md)
