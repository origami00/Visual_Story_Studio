# FND-005 Windows x64 Tauri 验证

FND-005-TAURI · E01 · in_progress。分支 `codex/fnd005-tauri`，基线 `51872e8`。隔离的工具链验证使用[已审计版本](../toolchain-spike-versions.json)和两份锁文件。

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
- Debug 原生编译仍在执行，尚无可执行文件、运行或 UI 结论。Release、分发安装包和签名未验证。
