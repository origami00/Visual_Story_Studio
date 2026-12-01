# P0-03 Windows 主应用安装与启动准入提案

状态 `proposed`。任务 P0-03-INSTALL-ADMISSION，E02 起草，G05 独立复核。基线 `affaa715812079a9ae55821be2a50bd4a92ea818`。

## 已批准约束与实现现状

Owner 已批准 P0-03-01 至 P0-03-05。项目包使用固定布局、按 Windows 用户与环境保存受信注册、锁下校验文件身份、持久记录操作意图，最后提交唯一活动代次。迁移、搬移与离线恢复按各自的准入和确认流程执行。安装准入沿用这些决议。 [P0-03 合同](P0-03-PROJECT-PACKAGE-AND-ACTIVATION-PROPOSAL.md) · [批准记录](https://github.com/origami00/Visual_Story_Studio/pull/28) · [P0-02 产品迁移约束](P0-02-PRODUCTION-MIGRATION-PROPOSAL.md)

现有 Rust 宿主从编译环境和内置发布记录做能力预检，设置并读回进程 AppUserModelID，通过 `FOLDERID_LocalAppData` 取得当前用户根，固定目录和 `identity.json` 的身份并检查 owner/DACL，拒绝可执行程序目录和数据根重叠。`WindowsProjectHost::open` 不创建持久对象。显式调用 `initialize_registry_from_setup` 才会消费已匹配的首次设置凭据并建立注册库。项目打开时还须核验已完成的注册声明和当前活动绑定。适配器的签发方、首次安装来源和启动入口由本提案交接。 [Windows 宿主](../../crates/migration-runner/src/windows_host/mod.rs) · [Windows 注册凭据读写](../../crates/migration-runner/src/windows_host/setup.rs) · [注册库验证](../../crates/migration-runner/src/windows_host/registry.rs)

Windows Runner 已有合成项目和子进程中断证据。历史 PR #55 的 Windows 作业记录默认 Runner 91 项通过、1 项忽略，另跑双 NTFS 卷恢复。命令预览 19 项通过，Staging 预览及 Production 构建检查通过。宿主单测使用合成凭据后端与 Windows Temp，原生句柄、ACL、锁和 SQLite 运行在 Windows。真实主应用安装、覆盖安装、业务用户的 LocalAppData/HKCU、实际同步提供程序与 NTFS 断电仍需专门证据。驾驶舱 Staging 登记属另一交付。 [Runner 验证说明](../../crates/migration-runner/README.md) · [Windows 工作流](../../.github/workflows/migration-runner-windows.yml) · [PR #55 Windows 证据](https://github.com/origami00/Visual_Story_Studio/actions/runs/45118586321) · [驾驶舱登记范围](https://github.com/origami00/Visual_Story_Studio/pull/54)

## 环境与路径

| 编译环境 | AppUserModelID | 项目 SQLite application_id |
|---|---|---|
| Development（默认） | `com.visualstorystudio.desktop.development` | `0x56535344` |
| Staging（`staging-host`） | `com.visualstorystudio.desktop.staging` | `0x56535353` |
| Production（`production-host`） | `com.visualstorystudio.desktop.production` | `0x56535350` |

每环境的程序目录、快捷方式、升级标识和发布渠道分别核验。每用户的持久根为 `LocalAppData/VisualStoryStudio/<AppUserModelID>/`，包含本环境的 `identity.json`、配置、日志、缓存和注册存储。注册库、锁及默认项目包父目录位于 `projects/`。已登记的 MOVE 包可能位于其他合规 NTFS 目录。HKCU 凭据也按同一 AppUserModelID 分开。工作目录、命令参数、环境变量或前端字段均无权切换编译环境或指派数据根。FND-009 的 fixture ID 仅适用于隔离夹具。P0-08 应核对安装包、渠道、展示版本与内置稳定能力记录。 [FND-009 环境隔离](ENVIRONMENT_ISOLATION.md) · [宿主发布记录](../../crates/migration-runner/README.md)

## 正常入口

1. 根据受信安装事件和目标 Windows 用户判定本次是首次安装、覆盖安装，还是状态不明。先核验安装产物的环境和发布记录。所有宿主数据侧持久操作之前完成纯能力预检。Production 须具备稳定版本 `0.1.0` 或以上、实际 SQLite `3.53.0` 或以上、Production 项目应用 ID 及完整内嵌 `001–004` 迁移。D09 与 CommandService 预览受 Production 编译守卫限制。 [预检](../../crates/migration-runner/src/policy.rs) · [宿主编译守卫](../../crates/migration-runner/src/windows_host/mod.rs)
2. 首装分支由受信安装器或它交接的每用户设置组件执行。正向证据须来自安装系统，能够对应发行物、目标用户 SID、编译环境和本次安装事务，并能判明该用户与环境从未设置。可考虑由已验证的安装事务向原生设置组件移交一次性凭据，并保留足以区分重装和升降级的安装历史。签发前还须核对环境根、凭据、旧安装及注册痕迹均无冲突。仅发现目录、旧安装标记、注册库或 `RegistryClaim` 缺失时，判为证据不足。提权安装由受信交接回到目标用户的上下文，避免把设置写进安装管理员或服务账户的用户配置。 [现有宿主设置契约](../../crates/migration-runner/README.md)
3. 在已获准的首装分支，独占创建对应环境根及 FND-009 `identity.json`，核验受信本地路径、当前用户所有权、DACL 和继承，取得根目录与标记文件各自的卷序列号和 128 位 File ID。以独占首次设置交接，将包含 `format=1`、`user_sid`、`identity`、`root` 和 `root_marker` 的 UTF-8 JSON 作为 `REG_BINARY` 值 `Record` 持久化到 `HKCU\Software\VisualStoryStudio\<AppUserModelID>\FirstSetup`。在同一目标用户与环境下调用 `WindowsProjectHost::open`，再显式执行 `initialize_registry_from_setup`。宿主独占创建并刷新 `RegistryClaim`，消费凭据后初始化注册库和锁，写入并读回已完成声明，再重新打开注册库确认。返回成功后，用户的新建项目仍须发起独立 NEW 操作。 [凭据与声明](../../crates/migration-runner/src/windows_host/setup.rs) · [初始化顺序](../../crates/migration-runner/src/windows_host/mod.rs)
4. 普通启动和覆盖安装后的首启走既有用户入口。先 `open`，再按受信注册选择已有项目，检查注册 ID、活动代次及文件身份后开放业务操作。没有登记项目时可显示空列表或相应诊断。业务写入从受信宿主路由，仍需独立业务身份和授权。正常入口遇到缺失绑定时停止准入，保留现场。 [注册库验证](../../crates/migration-runner/src/windows_host/registry.rs) · [业务命令契约](P0-05-NATIVE-COMMAND-CONTRACT.md)

## 覆盖安装与异常处理

- 覆盖安装仅切换同环境程序文件、快捷方式和安装元数据。安装程序先确认旧进程已退出以及程序目录与持久根分离。保全 `identity.json`、HKCU 已完成声明、注册库、锁及文件身份、活动代次、已登记项目包及其数据库、sidecar、资产、备份、配置和日志。处于其他合规位置的已登记项目包也按原绑定保留。更新后由宿主验证旧绑定。安装过程本身不创建 Project 或自动执行业务数据迁移。 [环境隔离](ENVIRONMENT_ISOLATION.md) · [活动注册与代次](P0-03-PROJECT-PACKAGE-AND-ACTIVATION-PROPOSAL.md#3-本机可信注册和事务)
- 发现旧安装、部分设置、未完成声明、归属与文件身份差异、注册库缺失或损坏、同步归属不可确认、恢复结果不明时，停止写入并保留程序安装记录、声明、记录中的文件身份与现场材料。已经持久化的未完成 `RegistryClaim` 进入人工诊断。若原设置已完整提交但回执丢失，重新走既有用户入口核验已完成声明与注册库，确认后使用原绑定。只剩环境根或首次凭据时，应保全原安装事务证据，具体续办流程待设计。诊断以稳定错误码和证据位置为主，避免披露项目内容。 [初始化与恢复限制](../../crates/migration-runner/README.md)
- 覆盖安装失败时，仅在确认旧程序与现有注册库及项目谱系兼容后才考虑回退程序。未经确认时停止业务入口，保存原库、sidecar 和安装日志，按现有维护流程诊断。旧程序可能无法读取较新注册库格式。程序启动后仍须验证项目写入准入。 [注册库格式及恢复边界](../../crates/migration-runner/README.md)

## 独立 Windows 验收

使用可销毁 Windows x64 测试系统、专用本地用户与固定 NTFS，并使用可追溯的候选程序和无内容合成包。测试系统的 Production 指编译身份，所有测试账户、安装路径、注册数据和项目均为夹具。测试前后采集程序与数据目录、进程 AppUserModelID、SID、环境、版本、SQLite 版本、卷和 File ID、声明状态、活动代次、受管文件摘要、操作退出结果及裁剪后的日志，固定候选 SHA 与安装包摘要。跨版本用不同可追溯的安装包。

| 场景 | 验收结果 |
|---|---|
| 三环境首装及首启 | 各自产生唯一匹配 SID/环境的已完成声明和注册库，凭据只消费一次。单独发起合成 NEW，再启动读得相同活动绑定。 |
| 同用户三环境共存和第二用户登录 | 六个有方向的跨环境访问拒绝并保持文件摘要及活动代次。第二用户的 HKCU 与 LocalAppData 独立，提权交接应在目标用户签发。 |
| 同环境覆盖安装 | 只更新指定环境程序与安装元数据。旧绑定、标记、声明、注册库和锁的身份保留。数据库、sidecar 和受管资产在首个明确业务写入前保持原字节。 |
| 重装、修复和缺失证据 | 模拟已登记安装丢失注册库、声明或标记，以及错 SID、换文件、错环境、安装路径重叠，均停止准入且不重新签发。 |
| 首装并发及中断 | 在凭据持久化后、声明创建后、初始化中和完成记录写入后中止。并发时只允许一个声明。保留部分状态。已完成且回执丢失时，由正常入口确认。整个过程无第二次项目创建。 |
| 预检拒绝和升级回退 | 不支持的发布能力在建立用户数据前被拒。覆盖失败时验证既有数据保全。较旧程序接触不兼容注册格式时停止项目准入。 |

## 待决定与交付边界

后续由 F02/E02 说明安装器及每用户设置进程的分工、可信安装历史和一次性凭据的签发与读回、提权与回到目标用户的机制、首装中断的诊断和可证实续办策略，以及修复、卸载重装和二进制回退的兼容范围。P0-08 确认渠道及包标识后再固定验收产物。真正同步提供程序和断电场景单独取证。本次交付为设计稿，未执行安装、原生运行时验证或访问真实项目数据。
