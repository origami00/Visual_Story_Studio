# Windows 原生工具链复验 2026-11-15

- 任务：FND-005-R1；主责：E03 应用集成工程师；状态：validation。
- 基线：`9868b68e078ff526bd1138b8be1778221dd4a696`。
- 分支：`codex/windows-audit`；隔离 worktree：`F:\VSS-Worktrees\windows-audit`。
- 实际执行窗口：2026-11-15 14:15–14:19，Asia/Shanghai。以下不是历史用户报告的重述。
- 允许路径：本报告与 `scripts/audit-windows-toolchain.ps1`。未安装或升级工具，未修改系统 PATH，未创建业务脚手架，未接触创作数据库。

## 结论与状态边界

WebView2、Windows SDK 和可用 MSVC 组件已从本机核实。Rust 绝对路径及使用持久 PATH 的隔离子进程均能解析工具；当前 Codex 派生的新 PowerShell 仍继承旧 PATH，不能按命令名找到 Rust。无调试符号的独立 Rust 编译、链接、运行通过；默认调试链接等待被审计终止，尚未闭环。FND-005 保持 validation，不能据此接受 Windows 完整桌面工具链。

本次记录的是前置条件清点和局部可执行验证。Tauri、Rust SQLite 依赖、前端版本兼容矩阵及锁文件仍未确定；本报告不冻结版本，也不授权跳过后续兼容性审计。

## 本机实测清单

| 项目 | 结果 | 证据范围 |
|---|---|---|
| 执行宿主 | PowerShell 7.6.9，Windows build 26100 | `$PSVersionTable` |
| fresh Windows PowerShell | 5.1.26100.6584 | `powershell.exe -NoProfile -NonInteractive` |
| Git | 2.48.1.windows.1，exit 0 | fresh 子进程 `git --version` |
| Node | v22.19.0，exit 0 | fresh 子进程 `node --version` |
| pnpm | 11.7.0，exit 0 | fresh 子进程 `pnpm --version` |
| rustup | 1.29.3，exit 0 | 绝对路径及持久 PATH 子进程 |
| rustc | 1.100.0，commit `0ef1bc386059596dada8fb65b50425aab2ea637a`，LLVM 23.1.5，exit 0 | `rustc --version --verbose` |
| cargo | 1.100.0，exit 0 | 绝对路径及持久 PATH 子进程 |
| Rust host / target | stable，`x86_64-pc-windows-msvc`，exit 0 | `rustup show` |
| VS2022 Community | 17.13.35818.85，complete / launchable，no reboot required | `vswhere -all -products '*' -format json` |
| VS2026 Build Tools | 18.12.12405.243，complete / launchable，no reboot required | 同上；不等于每个 C++ workload 均齐备 |
| C++ desktop workload | `Microsoft.VisualStudio.Workload.NativeDesktop` 命中 VS2022 | vswhere 按组件查询，exit 0 |
| MSVC x86/x64 | `Microsoft.VisualStudio.Component.VC.Tools.x86.x64` 命中 VS2022；`cl.exe` 文件版本 14.43.34808.0 | vswhere 与文件版本 |
| Build Tools workload | `Microsoft.VisualStudio.Workload.VCTools` 未匹配 | 不将此单项空集解释为所有 C++ 工具缺失 |
| Windows SDK | 10.0.22621.0 与 10.0.26100.0，均有 Windows.h 与 x64 kernel32.lib | 注册表根目录为 `E:\Windows Kits\10`；按实际路径检查 |
| Windows SDK 26100 组件 | 命中 VS2026 Build Tools | `Microsoft.VisualStudio.Component.Windows11SDK.26100` |
| WebView2 Runtime | 157.0.4341.46 | 官方 Runtime GUID 注册表 pv 值及实际 exe 文件版本一致 |

Tauri 官方 Windows 前置要求包含 Microsoft C++ 工具、WebView2 与 MSVC Rust；本机的工作负载命中、文件存在与实际构建结果需分别记录。[Tauri 前置说明](https://v2.tauri.app/start/prerequisites/)

WebView2 检查使用 `HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}`，符合 Microsoft 针对 x64 机器的 Runtime 检测位置；不是把普通 Edge 浏览器误认作 Runtime。[Microsoft WebView2 分发与检测](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution#detect-if-a-webview2-runtime-is-already-installed)

## PATH 复验

1. 当前进程 PATH 不包含 `%USERPROFILE%\.cargo\bin`，持久 User PATH 包含该目录。仅记录布尔值，没有输出完整环境变量。
2. 当前 Codex 进程启动 fresh `powershell.exe -NoProfile -NonInteractive`，`Get-Command rustup,rustc,cargo` 均未解析。独立 gate 返回 **exit 2**。新子进程仍可继承旧父进程环境，不能将“新 PowerShell”自动等同于已刷新登录环境。
3. 单独构造 `ProcessStartInfo`，仅向该子进程传入持久 Machine PATH + User PATH；`rustc --version`、`cargo --version` 均 **exit 0**。未更新当前进程、用户或系统的 PATH。
4. 下一次重启 Codex 后仍需重跑默认 PATH 检查。此次人工构造子进程不等于用户重启后的实际验收。

## 编译与链接实测

临时测试源码仅为：

```rust
fn main() { println!("VSS_FND005_RUST_SMOKE_OK"); }
```

测试位于系统临时目录中独立 UUID 子目录，未放入仓库或创作项目。

| 命令与时间（UTC） | 实际结果 | 解释 |
|---|---|---|
| `& "$env:USERPROFILE\.cargo\bin\rustc.exe" --target x86_64-pc-windows-msvc <temp>/smoke.rs -o <temp>/smoke.exe`；06:16:29 开始 | 默认 VS2022 `link.exe` 带 `/DEBUG` 持续等待；06:17:34 仅终止已验证属于本任务的 linker，随后 rustc exit 1 | 审计主动终止后的错误码不能证明链接器自然失败原因；此运行不通过 |
| 运行上述已生成 `smoke.exe`；06:17:35 | 输出 `VSS_FND005_RUST_SMOKE_OK`，exit 0 | 可执行产物存在和可运行，不能抵消编译 exit 1 |
| 同一源码 `rustc --target x86_64-pc-windows-msvc -C strip=debuginfo <temp>/smoke.rs -o <temp>/smoke-stripped.exe`；06:17:42–06:17:43 | rustc exit 0，程序输出标记，程序 exit 0 | 无调试符号路径通过，总耗时约 1.8 秒；不足以验证 Tauri 或默认 debug 构建 |

观察到的 linker 是 VS2022 14.43.34808，不能根据“安装了 VS2026”就假设 Rust 实际使用了新版本 linker。调试链接等待是否由 PDB、工具版本或其他原因造成，本轮没有确诊，不应据 rustc 结束时的通用提示直接安装/修复 Visual Studio。

初次清点曾检查默认 `C:\Program Files (x86)\Windows Kits\10` 而没有找到 SDK；随后通过注册表找到 E: 安装并验证文件。也曾检查 VS2026 的 14.52 目录中 `cl.exe`，该文件不存在。两项探测的非零整体退出均已保留为探测发现，不能误记为 SDK 或全部 MSVC 不存在。

## 可重复执行的检查与结果

新增只读脚本 `scripts/audit-windows-toolchain.ps1`，输出 JSON，包含观察时间、各工具解析和版本、组件查询、SDK、WebView2、Tauri 未执行标记。它不自动修改 PATH，也不安装软件。exit 0 只表示 inventory 完成且核心 CLI 可调用，不表示桌面工程通过。

| 实际执行命令 | 结果 |
|---|---|
| `powershell.exe -NoProfile -NonInteractive -File scripts/audit-windows-toolchain.ps1` | exit 2，JSON 明确列出 rustup/rustc/cargo 未解析；06:18:09Z |
| 使用仅修改子进程 PATH 的 `ProcessStartInfo` 执行同一脚本 | exit 0；JSON 成功解析；六种工具版本命令均 exit 0 |
| `pwsh -NoProfile -File scripts/validate-foundation.ps1` | exit 0；8 个必需文件、30 唯一岗位、Windows 和无 Docker 政策通过 |
| `git diff --check` | exit 0 |

PowerShell 5.1 下 rustup 的版本说明会写到 stderr。脚本保留该文本并以真正 exit code 判定，不把 stderr 本身当作失败。

## 未执行项目及后续验收

- Tauri build / launch：未执行；仓库还没有 Tauri 入口或冻结的依赖版本，且默认 PATH 与 debug 链接尚需闭环。
- rusqlite backup / SQLx spike：未执行；依赖选择与兼容矩阵尚未记录为可实施基线。本报告不替代 SQLite Online Backup 验证。
- Windows 安装包、升级、恢复、三环境隔离：未执行；没有可验证应用产物，不能用 CLI 清点替代。
- MSI 的 VBScript 前置：未检查；安装包目标尚未确定，按选定发布目标后补验。
- Codex 重启后的 PATH：未执行；不能关闭正在进行的用户会话来代替此项验收。
- Foundation 正式验收：需独立 QA 与用户批准，本任务不标记 done。

下一步优先诊断默认 debug 链接等待，并在刷新父进程环境后复验 PATH。随后完成具体 Tauri / SQLite / React / Vite 版本兼容矩阵，在隔离目录执行 Tauri build/launch 和备份恢复 spike，再提交 FND-005 的独立验收材料。此次未改变 FND-004 已确认模型分工。

## 交付与审查

变更路径仅为本报告和 `scripts/audit-windows-toolchain.ps1`。提交号由 Git 历史定位本报告的提交；尚未推送、没有单独 PR，由总控汇入接管分支后走独立审查。所有临时编译文件留在本任务 UUID 临时目录，未提交；没有删除或修改原有用户文件。
