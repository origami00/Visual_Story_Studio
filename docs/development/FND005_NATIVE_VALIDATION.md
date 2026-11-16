# FND-005 原生工具链验证入口

本入口仅用于 Windows x64 的隔离工具链试验，不是主应用启动入口。候选版本记录在 [版本矩阵](toolchain-spike-versions.json)，依据见 [兼容审计](audits/2026-11-15-tauri-dependency-audit.md)。主应用和驾驶舱的正式工程准入仍受 Foundation 门禁约束。

## PATH 与默认 debug

在本工作树根目录的 PowerShell 中运行：

```powershell
$null = . ./scripts/toolchain/Initialize-VssToolchain.ps1
rustc --version
cargo --version
powershell.exe -NoProfile -NonInteractive -File scripts/audit-windows-toolchain.ps1
pwsh -NoProfile -File tests/toolchain/test-toolchain-path.ps1
pwsh -NoProfile -File scripts/toolchain/Test-RustDebugLink.ps1 -Cargo -TimeoutSeconds 180
```

初始化器只加载已安装用户 Rust 到当前进程及其后续子进程，不修改持久 PATH。已经运行的 Codex 父进程不会被子进程反向改写；每个独立 exec shell 使用此入口，下一次正常启动 Codex 时继承已正确配置的 User PATH。不要把缺少命令的旧父进程环境误判为 Rust 未安装。

debug 诊断同时检查编译退出码、PDB、程序退出码和标记，分开记录构建时间与启动时间。过去的 65 秒等待本轮未复现；当前通过的是未降级调试信息的默认 Cargo dev 配置，不以 strip 充当修复。日志位于脚本输出的 UUID 目录。超时处理核对本任务进程身份，不终止共享 PDB 服务。

## 隔离 Tauri

```powershell
./scripts/toolchain/Invoke-TauriSpike.ps1
./scripts/toolchain/Invoke-TauriSpike.ps1 -LaunchOnly -StartupTimeoutSeconds 180
```

构建入口会初始化进程 PATH、使用 frozen pnpm lock 与 Cargo --locked，并将 target 保留在 spike 子目录。它直接调用 Tauri CLI shim，保留 Cargo 参数分隔符。默认 Debug；若明确进行 Release 验证，可加 -Configuration Release。没有安装包生成、签名或系统安装。

启动需要已存在的对应 EXE。脚本创建独立 GUID 临时目录和 WebView profile，输出 PID、EXE SHA256、启动耗时和回执路径。React 调用 Rust，再把包含实际 PID 的回复交回 Rust，以 create-new 写入回执。回执通过后窗口保持打开；另行观察标题为 FND-005 Tauri validation 的窗口中真实回复，再正常关闭窗口。文件回执不等于可见 UI 验收。

## SQLite Online Backup

```powershell
$null = . ./scripts/toolchain/Initialize-VssToolchain.ps1
$env:VSS_SQLITE_SPIKE_TEMP = Join-Path ([IO.Path]::GetTempPath()) ('vss-sqlite-spike-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $env:VSS_SQLITE_SPIKE_TEMP | Out-Null
cargo test --locked --manifest-path spikes/sqlite-backup/Cargo.toml --target x86_64-pc-windows-msvc -- --nocapture
cargo fmt --manifest-path spikes/sqlite-backup/Cargo.toml -- --check
cargo clippy --locked --manifest-path spikes/sqlite-backup/Cargo.toml --target x86_64-pc-windows-msvc --all-targets -- -D warnings
```

只使用新 UUID 合成目录；不得把 VSS_SQLITE_SPIKE_TEMP 指向正式项目。测试验证单写者已提交的活跃 WAL、JSON、Online Backup、独立恢复文件、数据/FK/integrity 及源字节不变。不代表生产迁移、并发写入或灾难恢复验收。

## 版本与产物

本机 Rust 编译器保持 1.100.0，本轮补齐 rustfmt/clippy 组件。pnpm11.7.0、Node22.19.0 与候选依赖的确切版本已审计；实际构建通过不能替代未来版本升级审计。

node_modules、target、dist、运行 WebView profile、数据库和日志保留在隔离目录，不提交 Git。原始证据需要保留时记录 SHA 与位置；不要把用户资产、凭据、正式 DB 或备份添加到提交。源码、锁文件、审查和归纳报告通过 PR 交接。

Native Compatibility CI 在 Windows 原生 runner 上验证前置、锁定依赖与 debug 构建；本机 UI/IPC 观察单独记录。运行结果以本轮 audit/report 及对应 SHA 的 CI 为准，不以命令示例当作已通过的证据。
