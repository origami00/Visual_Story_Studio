# Tauri 依赖兼容性审计 2026-11-15

FND-005-DEPS · E01 · validation · Windows x64 隔离 spike。基线 `8d485ea`，分支 `codex/fnd005-dependencies`。精确候选见 [toolchain-spike-versions.json](../toolchain-spike-versions.json)。生产依赖的采用仍需评审与实测。

## 本机与前置条件

`node -v` 输出 v22.19.0，`pnpm -v` 输出 11.7.0。当前 shell 直接调用 `rustc -vV` 无法解析命令，改用 `& "$env:USERPROFILE\.cargo\bin\rustc.exe" -vV` 成功，输出 1.100.0 和 `x86_64-pc-windows-msvc`。构建可使用进程级 PATH 注入。登录环境 PATH 和默认 debug 链接仍需复验。

[前次本机复验](2026-11-15-windows-revalidation.md) 已观测 VS2022 C++ Desktop workload、MSVC 14.43.34808.0、Windows SDK 10.0.22621.0 / 10.0.26100.0 和 WebView2 157.0.4341.46。它们覆盖官方前置组件类别。编译、打包与 WebView2 窗口启动需要独立实测。MSI 对 VBScript 的额外要求留到验证 MSI 时处理。[Tauri 前置要求](https://v2.tauri.app/start/prerequisites/) · [Windows 打包](https://v2.tauri.app/distribute/windows-installer/)

## 直接依赖

| 依赖 | 精确版本 | 当前工具链兼容依据 |
| --- | --- | --- |
| Tauri crate | 2.12.5 | Rust ≥1.90，依赖 tauri-build `^2.7.4` |
| tauri-build | 2.7.4 | Rust ≥1.90 |
| @tauri-apps/api / cli | 2.12.4 / 2.12.4 | 同属 2.12 发布系列，CLI 要求 Node ≥10，API 元数据未声明 engine |
| React / ReactDOM | 19.3.1 / 19.3.1 | ReactDOM peer `^19.3.1` |
| React / ReactDOM 类型 | 19.3.0 / 19.3.0 | ReactDOM 类型 peer `^19.3.0` |
| TypeScript | 5.9.3 | Node ≥14.17。沿用成熟的 JS 编译器工具链，减少此验证同时引入的变化 |
| Vite / @vitejs/plugin-react | 8.3.8 / 6.3.0 | Node `^20.19.0 || >=22.12.0`，plugin peer `vite: ^8.0.0`。其他三个 peer 在元数据中均为 optional |
| pnpm | 11.7.0 | Node ≥22.13，本机 22.19.0 可执行 |

查询使用 Node fetch 读取官方 [npm Registry](https://registry.npmjs.org/) 的 `/<package>/latest` 和 `/<package>/<version>`，提取 `version`、`engines`、`peerDependencies`、`peerDependenciesMeta`。Rust 使用 PowerShell `Invoke-RestMethod` 查询 [crates.io API](https://crates.io/api/v1/crates/tauri) 的 `/api/v1/crates/<name>`，筛选非 yanked 且非预发布项，读取 `num`、`rust_version`、`features`。用 `/api/v1/crates/<name>/<version>/dependencies` 复核依赖范围。查询成功。直接依赖约束成立，实际解析与间接依赖 MSRV 由锁文件和构建验证。

## SQLite 验证范围

主应用数据层验证候选为 rusqlite 0.42.0，Rust ≥1.89，启用 `bundled` 与 `backup`。bundled 由 MSVC 编译上游捆绑的 SQLite C 源码，使版本随 Cargo 锁文件和构建可追踪。system 链接需要确认目标机可获得匹配的 SQLite 库和头文件，并核实实际运行版本及编译能力。spike 选择 bundled。测试用合成数据验证 `sqlite_version()`、JSON 函数、WAL 和联机备份，关闭备份连接后恢复到独立文件，运行 `PRAGMA integrity_check` 并比较确定性数据。[rusqlite 0.42.0 文档](https://docs.rs/rusqlite/0.42.0/rusqlite/backup/index.html) · [SQLite Online Backup](https://sqlite.org/backup.html)

驾驶舱的 SQLx 独立评估。仅作冲突检查时，官方元数据显示 SQLx 0.9.0 要求 Rust ≥1.94，`sqlx-sqlite 0.9.0` 要求 `libsqlite3-sys >=0.30.1, <0.38.0`，rusqlite 0.42.0 要求 `^0.40.0`。这两个候选在同一 Cargo 解析图中存在原生 SQLite 链接版本冲突，保持独立 Cargo 解析图。SQLx 查询版本仅作参考，驾驶舱版本由其自己的验证决定。[SQLx SQLite 依赖元数据](https://crates.io/api/v1/crates/sqlx-sqlite/0.9.0/dependencies) · [rusqlite 依赖元数据](https://crates.io/api/v1/crates/rusqlite/0.42.0/dependencies)

## 验证与交接

当前任务完成版本查询与审计记录，Tauri 编译和启动、React 构建、SQLite 联机备份及恢复、安装包、依赖安全全量扫描均待实际执行。使用此矩阵建立独立锁文件，并记录构建命令、退出码及运行证据。Windows PATH、默认 debug 链接和间接依赖解析是后续验证点。
