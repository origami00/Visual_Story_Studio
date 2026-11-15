# FND-009 Windows 环境隔离

2026-11-15 工程规范。主责 F02，审查 G01。FND-005 提供 Windows x64/MSVC、Rust 1.100.0 与 bundled SQLite 的兼容性依据。[统一路线图](UNIFIED_DEVELOPMENT_ARCHITECTURE_V1.md) · [FND-005 版本记录](toolchain-spike-versions.json)

## 启动绑定

Foundation 的三个原生入口在编译时固定环境。入口分别调用 Win32 设置并回读本进程的 AppUserModelID。请求中附带资源所属环境，存储服务先核对它与启动环境一致，再解析路径并访问资源。用户配置内容只作为本环境数据保存。

| 环境 | 环境 ID | AppUserModelID 和目录名 | Foundation SQLite application_id |
|---|---|---|---|
| Development | `development` | `com.visualstorystudio.desktop.development` | `0x56535301` |
| Staging | `staging` | `com.visualstorystudio.desktop.staging` | `0x56535302` |
| Production | `production` | `com.visualstorystudio.desktop.production` | `0x56535303` |

Foundation 隔离层从宿主接受受信的 Windows 本地父目录。产品接入时由启动器解析用户 Local AppData，并以 `VisualStoryStudio` 为应用族目录，再按上表派生各应用根目录。每种构建使用对应身份与安装目录。Windows 测试将三个独立编译的探针放进同一合成根下三个不同的 `install/<app-id>/` 目录，并由每个探针实际读回 Win32 进程身份。探针只接受 Windows Temp 下名称为 `vss-fnd009-*` 的合成根。

## 持久化目录与校验

| 资源 | 相对各应用根的路径 | 约束 |
|---|---|---|
| 根绑定 | `identity.json` | 环境、应用 ID 与布局版本必须匹配。缺少归属的已有目录交人工检查 |
| 配置 | `config/settings.json` | JSON 包含环境绑定。替换配置前核对已有归属 |
| 数据库 | `data/environment-fixture.sqlite3` | SQLite header 的 application_id 与 user_version，以及库内归属行均需匹配 |
| 日志 | `logs/application.log` | 在所属目录追加数据 |
| 资产 | `assets/asset-<key>.bin` | 请求使用 1–64 字符的内部存储键，允许小写字母、数字和连字符。原始资产名由产品元数据保存 |
| 缓存和备份 | `cache/`、`backups/` | 各环境独立预留目录。缓存策略与备份恢复依各自任务接入 |

所有读写从启动环境的固定目录派生。目录与文件拒绝 Windows 重解析点，文件还要求单个 NTFS 链接。SQLite 按固定路径打开，并检查已存在的 journal、WAL 和 SHM 路径。跨环境请求返回 `CrossEnvironment`。当前环境路径若放入外环境配置或 SQLite 文件，归属检查拒绝读写并保留原字节。

这个边界应用于通过 Rust 隔离层的访问。AppUserModelID 是 Windows 进程的应用标识，同一 Windows 用户的文件权限由系统 ACL 决定。产品接入时，Tauri Commands、CLI 与后台任务须使用启动时绑定的存储实例。[Microsoft 的 AppUserModelID 说明](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-setcurrentprocessexplicitappusermodelid)

## 数据库版本与恢复

本轮 SQLite 只含 FND-009 合成归属与测试记录，`user_version=1`。新库在同目录临时文件完成事务、关闭连接后发布。现有数据用事务更新，归属检查发生在打开写事务前和事务中。旧库、未来版本、根标记缺失或格式损坏时，应保留现场交 A01/F02 检查。现有业务数据库的迁移和恢复继续由 MigrationRunner 任务负责。

回退 PR 可撤销隔离层、原生探针和验证入口。测试夹具为每次运行独立创建的合成目录，可按 Windows Temp 中当次生成的路径检查或清理。

## 复验

从仓库根目录使用已经核验的 Windows x64/MSVC 工具链运行。

```powershell
$null = . ./scripts/toolchain/Initialize-VssToolchain.ps1
cargo test --locked --manifest-path foundation/environment-isolation/Cargo.toml --target x86_64-pc-windows-msvc -- --nocapture
```

用三个原生进程入口检查应用标识、独立目录、配置、数据库、日志和资产。验证三种环境各自能创建并更新状态，进程退出后还能读回。对六个有方向的跨环境组合各执行配置、数据库、日志、资产的读和写。另验证错误归属、数据库版本、目录 junction、文件硬链接、数据库 sidecar 和非法资产键。

Windows 发布包、覆盖安装和真实数据迁移由相关发布及 P0-03 任务验收。当前实施代码和 Windows 原生验证见 `foundation/environment-isolation/`。
