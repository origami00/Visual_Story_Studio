# FND-005 PATH 解析与进程初始化

日期 2026-11-15；任务 FND-005-PATH；主责 E03；独立审查 G01；状态 review。基线 8d485ea5d18c14b056b475ef800fa65c4a99f195。

## 复现与原因

当前 Codex 派生进程 PATH 不含用户 .cargo/bin；持久 User PATH 已包含它，rustup.exe/rustc.exe/cargo.exe 均存在。实际 fresh Windows PowerShell 输出 missing=rustup,rustc,cargo，exit 2。新的子进程继承运行中父进程的环境，因此“另开一个子 PowerShell”不足以刷新旧 Codex 父进程。

## 工程处理

scripts/toolchain/Initialize-VssToolchain.ps1 校验既有三个 Rust 代理程序，幂等地将用户 cargo 目录置于当前 PATH 前端，核对实际解析位置。只修改调用进程及随后派生的子进程，不安装 Rust、不编辑持久 PATH、不关闭用户 Codex 会话。

Rust 命令入口：

```powershell
$null = . ./scripts/toolchain/Initialize-VssToolchain.ps1
cargo --version
```

独立 exec shell 每次进入工程时初始化；测试/构建启动脚本应内部调用入口。已有 Codex 父进程的默认环境仍需正常重启才能继承持久 PATH，本轮不将此入口描述为已改写父进程。自动生成的 .codex/environments/environment.toml 保持原状。

## 实际验证

| 命令/检查 | 结果 |
|---|---|
| fresh PowerShell 未初始化，Get-Command rustup/rustc/cargo | 三者缺失，exit 2 |
| powershell.exe -NoProfile -NonInteractive -File tests/toolchain/test-toolchain-path.ps1（初始化器未实现） | exit 1，红灯 |
| 首次测试子进程命令行 | PS5.1 引号剥离导致解析失败；改用固定测试代码的 Unicode EncodedCommand 后修复 |
| powershell.exe -NoProfile -NonInteractive -File tests/toolchain/test-toolchain-path.ps1 | exit 0；缺失 PATH→初始化→fresh child 实际版本命令成功 |
| pwsh -NoProfile -File tests/toolchain/test-toolchain-path.ps1 | exit 0；同一行为通过 |
| 初始化后 powershell.exe -NoProfile -NonInteractive -File scripts/audit-windows-toolchain.ps1 | exit 0；六种 CLI 版本退出码均 0 |

回归同时验证重复初始化不改变 PATH、持久 User PATH 字节不变、命令解析到预期用户 Rust 代理。测试 finally 恢复测试进程原 PATH。Rust 版本 rustup1.29.3、rustc/cargo1.100.0。

## 边界

PATH 闭环限于受控工程入口和新子进程，不宣称当前旧父进程已刷新。代码不修复缺失的 Rust 安装；缺文件会失败并保留 PATH。Tauri 编译/运行、依赖兼容和 debug 链接单独记录。
