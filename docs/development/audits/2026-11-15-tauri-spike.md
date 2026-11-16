# FND-005 Windows x64 Tauri 验证

FND-005-TAURI · E01 · validation。分支 `codex/fnd005-tauri`，基线 `51872e8`。隔离的工具链验证使用[已审计版本](../toolchain-spike-versions.json)和两份锁文件。

## 验证范围

- React 前端挂载后调用 Tauri 的 `ping`，再将含 Rust 进程 PID 的回复交回 `record_reply`。Rust 核对回复后新建 `frontend-rust-reply.txt`，随后界面显示回复。脚本校验回执与自己启动的 PID 一致。
- 应用标识为 `dev.visualstorystudio.fnd005.spike`。每次启动使用系统临时目录下独立的 `vss-fnd005-tauri-<GUID>`，其中包含 WebView2 数据及回执。Rust 校验该目录的位置和名称，并拒绝已有 WebView 数据或回执的目录。
- 构建嵌入 Vite 产出的前端资源，目标为 Windows x64 MSVC，关闭安装包生成。测试没有使用业务应用、数据库或生产数据。

## 复现

在仓库根目录运行：

```powershell
./scripts/toolchain/Invoke-TauriSpike.ps1
./scripts/toolchain/Invoke-TauriSpike.ps1 -LaunchOnly
./scripts/toolchain/Invoke-TauriSpike.ps1 -Configuration Release
./scripts/toolchain/Invoke-TauriSpike.ps1 -Configuration Release -LaunchOnly
```

启动检查通过后窗口保持打开。记录脚本返回的 PID 和路径，检查完成后关闭标题为 `FND-005 Tauri validation` 的窗口。临时回执保留供核验，构建和 WebView 运行产物不进 Git。

构建脚本先运行 `pnpm install --frozen-lockfile`，再直接调用 `node_modules/.bin/tauri.CMD build --no-bundle --target x86_64-pc-windows-msvc [--debug] -- --locked`。直接调用保留 Cargo 参数分隔符；本机 `pnpm run tauri build … -- --locked` 会移除分隔符，导致 Tauri CLI 退出 2。构建使用默认 Rust profile。Tauri 编译前运行 `pnpm run build`，包含 `tsc --noEmit` 和 Vite 构建。

## 当前实测

- `node --version`、`pnpm --version`、`rustc -vV`、`cargo --version`：均退出 0；版本为 v22.19.0、11.7.0、1.100.0、1.100.0，Rust host 为 `x86_64-pc-windows-msvc`。
- `pnpm install`、`pnpm install --frozen-lockfile`、`cargo generate-lockfile --manifest-path src-tauri/Cargo.toml`：均退出 0。核对了 9 个前端直接版本与锁定的 Tauri、tauri-build 版本，均符合审计。
- Tauri 的 `pnpm run build` 前置步骤执行成功，TypeScript 检查通过，Vite 8.3.8 构建 16 个模块。
- `cargo fmt --manifest-path spikes/tauri-windows/src-tauri/Cargo.toml --check` 退出 0。
- 在 spike 目录运行 `node_modules/.bin/tauri.CMD build --debug --no-bundle --target x86_64-pc-windows-msvc -- --locked`，退出 0。Cargo 实际接收 `build --locked --bins --features tauri/custom-protocol --target x86_64-pc-windows-msvc`，输出 `dev [unoptimized + debuginfo]`。Cargo 耗时 29 分 16 秒，CLI 共 29 分 23.44 秒。在几次新构建脚本进程启动时观测到约 40–60 秒等待，期间依赖产物持续更新；具体原因未确认。
- EXE 位于 `spikes/tauri-windows/src-tauri/target/x86_64-pc-windows-msvc/debug/vss-fnd005-tauri-spike.exe`，12,383,232 字节，PE 机器字段 `0x8664`（x64），SHA-256 `B4120101A7A664EF95404F7D929BD37933CD9AE71AA7F23D1746F2A70F5D73FB`。同目录的 `vss_fnd005_tauri_spike.pdb` 为 109,826,048 字节。
- `./scripts/toolchain/Invoke-TauriSpike.ps1 -LaunchOnly -StartupTimeoutSeconds 180` 退出 0，7.36 秒取得回执 `Rust replied: FND-005 ping OK (PID 282824)`。临时运行目录名为 `vss-fnd005-tauri-91f59a47900b40b99dcccc293272c396`，内有回执文件及 WebView2 创建的 `webview/EBWebView`。应用的 WebView2 子进程为 157.0.4341.46，启动参数包含这次运行的独立目录。Windows 进程查询返回相同 PID、非零窗口句柄和标题 `FND-005 Tauri validation`。主任务独立激活窗口，截图与无障碍界面文本均显示相同的 PID 回执，并核对了回执文件和 EXE SHA-256。通过 Alt+F4 关闭窗口，进程监测返回退出码 0，随后系统窗口列表中无此窗口。见[窗口截图](../reports/assets/2026-11-15-fnd005-debug.jpg)与[界面文本](../reports/assets/2026-11-15-fnd005-debug-ui.txt)。
- Release 构建和启动、安装包、签名未执行；这些不属于本轮默认 debug 验收。启动只在本机现有 WebView2 环境验证，未验证其他 Windows 主机上的首次安装。
